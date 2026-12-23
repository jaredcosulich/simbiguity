// texture-residency.js — Demand-driven GPU texture residency streamer for
// scanned CC0 PBR surfaces (`64`..`2048` px) driven by the Rust planner's
// per-binding `needs` array inside a fixed GPU memory budget.

import { pickTextureFormat } from "./sbtex-decode.js";
import {
  runProceduralBakeQueue,
  streamSbtexBundle,
  uploadBundleChannels,
} from "./texture-assets.js";
import {
  DETAIL_MAP_SIZE,
  clampPow2TierJs,
  flushResidencyUploads,
  formatMaxTierForAsset,
  residencyTierBytes,
} from "./texture-residency-upload.js";

export { DETAIL_MAP_SIZE };

/** Default desktop compressed GPU texture residency budget (48 MiB). */
export const DEFAULT_DESKTOP_BUDGET_BYTES = 48 * 1024 * 1024;
/** Default mobile compressed GPU texture residency budget (16 MiB). */
export const DEFAULT_MOBILE_BUDGET_BYTES = 16 * 1024 * 1024;
/** Maximum GPU texture bytes uploaded per frame during streaming (4 MiB). */
export const MAX_UPLOAD_BYTES_PER_FRAME = 4 * 1024 * 1024;

/**
 * Parses optional GPU residency budget overrides from URL hash/search
 * (`texBudget=<MiB>`, `mobileBudget=1`, `decodeFallback=1`).
 */
