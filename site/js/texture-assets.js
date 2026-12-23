// texture-assets.js — Zero-dependency coarse-to-fine `.sbtex` v1 scanned
// material streamer and off-main-thread 1024px procedural bake coordinator.

import {
  decodeBc3ToRgba,
  extractTierMips,
  parseSbtexHeader,
  pickTextureFormat,
} from "./sbtex-decode.js";

export {
  FORMAT_TAGS,
  SBTEX_ENTRY_BYTES,
  SBTEX_HEADER_BYTES,
  SBTEX_MAGIC,
  SBTEX_VERSION,
  decodeBc3ToRgba,
  extractTierMips,
  parseSbtexHeader,
  pickTextureFormat,
} from "./sbtex-decode.js";

export {
  DEFAULT_DESKTOP_BUDGET_BYTES,
  DEFAULT_MOBILE_BUDGET_BYTES,
  DETAIL_MAP_SIZE,
  MAX_UPLOAD_BYTES_PER_FRAME,
  createTextureResidency,
  residencyOptionsFromHash,
} from "./texture-residency.js";

const STREAM_TIERS = [64, 128, 256, 512, 1024, 2048];

const sleepMs = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * Streams a `.sbtex` bundle coarse-to-fine over HTTP `ReadableStream`, invoking
 * `onTier` at each completed resolution tier (`64`, `128`, `256`, `512`, ...).
 * Supports `maxMip` (cap for coarse-only snapshot) and `throttleKbps` (simulated
 * slow link that still renders the coarse prefix immediately and sharpens live).
 * @param {string | URL} url
 * @param {object} [options]
 */
export async function streamSbtexBundle(url, options = {}) {
  const {
    onTier = null,
    maxMip = 1024,
    throttleKbps = 0,
    fetchImpl = globalThis.fetch,
    signal = undefined,
  } = options;

  const res = await fetchImpl(url, signal ? { signal } : undefined);
  if (!res.ok) throw new Error(`Failed to fetch texture bundle ${url}: HTTP ${res.status}`);

  let header = null;
  let buf = new Uint8Array(65536);
  let loaded = 0;
  let lastTier = 0;
  const maxDim = Math.max(4, maxMip | 0);

  const appendChunk = (chunk) => {
    const need = loaded + chunk.byteLength;
    if (need > buf.byteLength) {
      let nextCap = buf.byteLength;
      while (nextCap < need) nextCap *= 2;
      const grown = new Uint8Array(nextCap);
      grown.set(buf.subarray(0, loaded));
      buf = grown;
    }
    buf.set(chunk, loaded);
    loaded = need;
  };

  const emitReadyTiers = async () => {
    if (!header) header = parseSbtexHeader(buf.subarray(0, loaded));
    if (!header) return false;
    const targetMax = Math.min(maxDim, Math.max(header.baseWidth, header.baseHeight));
    const minEntryDim = header.entries.reduce(
      (m, e) => Math.min(m, Math.max(e.width, e.height)),
      Infinity,
    );
    const tiers = STREAM_TIERS.filter((t) => t > lastTier && t >= minEntryDim && t <= targetMax);
    for (const tier of tiers) {
      const channels = extractTierMips(header, buf, loaded, tier);
      if (!channels) break;
      lastTier = tier;
      const isFinal = tier >= targetMax;
      if (onTier) {
        await onTier({
          tierDim: tier,
          isFinal,
          bytesLoaded: loaded,
          totalBytes: header.totalBytes,
          channels,
          header,
        });
      }
      if (isFinal) return true;
    }
    return lastTier >= targetMax;
  };

  if (res.body && typeof res.body.getReader === "function") {
    const reader = res.body.getReader();
    const bytesPerMs = throttleKbps > 0 ? (throttleKbps * 1000) / 8 / 1000 : 0;
    try {
      while (true) {
        if (signal?.aborted) break;
        const { done, value } = await reader.read();
        if (done) break;
        if (!value || value.byteLength === 0) continue;
        if (bytesPerMs > 0) {
          // Drip in small slices so coarse-to-fine sharpening is smooth on slow-link demos.
          const sliceSize = Math.max(4096, Math.round(bytesPerMs * 60));
          for (let off = 0; off < value.byteLength; off += sliceSize) {
            if (signal?.aborted) break;
            const part = value.subarray(off, Math.min(value.byteLength, off + sliceSize));
            appendChunk(part);
            const finished = await emitReadyTiers();
            if (finished) {
              await reader.cancel().catch(() => {});
              return { header, tierDim: lastTier, bytesLoaded: loaded };
            }
            await sleepMs(Math.min(180, Math.max(12, Math.round(part.byteLength / bytesPerMs))));
          }
        } else {
          appendChunk(value);
          const finished = await emitReadyTiers();
          if (finished) {
            await reader.cancel().catch(() => {});
            return { header, tierDim: lastTier, bytesLoaded: loaded };
          }
        }
      }
    } finally {
      reader.releaseLock?.();
    }
  } else {
    const all = new Uint8Array(await res.arrayBuffer());
    appendChunk(all);
    await emitReadyTiers();
  }

  return { header, tierDim: lastTier, bytesLoaded: loaded };
}

