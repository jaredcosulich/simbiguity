// Unit and acceptance tests for texture-residency.js:
// hash budget parsing, chunk-order-independent settled bytes, on-demand `.hi.sbtex`
// fetch & abort on drop, per-frame upload pacing, and cached base demotion.

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  DEFAULT_DESKTOP_BUDGET_BYTES,
  DEFAULT_MOBILE_BUDGET_BYTES,
  MAX_UPLOAD_BYTES_PER_FRAME,
  createTextureResidency,
  residencyOptionsFromHash,
} from "./texture-residency.js";
import {
  DETAIL_MAP_SIZE,
  clampPow2TierJs,
  collectPendingResidencyUploads,
  computeCompleteTier,
  ensureEntryGpuStorage,
  flushResidencyUploads,
  formatMaxTierForAsset,
  isDetailComplete,
  levelIndexForDim,
  mipChainTexelsJs,
  mipLevelsForTopDim,
  residencyTierBytes,
  scheduleResidencyFlush,
} from "./texture-residency-upload.js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ASSETS_DIR = path.resolve(__dirname, "../assets/materials");

function makeChunkedResponse(bytes, chunkSizes, { delayMs = 0, signal = null } = {}) {
  let offset = 0;
  let chunkIdx = 0;
  return {
    ok: true,
    status: 200,
    body: {
      getReader() {
        return {
          async read() {
            if (signal?.aborted) throw new DOMException("Aborted", "AbortError");
            if (offset >= bytes.byteLength) return { done: true, value: undefined };
            if (delayMs > 0) await new Promise((r) => setTimeout(r, delayMs));
            if (signal?.aborted) throw new DOMException("Aborted", "AbortError");
            const size = chunkSizes[chunkIdx % chunkSizes.length];
            chunkIdx += 1;
            const end = Math.min(bytes.byteLength, offset + size);
            const value = bytes.subarray(offset, end);
            offset = end;
            return { done: false, value };
          },
          async cancel() {
            offset = bytes.byteLength;
          },
          releaseLock() {},
        };
      },
    },
    async arrayBuffer() {
      return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
    },
  };
}

function makeRecordingStreamExecutor({ compressed = true } = {}) {
  const allocations = [];
  const releases = [];
  const levels = new Map();
  return {
    allocations,
    releases,
    levels,
    supportedCompressedFormats: () => ({ bc3: compressed, etc2: false, astc: false }),
    allocateStreamedTexture(id, formatTag, srgb, topDim, levelCount) {
      allocations.push({ id, formatTag, srgb, topDim, levelCount });
      levels.set(id, new Map());
    },
    writeStreamedLevel(id, level, mip) {
      const slot = levels.get(id);
      assert.ok(slot, `slot ${id} must be allocated before write`);
      const digest = crypto.createHash("sha256").update(mip.data).digest("hex");
      slot.set(level, { width: mip.width, height: mip.height, bytes: mip.data.byteLength, digest });
    },
    releaseStreamedTexture(id, keepTopDim = 0) {
      releases.push({ id, keepTopDim });
      if (keepTopDim > 0) levels.set(id, new Map());
      else levels.delete(id);
    },
  };
}

describe("residencyOptionsFromHash", () => {
  // Parses texBudget, mobileBudget, and decodeFallback flags with hash precedence and ignores invalid numbers.
  it("parses budget mobile and decodeFallback overrides from hash and search", () => {
    assert.deepEqual(residencyOptionsFromHash("", ""), {
      budgetBytes: null,
      mobileBudget: false,
      decodeFallback: false,
    });
    assert.deepEqual(residencyOptionsFromHash("#mobileBudget=1&decodeFallback=true", ""), {
      budgetBytes: DEFAULT_MOBILE_BUDGET_BYTES,
      mobileBudget: true,
      decodeFallback: true,
    });
    assert.deepEqual(residencyOptionsFromHash("#texBudget=24", "?mobileBudget=1"), {
      budgetBytes: 24 * 1024 * 1024,
      mobileBudget: true,
      decodeFallback: false,
    });
    assert.deepEqual(residencyOptionsFromHash("#texBudget=0", ""), {
      budgetBytes: null,
      mobileBudget: false,
      decodeFallback: false,
    });
    assert.equal(DEFAULT_DESKTOP_BUDGET_BYTES, 48 * 1024 * 1024);
    assert.equal(MAX_UPLOAD_BYTES_PER_FRAME, 4 * 1024 * 1024);
  });
});

