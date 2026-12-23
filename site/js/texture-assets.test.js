// Unit and acceptance tests for sbtex-decode.js and texture-assets.js:
// format selection, `.sbtex` v1 header/mip parsing, BC3 fallback decoding,
// coarse-to-fine streaming before full download, hash option parsing, and
// scene streaming with off-main-thread procedural worker upgrades.

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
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
import {
  formatSurfaceReadout,
  runProceduralBakeQueue,
  streamSbtexBundle,
  streamSceneMaterials,
  surfaceOptionsFromHash,
  uploadBundleChannels,
} from "./texture-assets.js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ASSETS_DIR = path.resolve(__dirname, "../assets/materials");

function makeStreamResponse(bytes, chunkSize = 4096) {
  let offset = 0;
  return {
    ok: true,
    status: 200,
    body: {
      getReader() {
        return {
          async read() {
            if (offset >= bytes.byteLength) return { done: true, value: undefined };
            const end = Math.min(bytes.byteLength, offset + chunkSize);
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

describe("pickTextureFormat", () => {
  // Desktop GPUs prefer BC3, mobile GPUs prefer ASTC then ETC2, and unsupported GPUs fall back to JS BC3 decoding.
  it("selects desktop BC3 mobile ASTC or ETC2 and pure-JS BC3 fallback", () => {
    assert.deepEqual(
      pickTextureFormat({ bc3: true, etc2: true, astc: true }, { isMobile: false }),
      { fileFormat: "bc3", uploadMode: "compressed", label: "BC3" },
    );
    assert.deepEqual(
      pickTextureFormat({ bc3: false, etc2: true, astc: true }, { isMobile: false }),
      { fileFormat: "etc2", uploadMode: "compressed", label: "ETC2" },
    );
    assert.deepEqual(
      pickTextureFormat({ bc3: true, etc2: true, astc: true }, { isMobile: true }),
      { fileFormat: "astc", uploadMode: "compressed", label: "ASTC 4x4" },
    );
    assert.deepEqual(
      pickTextureFormat({ bc3: true, etc2: true, astc: false }, { isMobile: true }),
      { fileFormat: "etc2", uploadMode: "compressed", label: "ETC2" },
    );
    assert.deepEqual(
      pickTextureFormat({ bc3: true, etc2: false, astc: false }, { isMobile: true }),
      { fileFormat: "bc3", uploadMode: "compressed", label: "BC3" },
    );
    assert.deepEqual(
      pickTextureFormat({ bc3: false, etc2: false, astc: false }, { isMobile: false }),
      { fileFormat: "bc3", uploadMode: "decode-bc3", label: "RGBA8 (BC3 decoded)" },
    );
  });
});

describe("parseSbtexHeader", () => {
  // Parses shipped plaster.bc3.sbtex header and entry table, returns null on partial bytes, and rejects corrupt magic or version.
  it("parses shipped sbtex header and rejects truncated or invalid headers", () => {
    assert.equal(SBTEX_MAGIC, 0x58544253);
    assert.equal(SBTEX_VERSION, 1);
    assert.equal(SBTEX_HEADER_BYTES, 32);
    assert.equal(SBTEX_ENTRY_BYTES, 16);
    assert.equal(FORMAT_TAGS[1], "bc3");

    const bytes = new Uint8Array(fs.readFileSync(path.join(ASSETS_DIR, "plaster.bc3.sbtex")));
    assert.equal(parseSbtexHeader(bytes.subarray(0, 16)), null);
    assert.equal(parseSbtexHeader(bytes.subarray(0, 40)), null);

    const hdr = parseSbtexHeader(bytes);
    assert.equal(hdr.version, 1);
    assert.equal(hdr.formatTag, "bc3");
    assert.equal(hdr.channelCount, 3);
    assert.equal(hdr.baseWidth, 512);
    assert.equal(hdr.baseHeight, 512);
    assert.equal(hdr.detailWidth, 256);
    assert.equal(hdr.detailHeight, 256);
    assert.equal(hdr.albedoSrgb, true);
    assert.equal(hdr.packedSurface, true);
    assert.ok(hdr.coarseEndOffset > hdr.tableEnd && hdr.coarseEndOffset < 20_000);
    assert.equal(hdr.totalBytes, bytes.byteLength);

    const badMagic = bytes.slice(0, 64);
    badMagic[0] = 0;
    assert.throws(() => parseSbtexHeader(badMagic), /Invalid \.sbtex magic/);

    const badVer = bytes.slice(0, 64);
    badVer[4] = 9;
    assert.throws(() => parseSbtexHeader(badVer), /Unsupported \.sbtex version/);

    const badFmt = bytes.slice(0, 64);
    badFmt[6] = 99;
    assert.throws(() => parseSbtexHeader(badFmt), /Unknown \.sbtex format code/);
  });
});

describe("decodeBc3ToRgba", () => {
  // Decodes both 8-value and 6-value BC4 alpha ramps and 4-color or 3-color BC1 RGB blocks plus real shipped BC3 mips.
  it("decodes synthetic BC3 blocks and shipped plaster mip data into RGBA8", () => {
    // 1. a0 > a1 (200..60), c0 > c1 (white..black), pixel 0 uses aIdx=0, cIdx=0; pixel 1 uses aIdx=1, cIdx=1.
    const blk1 = new Uint8Array(16);
    blk1[0] = 200;
    blk1[1] = 60;
    blk1[2] = 0b001_000; // pixel 0 => 0, pixel 1 => 1
    blk1[8] = 0xff;
    blk1[9] = 0xff; // c0 = white
    blk1[10] = 0x00;
    blk1[11] = 0x00; // c1 = black
    blk1[12] = 0b00_00_01_00; // pixel 0 => c0, pixel 1 => c1
    const rgba1 = decodeBc3ToRgba(blk1, 4, 4);
    assert.equal(rgba1.length, 64);
    assert.deepEqual([...rgba1.subarray(0, 4)], [255, 255, 255, 200]);
    assert.deepEqual([...rgba1.subarray(4, 8)], [0, 0, 0, 60]);

    // 2. a0 <= a1 branch with explicit 0/255 alpha slots and c0 <= c1 midpoint/black branch.
    const blk2 = new Uint8Array(16);
    blk2[0] = 50;
    blk2[1] = 150;
    blk2[2] = 0b111_110; // pixel 0 => slot 6 (0), pixel 1 => slot 7 (255)
    blk2[8] = 0x00;
    blk2[9] = 0x00; // c0 <= c1
    blk2[10] = 0xff;
    blk2[11] = 0xff;
    blk2[12] = 0b00_00_11_10; // pixel 0 => midpoint, pixel 1 => black
    const rgba2 = decodeBc3ToRgba(blk2, 2, 2);
    assert.equal(rgba2.length, 16);
    assert.equal(rgba2[3], 0);
    assert.equal(rgba2[7], 255);
    assert.ok(rgba2[0] >= 120 && rgba2[0] <= 135);
    assert.equal(rgba2[4], 0);

    // 3. Real shipped 64x64 BC3 albedo mips from plaster and wood-floor decode to valid varied RGBA pixels.
    const plasterBytes = new Uint8Array(fs.readFileSync(path.join(ASSETS_DIR, "plaster.bc3.sbtex")));
    const plasterHdr = parseSbtexHeader(plasterBytes);
    const plasterCh = extractTierMips(plasterHdr, plasterBytes, plasterHdr.coarseEndOffset, 64);
    assert.ok(plasterCh);
    const plasterMip = plasterCh[0][0];
    assert.equal(plasterMip.width, 64);
    const plasterDecoded = decodeBc3ToRgba(plasterMip.data, plasterMip.width, plasterMip.height);
    assert.equal(plasterDecoded.length, 64 * 64 * 4);
    const plasterLuma = new Set();
    for (let i = 0; i < plasterDecoded.length; i += 4) plasterLuma.add(plasterDecoded[i]);
    assert.ok(plasterLuma.size >= 4, "real plaster scan must carry subtle surface variation");

    const woodBytes = new Uint8Array(fs.readFileSync(path.join(ASSETS_DIR, "wood-floor.bc3.sbtex")));
    const woodHdr = parseSbtexHeader(woodBytes);
    const woodCh = extractTierMips(woodHdr, woodBytes, woodHdr.coarseEndOffset, 64);
    const woodDecoded = decodeBc3ToRgba(woodCh[0][0].data, 64, 64);
    const woodLuma = new Set();
    for (let i = 0; i < woodDecoded.length; i += 4) woodLuma.add(woodDecoded[i]);
    assert.ok(woodLuma.size > 10, "real wood-floor scan must have rich plank and grain contrast");
  });
});

describe("extractTierMips", () => {
  // Returns null while coarse prefix is incomplete and extracts finest-to-coarsest 3-channel mip chains once complete.
  it("extracts ordered 3-channel mip chains only when all required bytes arrived", () => {
    const bytes = new Uint8Array(fs.readFileSync(path.join(ASSETS_DIR, "wood-floor.bc3.sbtex")));
    const hdr = parseSbtexHeader(bytes);

    assert.equal(extractTierMips(hdr, bytes, hdr.coarseEndOffset - 1, 64), null);
    const coarse = extractTierMips(hdr, bytes, hdr.coarseEndOffset, 64);
    assert.ok(coarse);
    assert.equal(coarse.length, 3);
    assert.deepEqual(coarse[0].map((m) => m.width), [64, 32, 16, 8, 4]);
    assert.deepEqual(coarse[1].map((m) => m.width), [64, 32, 16, 8, 4]);
    assert.deepEqual(coarse[2].map((m) => m.width), [64, 32, 16, 8, 4]);

    const full = extractTierMips(hdr, bytes, bytes.byteLength, 512);
    assert.ok(full);
    assert.equal(full[0][0].width, 512);
    assert.equal(full[2][0].width, 256);
  });
});

describe("streamSbtexBundle", () => {
  // Acceptance value first_frame_before_full_textures: coarse 64px tier arrives under 2s on a throttled link long before the full 512px bundle finishes.
  it("first_frame_before_full_textures", async () => {
    const bytes = new Uint8Array(fs.readFileSync(path.join(ASSETS_DIR, "wood-floor.bc3.sbtex")));
    const tiers = [];
    const t0 = performance.now();
    let coarseElapsedMs = Infinity;

    const result = await streamSbtexBundle("https://local.test/wood-floor.bc3.sbtex", {
      maxMip: 512,
      throttleKbps: 2000,
      fetchImpl: async () => makeStreamResponse(bytes, 4096),
      onTier: (ev) => {
        if (ev.tierDim === 64) coarseElapsedMs = performance.now() - t0;
        tiers.push({
          tierDim: ev.tierDim,
          bytesLoaded: ev.bytesLoaded,
          totalBytes: ev.totalBytes,
          isFinal: ev.isFinal,
        });
      },
    });

    assert.equal(result.tierDim, 512);
    assert.deepEqual(tiers.map((t) => t.tierDim), [64, 128, 256, 512]);
    assert.ok(
      coarseElapsedMs < 2000,
      `64px coarse tier took ${coarseElapsedMs.toFixed(1)} ms, expected < 2000 ms`,
    );
    assert.ok(
      tiers[0].bytesLoaded < tiers[0].totalBytes * 0.05,
      `64px coarse tier must arrive within first 5% of file, got ${tiers[0].bytesLoaded}/${tiers[0].totalBytes}`,
    );
    assert.equal(tiers[0].isFinal, false);
    assert.equal(tiers[tiers.length - 1].isFinal, true);
  });

  // Stops early when maxMip caps streaming at 64px and handles non-streaming arrayBuffer responses plus HTTP error statuses.
  it("supports maxMip cap arrayBuffer fallback and HTTP error rejection", async () => {
    const bytes = new Uint8Array(fs.readFileSync(path.join(ASSETS_DIR, "plaster.bc3.sbtex")));
    const tiers = [];
    const capped = await streamSbtexBundle("https://local.test/plaster.bc3.sbtex", {
      maxMip: 64,
      fetchImpl: async () => makeStreamResponse(bytes, 4096),
      onTier: (ev) => tiers.push(ev),
    });
    assert.equal(capped.tierDim, 64);
    assert.equal(tiers.length, 1);
    assert.equal(tiers[0].isFinal, true);
    assert.ok(capped.bytesLoaded < 30_000);

    // Non-streaming fallback (no res.body.getReader).
    let fallbackTiers = [];
    const fallback = await streamSbtexBundle("https://local.test/plaster.bc3.sbtex", {
      maxMip: 128,
      fetchImpl: async () => ({
        ok: true,
        status: 200,
        body: null,
        async arrayBuffer() {
          return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
        },
      }),
      onTier: (ev) => {
        fallbackTiers = fallbackTiers.concat([ev]);
      },
    });
    assert.equal(fallback.tierDim, 128);
    assert.equal(fallbackTiers[fallbackTiers.length - 1].isFinal, true);
    assert.equal(fallback.bytesLoaded, bytes.byteLength);
    assert.deepEqual(fallbackTiers.map((t) => t.tierDim), [64, 128]);

    await assert.rejects(
      () => streamSbtexBundle("https://local.test/missing.sbtex", {
        fetchImpl: async () => ({ ok: false, status: 404 }),
      }),
      /HTTP 404/,
    );
  });
});

describe("surfaceOptionsFromHash and formatSurfaceReadout", () => {
  // Parses query and hash overrides with hash precedence, clamps maxMip, normalizes slowTex, and formats panel readouts.
  it("parses surface URL options and formats human-readable status readouts", () => {
    assert.deepEqual(surfaceOptionsFromHash("", ""), {
      textures: "scanned",
      maxMip: 2048,
      slowTex: 0,
    });
    assert.deepEqual(
      surfaceOptionsFromHash("#textures=legacy&maxMip=32&slowTex=1", "?textures=scanned&maxMip=512"),
      { textures: "legacy", maxMip: 64, slowTex: 96 },
    );
    assert.deepEqual(
      surfaceOptionsFromHash("#maxMip=256&slowTex=400", ""),
      { textures: "scanned", maxMip: 256, slowTex: 400 },
    );
    assert.deepEqual(
      surfaceOptionsFromHash("#slowTex=true", ""),
      { textures: "scanned", maxMip: 2048, slowTex: 96 },
    );
    // Optional defaultMaxMip caps Phone tier textures unless explicit #maxMip= overrides it.
    assert.deepEqual(
      surfaceOptionsFromHash("", "", 512),
      { textures: "scanned", maxMip: 512, slowTex: 0 },
    );
    assert.deepEqual(
      surfaceOptionsFromHash("#maxMip=1024", "", 512),
      { textures: "scanned", maxMip: 1024, slowTex: 0 },
    );

    assert.equal(formatSurfaceReadout(null, "legacy"), "Legacy 64px");
    assert.equal(formatSurfaceReadout(null, "scanned"), "Streaming 64px…");
    assert.equal(
      formatSurfaceReadout({ maxTier: 512, minTier: 512, done: true, formatLabel: "BC3" }, "scanned"),
      "CC0 512px (BC3)",
    );
    assert.equal(
      formatSurfaceReadout(
        { maxTier: 2048, minTier: 512, settled: true, residentBytes: 24 * 1024 * 1024, formatLabel: "BC3" },
        "scanned",
      ),
      "CC0 2048/512px · 24.0 MiB (BC3)",
    );
    assert.equal(
      formatSurfaceReadout({ maxTier: 128, minTier: 64, done: false, scannedDone: false, formatLabel: "BC3" }, "scanned"),
      "64px… (BC3)",
    );
  });
});

describe("streamSceneMaterials", () => {
  // Streams scanned bundles into compressed or decoded uploads, runs procedural worker bakes, and supports cancellation.
  it("streams scanned CC0 materials uploads mips and upgrades procedural bindings via Worker", async () => {
    const plasterBytes = new Uint8Array(fs.readFileSync(path.join(ASSETS_DIR, "plaster.bc3.sbtex")));
    const uploadedCompressed = [];
    const uploadedTex = [];
    const exec = {
      supportedCompressedFormats: () => ({ bc3: true, etc2: false, astc: false }),
      uploadCompressedTexture: (id, mips, fmt, srgb) => {
        uploadedCompressed.push({ id, topW: mips[0].width, fmt, srgb });
      },
      uploadTexture: (id, w, h, data, srgb) => {
        uploadedTex.push({ id, w, h, len: data.byteLength, srgb });
      },
    };

    // Mock global Worker to verify off-main-thread 1024px procedural bake handoff.
    const prevWorker = globalThis.Worker;
    globalThis.Worker = class MockWorker {
      constructor() {
        this.listeners = new Map();
      }
      addEventListener(type, fn) {
        this.listeners.set(type, fn);
      }
      removeEventListener(type) {
        this.listeners.delete(type);
      }
      postMessage(msg) {
        const cb = this.listeners.get("message");
        setTimeout(() => {
          cb?.({
            data: {
              jobId: msg.jobId,
              size: msg.size,
              detailSize: 256,
              albedo: new ArrayBuffer(msg.size * msg.size * 4),
              surface: new ArrayBuffer(msg.size * msg.size * 4),
              detail: new ArrayBuffer(256 * 256 * 4),
            },
          });
        }, 0);
      }
      terminate() {}
    };

    try {
      const updates = [];
      const bindings = [
        {
          albedo: 0,
          surface: 1,
          detail: 2,
          scanned: "plaster",
          recipe: 4,
          recipeName: "plaster",
          seed: 1,
          initialSize: 64,
          targetSize: 1024,
        },
        {
          albedo: 3,
          surface: 4,
          detail: 5,
          scanned: null,
          recipe: 0,
          recipeName: "oak",
          seed: 1,
          initialSize: 64,
          targetSize: 1024,
        },
      ];
      const ctrl = streamSceneMaterials(exec, bindings, {
        assetsBaseUrl: "https://local.test/assets/materials/",
        maxMip: 128,
        fetchImpl: async () => makeStreamResponse(plasterBytes, 16384),
        onUpgrade: (st) => updates.push(st),
      });
      const finalStatus = await ctrl.promise;
      assert.equal(finalStatus.done, true);
      assert.equal(finalStatus.scannedLoaded, 1);
      assert.equal(finalStatus.maxTier, 128);
      assert.equal(finalStatus.proceduralDone, 1);
      assert.ok(uploadedCompressed.some((u) => u.id === 0 && u.topW === 128 && u.srgb === true));
      assert.ok(uploadedTex.some((u) => u.id === 3 && u.w === 128 && u.srgb === true));
      assert.ok(updates.length >= 2);
      ctrl.cancel();

      // Direct calls to uploadBundleChannels and runProceduralBakeQueue helpers.
      const plasterHdr = parseSbtexHeader(plasterBytes);
      const plasterCh = extractTierMips(plasterHdr, plasterBytes, plasterHdr.coarseEndOffset, 64);
      const directUploads = [];
      const directExec = {
        uploadCompressedTexture: (id, mips, fmt, srgb) => directUploads.push({ kind: "cmp", id, w: mips[0].width, fmt, srgb }),
        uploadMipChainTexture: (id, mips, srgb) => directUploads.push({ kind: "mip", id, w: mips[0].width, srgb }),
        uploadTexture: (id, w, h, _data, srgb) => directUploads.push({ kind: "tex", id, w, h, srgb }),
      };
      uploadBundleChannels(directExec, bindings[0], plasterCh, { uploadMode: "compressed", fileFormat: "bc3" }, plasterHdr);
      uploadBundleChannels(directExec, bindings[0], plasterCh, { uploadMode: "decode-bc3", fileFormat: "bc3" }, plasterHdr);
      assert.equal(directUploads.filter((u) => u.kind === "cmp").length, 3);
      assert.equal(directUploads.filter((u) => u.kind === "mip").length, 3);

      let bakedCount = 0;
      const bakeAc = new AbortController();
      await runProceduralBakeQueue({
        exec: directExec,
        procBindings: [bindings[1]],
        wasmUrl: "https://local.test/render.wasm",
        workerUrl: "https://local.test/texture-worker.js",
        maxMip: 128,
        signal: bakeAc.signal,
        onWorkerCreated: () => {},
        onBakedOne: async () => { bakedCount += 1; },
      });
      assert.equal(bakedCount, 1);
    } finally {
      if (prevWorker === undefined) delete globalThis.Worker;
      else globalThis.Worker = prevWorker;
    }
  });
});

describe("texture-worker", () => {
  // Instantiates WASM once via streaming compileStreaming in ensureWasm, bakes packed procedural buffers on message, and reports errors cleanly.
  it("bakes packed procedural maps in worker message handler and caches WASM instance", async () => {
    const prevSelf = globalThis.self;
    const prevFetch = globalThis.fetch;
    const prevInst = WebAssembly.instantiate;
    const prevCompileStreaming = WebAssembly.compileStreaming;
    const prevCompile = WebAssembly.compile;
    const posted = [];
    const listeners = [];
    let fetchCalls = 0;
    let streamingCalls = 0;
    let bytesFallbackCalls = 0;

    globalThis.self = {
      addEventListener(type, fn) {
        if (type === "message") listeners.push(fn);
      },
      postMessage(msg, transfer) {
        posted.push({ msg, transfer });
      },
    };
    globalThis.fetch = async () => {
      fetchCalls += 1;
      return {
        ok: true,
        status: 200,
        clone() { return this; },
        async arrayBuffer() { return new ArrayBuffer(8); },
      };
    };
    const mem = new WebAssembly.Memory({ initial: 4 });
    new Uint8Array(mem.buffer, 0, 64 * 64 * 4 * 3).fill(180);
    WebAssembly.compileStreaming = async (resPromise) => {
      streamingCalls += 1;
      await resPromise;
      if (streamingCalls === 2) throw new TypeError("MIME mismatch");
      return { fakeCompiledModule: streamingCalls };
    };
    WebAssembly.compile = async () => {
      bytesFallbackCalls += 1;
      return { fakeCompiledFromBytes: true };
    };
    WebAssembly.instantiate = async () => ({
      instance: {
        exports: {
          memory: mem,
          render_bake_procedural: (recipe) => (recipe >= 0 ? 64 * 64 * 4 * 3 : -1),
          render_bake_procedural_ptr: () => 0,
        },
      },
    });

    try {
      await import("./texture-worker.js");
      assert.equal(listeners.length, 1);
      await listeners[0]({
        data: { jobId: 7, wasmUrl: "https://local.test/render.wasm", recipe: 0, seed: 1, size: 64 },
      });
      await listeners[0]({
        data: { jobId: 8, wasmUrl: "https://local.test/render.wasm", recipe: -1, seed: 1, size: 64 },
      });
      await listeners[0]({
        data: { jobId: 9, wasmUrl: "https://local.test/render-fallback.wasm", recipe: 0, seed: 1, size: 64 },
      });
      assert.equal(fetchCalls, 2);
      assert.equal(streamingCalls, 2);
      assert.equal(bytesFallbackCalls, 1);
      assert.equal(posted.length, 3);
      assert.equal(posted[0].msg.jobId, 7);
      assert.equal(posted[0].msg.size, 64);
      assert.equal(posted[0].msg.detailSize, 64);
      assert.equal(posted[0].transfer.length, 3);
      assert.match(posted[1].msg.error, /failed with code -1/);
      assert.equal(posted[2].msg.jobId, 9);
    } finally {
      if (prevSelf === undefined) delete globalThis.self;
      else globalThis.self = prevSelf;
      globalThis.fetch = prevFetch;
      WebAssembly.instantiate = prevInst;
      WebAssembly.compileStreaming = prevCompileStreaming;
      WebAssembly.compile = prevCompile;
    }
  });
});