export function uploadBundleChannels(exec, binding, channels, formatInfo, header) {
  const ids = [binding.albedo, binding.surface, binding.detail];
  const srgbs = [header.albedoSrgb, false, false];
  for (let c = 0; c < 3; c++) {
    const mips = channels[c];
    if (formatInfo.uploadMode === "compressed" && typeof exec.uploadCompressedTexture === "function") {
      exec.uploadCompressedTexture(ids[c], mips, formatInfo.fileFormat, srgbs[c]);
    } else {
      const decoded = mips.map((m) => ({
        width: m.width,
        height: m.height,
        data: decodeBc3ToRgba(m.data, m.width, m.height),
      }));
      if (typeof exec.uploadMipChainTexture === "function") {
        exec.uploadMipChainTexture(ids[c], decoded, srgbs[c]);
      } else {
        exec.uploadTexture(ids[c], decoded[0].width, decoded[0].height, decoded[0].data, srgbs[c]);
      }
    }
  }
}

/**
 * Streams all scanned CC0 `.sbtex` material sets coarse-to-fine into `exec`
 * and bakes remaining procedural-only materials at 1024×1024 off the main
 * thread via `texture-worker.js`.
 *
 * Returns a controller with `{ promise, cancel, formatInfo }`.
 * @param {object} exec WebGL2Executor or WebGPUExecutor
 * @param {Array<{ albedo: number, surface: number, detail: number, scanned: string | null, recipe: number, recipeName: string, seed: number, initialSize: number, targetSize: number }>} bindings
 * @param {object} [options]
 */
/**
 * Parses URL hash/search surface-streaming parameters (`textures=scanned|legacy`,
 * `maxMip=64..2048`, `slowTex=0|1|kbps`) with hash taking precedence over search.
 * An optional `defaultMaxMip` (e.g. `512` on Phone tier) sets the default cap
 * when `#maxMip=` / `?maxMip=` is absent; an explicit URL `maxMip` always wins.
 * @param {string} hash
 * @param {string} [search]
 * @param {number} [defaultMaxMip]
 * @returns {{ textures: "scanned" | "legacy", maxMip: number, slowTex: number }}
 */