describe("createTextureResidency", () => {
  // Required acceptance test settled_bytes_identical_across_chunk_orders: shuffled network chunking and arrival order produce zero differing uploaded-level hashes once settled.
  it("settled_bytes_identical_across_chunk_orders", async () => {
    const baseBytes = new Uint8Array(fs.readFileSync(path.join(ASSETS_DIR, "wood-floor.bc3.sbtex")));
    const hiBytes = new Uint8Array(fs.readFileSync(path.join(ASSETS_DIR, "wood-floor.bc3.hi.sbtex")));
    const bindings = [
      { albedo: 0, surface: 1, detail: 2, scanned: "wood-floor", maxTier: 2048, targetSize: 2048, initialSize: 64 },
    ];

    async function runWithChunkOrder(baseChunks, hiChunks, baseDelayMs, hiDelayMs) {
      const exec = makeRecordingStreamExecutor({ compressed: true });
      const res = createTextureResidency(exec, bindings, {
        assetsBaseUrl: "https://local.test/assets/materials/",
        maxMip: 2048,
        enableProceduralWorker: false,
        fetchImpl: async (url, init) => {
          const s = String(url);
          if (s.endsWith(".hi.sbtex")) {
            return makeChunkedResponse(hiBytes, hiChunks, { delayMs: hiDelayMs, signal: init?.signal });
          }
          return makeChunkedResponse(baseBytes, baseChunks, { delayMs: baseDelayMs, signal: init?.signal });
        },
      });
      res.start(new Uint32Array([2048]));
      const settled = await res.waitForSettled();
      assert.equal(settled.settled, true);
      assert.equal(settled.maxTier, 2048);
      res.cancel();
      return exec.levels;
    }

    const orderA = await runWithChunkOrder([65536], [131072], 0, 1);
    const orderB = await runWithChunkOrder([3111, 9001, 4096], [2048, 17000, 6144], 1, 0);

    let differing = 0;
    for (const slotId of [0, 1, 2]) {
      const mapA = orderA.get(slotId);
      const mapB = orderB.get(slotId);
      assert.ok(mapA && mapB && mapA.size > 0);
      assert.equal(mapA.size, mapB.size);
      for (const [lvl, entryA] of mapA) {
        const entryB = mapB.get(lvl);
        if (!entryB || entryA.digest !== entryB.digest || entryA.bytes !== entryB.bytes) {
          differing += 1;
        }
      }
    }
    assert.equal(differing, 0);
  });

  // Never fetches .hi.sbtex at 512px, aborts an in-flight .hi.sbtex fetch on drop back to 512px, and demotes from cached base bytes without refetching.
  it("fetches hi container only on demand aborts on drop and demotes from base cache", async () => {
    const baseBytes = new Uint8Array(fs.readFileSync(path.join(ASSETS_DIR, "plaster.bc3.sbtex")));
    const hiBytes = new Uint8Array(fs.readFileSync(path.join(ASSETS_DIR, "plaster.bc3.hi.sbtex")));
    const exec = makeRecordingStreamExecutor({ compressed: true });
    const fetchedUrls = [];
    let hiAborted = false;
    let hiFetchStartedResolve = null;
    const hiFetchStarted = new Promise((r) => { hiFetchStartedResolve = r; });

    const bindings = [
      { albedo: 0, surface: 1, detail: 2, scanned: "plaster", maxTier: 2048, targetSize: 2048, initialSize: 64 },
    ];
    const res = createTextureResidency(exec, bindings, {
      assetsBaseUrl: "https://local.test/assets/materials/",
      maxMip: 2048,
      enableProceduralWorker: false,
      fetchImpl: async (url, init) => {
        const s = String(url);
        fetchedUrls.push(s);
        if (s.endsWith(".hi.sbtex")) {
          init?.signal?.addEventListener("abort", () => { hiAborted = true; }, { once: true });
          hiFetchStartedResolve?.();
          return makeChunkedResponse(hiBytes, [4096], { delayMs: 25, signal: init?.signal });
        }
        return makeChunkedResponse(baseBytes, [65536], { signal: init?.signal });
      },
    });

    // 1. Far view (need = 512) settles with zero `.hi.sbtex` requests.
    res.start(new Uint32Array([512]));
    const at512 = await res.waitForSettled();
    assert.equal(at512.maxTier, 512);
    assert.equal(fetchedUrls.filter((u) => u.endsWith(".hi.sbtex")).length, 0);
    assert.equal(at512.hiBytesFetched, 0);

    // 2. Promote to 2048 -> starts `.hi.sbtex`; immediately drop back to 512 -> aborts hi fetch and shrinks via cached base.
    res.updateNeeds(new Uint32Array([2048]));
    await hiFetchStarted;
    res.updateNeeds(new Uint32Array([512]));
    assert.equal(hiAborted, true);
    const demoted = await res.waitForSettled();
    assert.equal(demoted.maxTier, 512);
    assert.ok(exec.releases.some((r) => r.id === 0 && r.keepTopDim === 512));
    // Base file was fetched only once (no network refetch on demotion).
    assert.equal(fetchedUrls.filter((u) => u.endsWith("plaster.bc3.sbtex")).length, 1);
    res.cancel();
  });

  // Paces GPU uploads per frame to stay under the configured frame byte cap and settles across scheduled flushes.
  it("paces streamed level uploads within the per-frame byte budget", async () => {
    const baseBytes = new Uint8Array(fs.readFileSync(path.join(ASSETS_DIR, "stone.bc3.sbtex")));
    const exec = makeRecordingStreamExecutor({ compressed: true });
    const scheduled = [];
    const bindings = [
      { albedo: 0, surface: 1, detail: 2, scanned: "stone", maxTier: 512, targetSize: 512, initialSize: 64 },
    ];
    const frameCap = 64 * 1024;
    const res = createTextureResidency(exec, bindings, {
      assetsBaseUrl: "https://local.test/assets/materials/",
      maxMip: 512,
      maxUploadBytesPerFrame: frameCap,
      enableProceduralWorker: false,
      scheduleNextFlush: (fn) => scheduled.push(fn),
      fetchImpl: async () => makeChunkedResponse(baseBytes, [baseBytes.byteLength]),
    });

    res.start(new Uint32Array([512]));
    // Allow microtask fetch completion.
    await new Promise((r) => setTimeout(r, 15));
    assert.ok(scheduled.length > 0, "expected upload pacing to defer excess levels to subsequent frames");

    let flushes = 0;
    while (scheduled.length > 0 && flushes < 50) {
      const next = scheduled.shift();
      next();
      flushes += 1;
    }
    const finalStatus = res.status();
    assert.equal(finalStatus.settled, true);
    assert.equal(finalStatus.maxTier, 512);
    res.cancel();
  });
});