export function residencyOptionsFromHash(hash, search = "") {
  const merged = new URLSearchParams(String(search || "").replace(/^\?/, ""));
  for (const [k, v] of new URLSearchParams(String(hash || "").replace(/^#/, ""))) {
    merged.set(k, v);
  }
  const mobileBudget = merged.get("mobileBudget") === "1" || merged.get("mobileBudget") === "true";
  const decodeFallback =
    merged.get("decodeFallback") === "1" || merged.get("decodeFallback") === "true";
  const rawBudget = merged.get("texBudget");
  let budgetBytes = null;
  if (rawBudget != null && rawBudget !== "") {
    const mib = Number(rawBudget);
    if (Number.isFinite(mib) && mib > 0) {
      budgetBytes = Math.round(mib * 1024 * 1024);
    }
  } else if (mobileBudget) {
    budgetBytes = DEFAULT_MOBILE_BUDGET_BYTES;
  }
  return { budgetBytes, mobileBudget, decodeFallback };
}

function createResidencyEntry(binding, index, fileFormat, maxMip) {
  const isScanned = Boolean(binding.scanned);
  const maxAllowed = isScanned
    ? formatMaxTierForAsset(fileFormat, binding.maxTier ?? 512, maxMip)
    : 0;
  return {
    index,
    binding,
    isScanned,
    maxAllowed,
    requestedTier: isScanned ? Math.min(512, maxAllowed) : 0,
    hasPlannerNeed: false,
    allocatedTopDim: 0,
    detailAllocated: false,
    residentTier: 0,
    detailResident: false,
    albedoSrgb: true,
    baseCache: [new Map(), new Map(), new Map()],
    hiCache: [new Map(), new Map()],
    written: new Set(),
    baseStarted: false,
    baseDone: false,
    baseFailed: false,
    hiFetch: null,
    hiFailed: false,
  };
}

function computeResidencySnapshot(state) {
  let minTier = Infinity;
  let maxTier = 0;
  let residentBytes = 0;
  let loadedCount = 0;
  let allSettled = true;
  let anyBaseDone = true;

  for (const e of state.scannedEntries) {
    if (e.residentTier > 0) {
      loadedCount += 1;
      if (e.residentTier < minTier) minTier = e.residentTier;
      if (e.residentTier > maxTier) maxTier = e.residentTier;
    }
    const allocDim = e.allocatedTopDim || e.residentTier;
    if (allocDim > 0) {
      residentBytes += residencyTierBytes(allocDim, state.bytesPerTexelX4);
    }
    if (!e.baseDone && !e.baseFailed) anyBaseDone = false;
    if (!e.baseFailed) {
      const target = e.hiFailed ? Math.min(512, e.requestedTier) : e.requestedTier;
      const ok =
        e.residentTier >= target &&
        e.allocatedTopDim === target &&
        e.detailResident &&
        (!e.hiFetch || target < 1024);
      if (!ok) allSettled = false;
    }
  }

  if (state.scannedEntries.length === 0) {
    minTier = 0;
    allSettled = true;
  } else if (!Number.isFinite(minTier)) {
    minTier = 0;
  }

  const done =
    allSettled &&
    (state.procBindings.length === 0 ||
      state.procDone >= state.procBindings.length ||
      state.maxMip <= 64 ||
      !state.enableProceduralWorker);

  return {
    formatLabel: state.formatInfo.label,
    fileFormat: state.formatInfo.fileFormat,
    uploadMode: state.formatInfo.uploadMode,
    scannedTotal: state.scannedEntries.length,
    scannedLoaded: loadedCount,
    scannedDone: allSettled && anyBaseDone,
    settled: allSettled,
    residentBytes,
    hiBytesFetched: state.hiBytesFetched,
    budgetBytes: state.resolvedBudgetBytes,
    bytesPerTexelX4: state.bytesPerTexelX4,
    minTier,
    maxTier,
    tiers: state.scannedEntries.map((e) => e.residentTier),
    requestedTiers: state.scannedEntries.map((e) => e.requestedTier),
    proceduralTotal: state.procBindings.length,
    proceduralDone: state.procDone,
    done,
  };
}

function emitResidencyStatus(state) {
  if (state.ac.signal.aborted) return;
  const st = computeResidencySnapshot(state);
  if (st.settled && state.settledResolvers.length > 0) {
    const list = state.settledResolvers;
    state.settledResolvers = [];
    for (const r of list) r(st);
  }
  state.onUpgrade?.(st);
  if (
    st.scannedDone &&
    !state.procStarted &&
    state.enableProceduralWorker &&
    state.procBindings.length > 0 &&
    state.maxMip > 64
  ) {
    state.procStarted = true;
    void runProceduralBakeQueue({
      exec: state.exec,
      procBindings: state.procBindings,
      wasmUrl: state.wasmUrl,
      workerUrl: state.workerUrl,
      maxMip: Math.min(state.maxMip, 1024),
      signal: state.ac.signal,
      onWorkerCreated: (w) => {
        state.worker = w;
      },
      onBakedOne: async () => {
        state.procDone += 1;
        emitResidencyStatus(state);
      },
    });
  }
}

function startEntryBaseFetch(state, e) {
  if (e.baseStarted || state.ac.signal.aborted) return;
  e.baseStarted = true;
  const url = new URL(`${e.binding.scanned}.${state.formatInfo.fileFormat}.sbtex`, state.assetsBaseUrl);
  const baseCap = Math.min(512, e.maxAllowed);
  void streamSbtexBundle(url, {
    maxMip: baseCap,
    throttleKbps: state.throttleKbps,
    fetchImpl: state.fetchImpl,
    signal: state.ac.signal,
    onTier: ({ channels, header }) => {
      if (state.ac.signal.aborted) return;
      e.albedoSrgb = header.albedoSrgb;
      for (let ch = 0; ch < 3; ch++) {
        for (const m of channels[ch]) {
          if (!e.baseCache[ch].has(m.width)) {
            e.baseCache[ch].set(m.width, { width: m.width, height: m.height, data: m.data.slice() });
          }
        }
      }
      if (!state.useStreamedApi) {
        uploadBundleChannels(state.exec, e.binding, channels, state.formatInfo, header);
        e.allocatedTopDim = channels[0][0]?.width ?? 64;
        e.residentTier = e.allocatedTopDim;
        e.detailResident = true;
        emitResidencyStatus(state);
      } else {
        flushResidencyUploads(state, emitResidencyStatus);
      }
    },
  })
    .then(() => {
      e.baseDone = true;
      if (!state.ac.signal.aborted) {
        flushResidencyUploads(state, emitResidencyStatus);
        emitResidencyStatus(state);
      }
    })
    .catch((err) => {
      if (!state.ac.signal.aborted) {
        e.baseFailed = true;
        console.warn(`Scanned material ${e.binding.scanned} unavailable; keeping procedural fallback:`, err);
        emitResidencyStatus(state);
      }
    });
}

function abortEntryHiFetch(e) {
  if (!e.hiFetch) return;
  e.hiFetch.controller.abort();
  e.hiFetch = null;
}

function ensureEntryHiFetch(state, e) {
  const req = e.requestedTier;
  if (req < 1024 || e.hiFailed || state.ac.signal.aborted) {
    abortEntryHiFetch(e);
    return;
  }
  if (e.hiCache[0].has(req) && e.hiCache[1].has(req)) {
    abortEntryHiFetch(e);
    return;
  }
  if (e.hiFetch) {
    if (e.hiFetch.targetTier >= req) return;
    abortEntryHiFetch(e);
  }
  const hiAc = new AbortController();
  const onParentAbort = () => hiAc.abort();
  state.ac.signal.addEventListener("abort", onParentAbort, { once: true });
  const url = new URL(`${e.binding.scanned}.${state.formatInfo.fileFormat}.hi.sbtex`, state.assetsBaseUrl);
  let prevBytes = 0;
  const handle = { controller: hiAc, targetTier: req };
  e.hiFetch = handle;

  void streamSbtexBundle(url, {
    maxMip: req,
    throttleKbps: state.throttleKbps,
    fetchImpl: state.fetchImpl,
    signal: hiAc.signal,
    onTier: ({ channels, bytesLoaded }) => {
      if (hiAc.signal.aborted || state.ac.signal.aborted) return;
      if (bytesLoaded > prevBytes) {
        state.hiBytesFetched += bytesLoaded - prevBytes;
        prevBytes = bytesLoaded;
      }
      for (let ch = 0; ch < 2; ch++) {
        for (const m of channels[ch]) {
          if (!e.hiCache[ch].has(m.width)) {
            e.hiCache[ch].set(m.width, { width: m.width, height: m.height, data: m.data.slice() });
          }
        }
      }
      if (state.useStreamedApi) flushResidencyUploads(state, emitResidencyStatus);
    },
  })
    .then((res) => {
      if (res && res.bytesLoaded > prevBytes) {
        state.hiBytesFetched += res.bytesLoaded - prevBytes;
        prevBytes = res.bytesLoaded;
      }
      if (e.hiFetch === handle) e.hiFetch = null;
      if (!hiAc.signal.aborted && !state.ac.signal.aborted) {
        flushResidencyUploads(state, emitResidencyStatus);
        emitResidencyStatus(state);
      }
    })
    .catch((err) => {
      if (e.hiFetch === handle) e.hiFetch = null;
      if (!hiAc.signal.aborted && !state.ac.signal.aborted) {
        e.hiFailed = true;
        console.warn(`Hi scanned material ${e.binding.scanned} unavailable; staying at 512px:`, err);
        emitResidencyStatus(state);
      }
    })
    .finally(() => {
      state.ac.signal.removeEventListener("abort", onParentAbort);
    });
}

/**
 * Demand-driven scanned texture residency streamer driven by the Rust planner's
 * per-binding `needs` array.
 *
 * - Always streams the lightweight `<= 512` base `.sbtex` bundle immediately so
 *   soft 64px scanned surfaces appear within ~100ms, caching `<= 512` bytes in
 *   memory so demotions re-allocate without any network trip.
 * - Opens `.hi.sbtex` fetches ONLY for bindings whose requested tier is >= 1024,
 *   aborting in-flight hi fetches via `AbortController` if the request drops.
 * - Allocates GPU storage once at the requested top tier via
 *   `exec.allocateStreamedTexture` and writes levels coarse-to-fine (finest
 *   last) via `exec.writeStreamedLevel`, paced at `<= maxUploadBytesPerFrame`
 *   (default 4 MiB/frame).
 * - Reports `{ settled, residentBytes, minTier, maxTier, formatLabel, ... }` so
 *   `surface-controller.js` can expose `data-surfaces-settled` and
 *   `data-surface-bytes`.
 */
export function createTextureResidency(exec, bindings, options = {}) {
  const {
    assetsBaseUrl = new URL("../assets/materials/", import.meta.url),
    // preload:lazy — background procedural texture upgrade worker only
    wasmUrl = new URL("../pkg/simbiguity_render_wasm.wasm", import.meta.url),
    workerUrl = new URL("./texture-worker.js", import.meta.url),
    onUpgrade = null,
    maxMip = 2048,
    throttleKbps = 0,
    maxUploadBytesPerFrame = MAX_UPLOAD_BYTES_PER_FRAME,
    enableProceduralWorker = true,
    fetchImpl = globalThis.fetch,
    isMobile = undefined,
    decodeFallback = false,
    budgetBytes = null,
    scheduleNextFlush = null,
  } = options;

  const detectedMobile = Boolean(
    isMobile ??
      (typeof globalThis.navigator?.userAgent === "string" &&
        /Android|iPhone|iPad|iPod|Mobile/i.test(globalThis.navigator.userAgent)),
  );
  const supported = decodeFallback
    ? { bc3: false, etc2: false, astc: false }
    : typeof exec.supportedCompressedFormats === "function"
      ? exec.supportedCompressedFormats()
      : { bc3: false, etc2: false, astc: false };
  const formatInfo = pickTextureFormat(supported, { isMobile: detectedMobile });
  const bytesPerTexelX4 = formatInfo.uploadMode === "compressed" ? 4 : 16;
  const resolvedBudgetBytes =
    budgetBytes ?? (detectedMobile ? DEFAULT_MOBILE_BUDGET_BYTES : DEFAULT_DESKTOP_BUDGET_BYTES);

  const entries = bindings.map((b, i) => createResidencyEntry(b, i, formatInfo.fileFormat, maxMip));
  const state = {
    exec,
    assetsBaseUrl,
    wasmUrl,
    workerUrl,
    onUpgrade,
    maxMip,
    throttleKbps,
    maxUploadBytesPerFrame,
    enableProceduralWorker,
    fetchImpl,
    scheduleNextFlush,
    ac: new AbortController(),
    formatInfo,
    bytesPerTexelX4,
    gpuFormatTag: formatInfo.uploadMode === "compressed" ? formatInfo.fileFormat : "rgba8",
    resolvedBudgetBytes,
    useStreamedApi:
      typeof exec.allocateStreamedTexture === "function" &&
      typeof exec.writeStreamedLevel === "function" &&
      typeof exec.releaseStreamedTexture === "function",
    scannedEntries: entries.filter((e) => e.isScanned),
    procBindings: bindings.filter((b) => !b.scanned && b.targetSize > b.initialSize),
    procDone: 0,
    procStarted: false,
    worker: null,
    flushScheduled: false,
    hiBytesFetched: 0,
    settledResolvers: [],
  };

  function updateNeeds(needs) {
    if (state.ac.signal.aborted) return computeResidencySnapshot(state);
    for (const e of state.scannedEntries) {
      startEntryBaseFetch(state, e);
      if (needs && e.index < needs.length) {
        const raw = needs[e.index] | 0;
        if (raw >= 64) {
          e.hasPlannerNeed = true;
          e.requestedTier = clampPow2TierJs(Math.min(raw, e.maxAllowed), e.maxAllowed);
        }
      }
      if (e.requestedTier >= 1024) ensureEntryHiFetch(state, e);
      else abortEntryHiFetch(e);
    }
    flushResidencyUploads(state, emitResidencyStatus);
    return computeResidencySnapshot(state);
  }

  function start(initialNeeds = null) {
    if (initialNeeds && initialNeeds.length > 0) return updateNeeds(initialNeeds);
    for (const e of state.scannedEntries) startEntryBaseFetch(state, e);
    return computeResidencySnapshot(state);
  }

  function waitForSettled() {
    const cur = computeResidencySnapshot(state);
    if (cur.settled) return Promise.resolve(cur);
    return new Promise((resolve) => {
      state.settledResolvers.push(resolve);
    });
  }

  function cancel() {
    state.ac.abort();
    for (const e of state.scannedEntries) abortEntryHiFetch(e);
    state.worker?.terminate();
    state.worker = null;
    const list = state.settledResolvers;
    state.settledResolvers = [];
    const st = computeResidencySnapshot(state);
    for (const r of list) r(st);
  }

  return {
    formatInfo,
    recommendedBudget: () => ({ bytes: resolvedBudgetBytes, bytesPerTexelX4 }),
    start,
    updateNeeds,
    flushUploads: (budget) => flushResidencyUploads(state, emitResidencyStatus, budget),
    status: () => computeResidencySnapshot(state),
    waitForSettled,
    cancel,
  };
}