export function surfaceOptionsFromHash(hash, search = "", defaultMaxMip = 2048) {
  const merged = new URLSearchParams(String(search || "").replace(/^\?/, ""));
  for (const [k, v] of new URLSearchParams(String(hash || "").replace(/^#/, ""))) {
    merged.set(k, v);
  }
  const texRaw = (merged.get("textures") || "scanned").toLowerCase();
  const textures = texRaw === "legacy" ? "legacy" : "scanned";
  const fallbackMip = Number.isFinite(Number(defaultMaxMip)) ? Number(defaultMaxMip) : 2048;
  const mipRaw = merged.get("maxMip");
  const mipNum = mipRaw != null && mipRaw !== "" ? Number(mipRaw) : fallbackMip;
  const maxMip = Number.isFinite(mipNum) ? Math.max(64, Math.min(2048, Math.round(mipNum))) : 2048;
  const slowRaw = merged.get("slowTex");
  let slowTex = 0;
  if (slowRaw != null && slowRaw !== "" && slowRaw !== "0" && slowRaw !== "false") {
    const n = Number(slowRaw);
    if (Number.isFinite(n) && n > 0) {
      slowTex = n <= 1 ? 96 : Math.max(16, Math.min(4000, Math.round(n)));
    } else if (slowRaw === "true") {
      slowTex = 96;
    }
  }
  return { textures, maxMip, slowTex };
}

/**
 * Formats a concise human-readable readout for the demo panel's Surfaces line,
 * including resident tier range and MiB when reported by `createTextureResidency`,
 * e.g. `CC0 2048/1024px · 24.1 MiB (BC3)`.
 * @param {object | null} status
 * @param {"scanned" | "legacy"} [mode]
 * @returns {string}
 */
export function formatSurfaceReadout(status, mode = "scanned") {
  if (mode === "legacy") return "Legacy 64px";
  if (!status) return "Streaming 64px…";
  const fmt = status.formatLabel ? ` (${status.formatLabel})` : "";
  const mib =
    typeof status.residentBytes === "number" && status.residentBytes > 0
      ? ` · ${(status.residentBytes / (1024 * 1024)).toFixed(1)} MiB`
      : "";
  const tierText =
    status.maxTier > 0 && status.minTier > 0 && status.minTier < status.maxTier
      ? `${status.maxTier}/${status.minTier}px`
      : `${status.maxTier}px`;
  if (status.maxTier > 0 && (status.settled || status.done || status.scannedDone)) {
    return `CC0 ${tierText}${mib}${fmt}`;
  }
  if (status.minTier > 0) {
    return `${status.minTier}px…${mib}${fmt}`;
  }
  return `64px…${fmt}`;
}

function buildStatusSnapshot(formatInfo, scannedCount, procCount, tierByAsset, procDone, done, scannedDone) {
  const tiers = [...tierByAsset.values()];
  return {
    formatLabel: formatInfo.label,
    fileFormat: formatInfo.fileFormat,
    scannedTotal: scannedCount,
    scannedLoaded: tiers.filter((t) => t > 0).length,
    scannedDone: scannedDone || done,
    minTier: tiers.length > 0 ? Math.min(...tiers) : 0,
    maxTier: tiers.length > 0 ? Math.max(...tiers) : 0,
    proceduralTotal: procCount,
    proceduralDone: procDone,
    done,
  };
}

async function streamAllScannedBindings({
  exec,
  scannedBindings,
  formatInfo,
  assetsBaseUrl,
  maxMip,
  throttleKbps,
  fetchImpl,
  signal,
  tierByAsset,
  emitSnapshot,
}) {
  await Promise.all(
    scannedBindings.map(async (binding) => {
      if (signal.aborted) return;
      const url = new URL(`${binding.scanned}.${formatInfo.fileFormat}.sbtex`, assetsBaseUrl);
      try {
        await streamSbtexBundle(url, {
          maxMip,
          throttleKbps,
          fetchImpl,
          signal,
          onTier: async ({ tierDim, channels, header }) => {
            if (signal.aborted) return;
            uploadBundleChannels(exec, binding, channels, formatInfo, header);
            tierByAsset.set(binding.scanned, tierDim);
            await emitSnapshot(false, false);
          },
        });
      } catch (err) {
        if (!signal.aborted) {
          console.warn(`Scanned material ${binding.scanned} unavailable; keeping procedural fallback:`, err);
        }
      }
    }),
  );
}

function runWorkerBakeJob(worker, wasmUrl, binding, size, signal) {
  return new Promise((resolve, reject) => {
    const onMsg = (ev) => {
      if (ev.data?.jobId !== binding.albedo) return;
      cleanup();
      if (ev.data.error) reject(new Error(ev.data.error));
      else resolve(ev.data);
    };
    const onErr = (ev) => {
      cleanup();
      reject(ev?.error || new Error(ev?.message || "texture worker error"));
    };
    const onAbort = () => {
      cleanup();
      resolve(null);
    };
    const cleanup = () => {
      worker.removeEventListener("message", onMsg);
      worker.removeEventListener("error", onErr);
      signal.removeEventListener("abort", onAbort);
    };
    worker.addEventListener("message", onMsg);
    worker.addEventListener("error", onErr);
    signal.addEventListener("abort", onAbort, { once: true });
    worker.postMessage({
      jobId: binding.albedo,
      wasmUrl: String(wasmUrl),
      recipe: binding.recipe,
      seed: binding.seed,
      size,
    });
  });
}

export async function runProceduralBakeQueue({
  exec,
  procBindings,
  wasmUrl,
  workerUrl,
  maxMip,
  signal,
  onWorkerCreated,
  onBakedOne,
}) {
  if (procBindings.length === 0 || maxMip <= 64 || typeof Worker !== "function") return;
  let worker = null;
  try {
    worker = new Worker(workerUrl, { type: "module" });
  } catch {
    return;
  }
  onWorkerCreated(worker);
  const bakeSize = Math.min(maxMip, 1024);
  try {
    for (const b of procBindings) {
      if (signal.aborted) break;
      const size = Math.min(b.targetSize, bakeSize);
      if (size <= b.initialSize) continue;
      const result = await runWorkerBakeJob(worker, wasmUrl, b, size, signal);
      if (!result || signal.aborted) break;
      exec.uploadTexture(b.albedo, result.size, result.size, new Uint8Array(result.albedo), true);
      exec.uploadTexture(b.surface, result.size, result.size, new Uint8Array(result.surface), false);
      exec.uploadTexture(b.detail, result.detailSize, result.detailSize, new Uint8Array(result.detail), false);
      await onBakedOne();
    }
  } catch (err) {
    if (!signal.aborted) {
      console.warn("Background 1024px procedural texture bake skipped:", err);
    }
  } finally {
    worker.terminate();
    onWorkerCreated(null);
  }
}

export function streamSceneMaterials(exec, bindings, options = {}) {
  const {
    assetsBaseUrl = new URL("../assets/materials/", import.meta.url),
    wasmUrl = new URL("../pkg/simbiguity_render_wasm.wasm", import.meta.url),
    workerUrl = new URL("./texture-worker.js", import.meta.url),
    onUpgrade = null,
    maxMip = 1024,
    throttleKbps = 0,
    enableProceduralWorker = true,
    fetchImpl = globalThis.fetch,
  } = options;

  const ac = new AbortController();
  const supported =
    typeof exec.supportedCompressedFormats === "function"
      ? exec.supportedCompressedFormats()
      : { bc3: false, etc2: false, astc: false };
  const formatInfo = pickTextureFormat(supported, options);

  const scannedBindings = bindings.filter((b) => Boolean(b.scanned));
  const procBindings = bindings.filter((b) => !b.scanned && b.targetSize > b.initialSize);

  const tierByAsset = new Map();
  let procDone = 0;
  let worker = null;

  const snapshot = (done = false, scannedDone = false) =>
    buildStatusSnapshot(
      formatInfo,
      scannedBindings.length,
      procBindings.length,
      tierByAsset,
      procDone,
      done,
      scannedDone,
    );

  const emitSnapshot = async (done, scannedDone) => {
    if (!ac.signal.aborted && onUpgrade) await onUpgrade(snapshot(done, scannedDone));
  };

  const promise = (async () => {
    await streamAllScannedBindings({
      exec,
      scannedBindings,
      formatInfo,
      assetsBaseUrl,
      maxMip,
      throttleKbps,
      fetchImpl,
      signal: ac.signal,
      tierByAsset,
      emitSnapshot,
    });
    await emitSnapshot(procBindings.length === 0 || maxMip <= 64, true);
    if (!ac.signal.aborted && enableProceduralWorker) {
      await sleepMs(120);
      await runProceduralBakeQueue({
        exec,
        procBindings,
        wasmUrl,
        workerUrl,
        maxMip,
        signal: ac.signal,
        onWorkerCreated: (w) => { worker = w; },
        onBakedOne: async () => {
          procDone += 1;
          await emitSnapshot(false, true);
        },
      });
    }
    const finalStatus = snapshot(true, true);
    if (!ac.signal.aborted && onUpgrade) await onUpgrade(finalStatus);
    return finalStatus;
  })();

  return {
    promise,
    formatInfo,
    cancel: () => {
      ac.abort();
      worker?.terminate();
      worker = null;
    },
  };
}