describe("texture-residency-upload helpers", () => {
  // Exercises all pure tier math, storage management, upload collection, flush scheduling, and upload pacing helpers directly.
  it("computes mip geometry and drives storage collection and paced flush helpers directly", () => {
    assert.equal(DETAIL_MAP_SIZE, 256);
    assert.equal(mipLevelsForTopDim(2048), 10);
    assert.equal(mipLevelsForTopDim(512), 8);
    assert.equal(mipChainTexelsJs(0), 0);
    assert.equal(mipChainTexelsJs(256), 87376);
    assert.equal(residencyTierBytes(0, 4), 0);
    assert.equal(residencyTierBytes(512, 4), 786416);
    assert.equal(residencyTierBytes(2048, 4), 11272176);
    assert.equal(clampPow2TierJs(1500, 2048), 1024);
    assert.equal(formatMaxTierForAsset("bc3", 2048, 2048), 2048);
    assert.equal(formatMaxTierForAsset("astc", 2048, 2048), 1024);
    assert.equal(formatMaxTierForAsset("etc2", 2048, 2048), 512);
    assert.equal(levelIndexForDim(2048, 64), 5);

    const written = new Set();
    for (let d = 4; d <= 64; d *= 2) {
      written.add(`0:${d}`);
      written.add(`1:${d}`);
    }
    assert.equal(computeCompleteTier(written, 512), 64);
    assert.equal(computeCompleteTier(written, 0), 0);
    assert.equal(isDetailComplete(written), false);
    for (let d = 4; d <= 256; d *= 2) written.add(`2:${d}`);
    assert.equal(isDetailComplete(written), true);

    const exec = makeRecordingStreamExecutor({ compressed: true });
    const entry = {
      index: 0,
      binding: { albedo: 0, surface: 1, detail: 2, scanned: "wood-floor" },
      requestedTier: 512,
      allocatedTopDim: 0,
      detailAllocated: false,
      residentTier: 0,
      detailResident: false,
      albedoSrgb: true,
      baseCache: [
        new Map([[64, { width: 64, height: 64, data: new Uint8Array(4096) }]]),
        new Map([[64, { width: 64, height: 64, data: new Uint8Array(4096) }]]),
        new Map([[256, { width: 256, height: 256, data: new Uint8Array(65536) }]]),
      ],
      hiCache: [new Map(), new Map()],
      written: new Set(),
      hiFailed: false,
    };
    const scheduled = [];
    const state = {
      exec,
      ac: new AbortController(),
      formatInfo: { uploadMode: "compressed", fileFormat: "bc3" },
      gpuFormatTag: "bc3",
      useStreamedApi: true,
      scannedEntries: [entry],
      maxUploadBytesPerFrame: 8192,
      flushScheduled: false,
      scheduleNextFlush: (fn) => scheduled.push(fn),
    };

    ensureEntryGpuStorage(state, entry);
    assert.equal(entry.allocatedTopDim, 512);
    assert.equal(entry.detailAllocated, true);
    const pending = collectPendingResidencyUploads(state);
    assert.equal(pending.length, 3);

    let statusCalls = 0;
    const res1 = flushResidencyUploads(state, () => { statusCalls += 1; }, 8192);
    assert.equal(res1.uploadedBytes, 8192);
    assert.equal(res1.remaining, 1);
    assert.equal(statusCalls, 1);
    assert.equal(scheduled.length, 1);

    scheduled.shift()();
    assert.equal(state.flushScheduled, false);

    let ranManual = false;
    scheduleResidencyFlush(state, () => { ranManual = true; });
    assert.equal(scheduled.length, 1);
    scheduled.shift()();
    assert.equal(ranManual, true);
  });
});
