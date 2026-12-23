import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { SCENE_BIN_MAGIC, SCENE_BIN_VERSION } from "./webgpu-photo-layout.js";
import { createUniformBank, SLOT_LAYOUT } from "./wgpu-uniforms.js";
import { UNIFORMS } from "./command-decode.js";
import {
  DEFAULT_DENOISE_UPSAMPLE_WGSL_URL,
  DEFAULT_DENOISE_WGSL_URL,
  DEFAULT_GI_SCALE,
  DEFAULT_RESTIR_WGSL_URL,
  DENOISE_PARAMS_BYTES,
  FIREFLY_CLAMP_MULT,
  GI_PARAMS_BYTES,
  MAX_HALF_RES_GI_PIXELS,
  MAX_NATIVE_GI_PIXELS,
  RESERVOIR_STRIDE_BYTES,
  WGPT_REFIT_MAGIC,
  WGRF_FLAG_SPARSE,
  clampFireflySample,
  clampGiScale,
  compileValidatedModule,
  computeBytesHash,
  createGiLayoutsAndPipelines,
  createStorageTex,
  invertMat4,
  parseRefitHeader,
  selectGiResolution,
  uploadOrGrowStorageBuffer,
} from "./wgpu-restir-gi-layout.js";
import {
  dispatchExecutorRtGi,
  dispatchExecutorRtGiForSss,
  flushExecutorGiPendingDestroy,
  readBankSlice,
} from "./wgpu-restir-gi-dispatch.js";
import {
  ATROUS_STEPS,
  PROBE_STILL_STRIDE,
  PROBE_WALK_STRIDE,
  STILL_HALF_RATE_FRAMES,
  STILL_QUARTER_RATE_FRAMES,
  isCameraAndSceneStill,
  selectStillAmortisation,
  shouldTraceProbesThisFrame,
  writeDenoiseUniforms,
  writeGiFrameUniforms,
} from "./wgpu-restir-gi-uniforms.js";
import {
  MAX_TS_PASSES,
  aggregateGiPassTimings,
  createGiEngineState,
  destroyGiEngineState,
  destroyGiTargets,
  ensureGiTargets,
  ensureProbeTargets,
  flushPendingDestroy,
  inferGiPassLabels,
  resetGiHistory,
  startGiTimestampReadback,
} from "./wgpu-restir-gi-state.js";
import {
  applyFullTracePacket,
  applyRefitTracePacket,
  applySparseRefitRuns,
  rebuildSceneBindGroup,
} from "./wgpu-restir-gi-upload.js";
import {
  encodeDenoisePasses,
  encodeGiFrame,
  encodeProbeTracePass,
  encodeRestirGiPasses,
} from "./wgpu-restir-gi-passes.js";
import {
  WebGpuGiEngine,
  ensureExecutorGiEngine,
  setExecutorGiQuality,
  setExecutorRtGiEnabled,
  setExecutorRtGiScale,
  uploadExecutorTraceScene,
} from "./wgpu-restir-gi.js";

function installMockGpuGlobals() {
  globalThis.GPUBufferUsage = {
    MAP_READ: 0x0001,
    COPY_SRC: 0x0004,
    COPY_DST: 0x0008,
    INDEX: 0x0010,
    VERTEX: 0x0020,
    UNIFORM: 0x0040,
    STORAGE: 0x0080,
    QUERY_RESOLVE: 0x0200,
  };
  globalThis.GPUTextureUsage = {
    COPY_SRC: 0x01,
    COPY_DST: 0x02,
    TEXTURE_BINDING: 0x04,
    STORAGE_BINDING: 0x08,
    RENDER_ATTACHMENT: 0x10,
  };
  globalThis.GPUShaderStage = { VERTEX: 1, FRAGMENT: 2, COMPUTE: 4 };
  globalThis.GPUMapMode = { READ: 1, WRITE: 2 };
}

function makeMockComputeDevice({ withTimestamps = true, compileError = null, tsNs = null } = {}) {
  installMockGpuGlobals();
  const log = [];
  const features = new Set(withTimestamps ? ["timestamp-query"] : []);
  const device = {
    features,
    queue: {
      writeBuffer(buf, off, data) {
        log.push({ op: "writeBuffer", label: buf.desc?.label, off, len: data.byteLength });
      },
      submit(cmds) { log.push({ op: "submit", count: cmds.length }); },
    },
    createSampler(desc) { return { kind: "sampler", desc }; },
    createBindGroupLayout(desc) { return { kind: "bgl", desc }; },
    createPipelineLayout(desc) { return { kind: "pl", desc }; },
    createBindGroup(desc) {
      log.push({ op: "createBindGroup", label: desc.label, entries: desc.entries });
      return { kind: "bg", desc };
    },
    createShaderModule(desc) {
      log.push({ op: "shaderModule", label: desc.label });
      return {
        kind: "module",
        desc,
        async getCompilationInfo() {
          return {
            messages: compileError ? [{ type: "error", lineNum: 12, linePos: 4, message: compileError }] : [],
          };
        },
      };
    },
    createComputePipeline(desc) {
      log.push({ op: "computePipeline", label: desc.label, entry: desc.compute.entryPoint });
      return { kind: "computePipeline", desc };
    },
    createBuffer(desc) {
      const buf = {
        kind: "buffer",
        desc,
        destroyed: false,
        unmapped: false,
        destroy() { buf.destroyed = true; log.push({ op: "destroyBuffer", label: desc.label }); },
        async mapAsync() {},
        getMappedRange(off = 0, len = desc.size) {
          const raw = new ArrayBuffer(len);
          const u64 = new BigUint64Array(raw);
          const vals = tsNs ?? [
            1_000_000n, 2_500_000n, 2_500_000n, 4_000_000n, 4_000_000n, 5_000_000n,
            5_000_000n, 6_000_000n, 6_000_000n, 7_000_000n, 7_000_000n, 8_000_000n,
            8_000_000n, 9_000_000n, 9_000_000n, 10_000_000n, 10_000_000n, 11_000_000n,
            11_000_000n, 11_500_000n,
          ];
          for (let i = 0; i < u64.length && i < vals.length; i++) u64[i] = vals[i];
          return raw;
        },
        unmap() { buf.unmapped = true; },
      };
      return buf;
    },
    createTexture(desc) {
      const tex = {
        kind: "texture",
        desc,
        destroyed: false,
        createView() { return { kind: "view", label: desc.label }; },
        destroy() { tex.destroyed = true; log.push({ op: "destroyTexture", label: desc.label }); },
      };
      return tex;
    },
    createQuerySet(desc) {
      const qs = {
        kind: "querySet",
        desc,
        destroyed: false,
        destroy() { qs.destroyed = true; log.push({ op: "destroyQuerySet" }); },
      };
      return qs;
    },
    createCommandEncoder() {
      return {
        copyTextureToTexture(src, dst, size) { log.push({ op: "copyTex", size }); },
        beginComputePass(desc) {
          log.push({ op: "beginComputePass", label: desc.label, hasTs: Boolean(desc.timestampWrites) });
          return {
            setPipeline(p) { log.push({ op: "setPipeline", label: p.desc.label }); },
            setBindGroup(i, bg) { log.push({ op: "setBindGroup", i, label: bg.desc?.label }); },
            dispatchWorkgroups(x, y, z) { log.push({ op: "dispatch", x, y, z }); },
            end() { log.push({ op: "endComputePass", label: desc.label }); },
          };
        },
        resolveQuerySet(qs, first, count) { log.push({ op: "resolveQuerySet", first, count }); },
        copyBufferToBuffer(src, so, dst, doff, size) { log.push({ op: "copyBuf", size }); },
        finish() { return { kind: "cmdbuf" }; },
      };
    },
  };
  return { device, log };
}

function makeFakeWgptPacket({ lightByte = 7 } = {}) {
  const bvhOff = 96;
  const triOff = 128;
  const matOff = 240;
  const lightOff = 368;
  const areaOff = 448;
  const fresnelOff = 512;
  const essOff = 512;
  const iesOff = 512 + 4096;
  const spectralOff = iesOff + 16;
  const totalBytes = spectralOff + 16;
  const buf = new Uint8Array(totalBytes);
  const dv = new DataView(buf.buffer);
  dv.setUint32(0, SCENE_BIN_MAGIC, true);
  dv.setUint32(4, SCENE_BIN_VERSION, true);
  dv.setUint32(8, 1, true);
  dv.setUint32(12, 1, true);
  dv.setUint32(16, 1, true);
  dv.setUint32(20, 1, true);
  dv.setUint32(24, 1, true);
  dv.setUint32(28, 0, true);
  dv.setUint32(32, 1024, true);
  dv.setUint32(36, 0, true);
  dv.setUint32(40, bvhOff, true);
  dv.setUint32(44, triOff, true);
  dv.setUint32(48, matOff, true);
  dv.setUint32(52, lightOff, true);
  dv.setUint32(56, areaOff, true);
  dv.setUint32(60, fresnelOff, true);
  dv.setUint32(64, essOff, true);
  dv.setUint32(68, iesOff, true);
  dv.setUint32(72, totalBytes, true);
  dv.setUint32(76, spectralOff, true);
  buf[lightOff] = lightByte;
  return buf;
}

function makeFakeWgrfPacket({ lightByte = 9, extraBvhBytes = 0 } = {}) {
  const bvhOff = 80;
  const triOff = bvhOff + 32 + extraBvhBytes;
  const lightOff = triOff + 112;
  const areaOff = lightOff + 80;
  const totalBytes = areaOff + 64;
  const buf = new Uint8Array(totalBytes);
  const dv = new DataView(buf.buffer);
  dv.setUint32(0, WGPT_REFIT_MAGIC, true);
  dv.setUint32(4, SCENE_BIN_VERSION, true);
  dv.setUint32(8, 1 + extraBvhBytes / 32, true);
  dv.setUint32(12, 1, true);
  dv.setUint32(16, 1, true);
  dv.setUint32(20, 1, true);
  dv.setUint32(24, 1, true);
  dv.setUint32(36, 0, true);
  dv.setUint32(40, bvhOff, true);
  dv.setUint32(44, triOff, true);
  dv.setUint32(52, lightOff, true);
  dv.setUint32(56, areaOff, true);
  dv.setUint32(72, totalBytes, true);
  buf[lightOff] = lightByte;
  return buf;
}

function makeFakeSparseWgrfPacket({
  lightByte = 7,
  bvhRuns = [[3, 2]],
  triRuns = [[5, 1]],
} = {}) {
  let bvhSectionBytes = 0;
  for (const [, count] of bvhRuns) bvhSectionBytes += 16 + count * 32;
  let triSectionBytes = 0;
  for (const [, count] of triRuns) triSectionBytes += 16 + count * 112;
  const bvhOff = 80;
  const triOff = bvhOff + bvhSectionBytes;
  const lightOff = triOff + triSectionBytes;
  const areaOff = lightOff + 80;
  const totalBytes = areaOff + 64;
  const buf = new Uint8Array(totalBytes);
  const dv = new DataView(buf.buffer);
  const dirtyBvhCount = bvhRuns.reduce((a, [, c]) => a + c, 0);
  const dirtyTriCount = triRuns.reduce((a, [, c]) => a + c, 0);
  dv.setUint32(0, WGPT_REFIT_MAGIC, true);
  dv.setUint32(4, SCENE_BIN_VERSION, true);
  dv.setUint32(8, 16, true);
  dv.setUint32(12, 16, true);
  dv.setUint32(16, 1, true);
  dv.setUint32(20, 1, true);
  dv.setUint32(24, 1, true);
  dv.setUint32(28, bvhRuns.length, true);
  dv.setUint32(32, triRuns.length, true);
  dv.setUint32(36, 0, true);
  dv.setUint32(40, bvhOff, true);
  dv.setUint32(44, triOff, true);
  dv.setUint32(48, dirtyBvhCount, true);
  dv.setUint32(52, lightOff, true);
  dv.setUint32(56, areaOff, true);
  dv.setUint32(60, dirtyTriCount, true);
  dv.setUint32(72, totalBytes, true);
  dv.setUint32(76, WGRF_FLAG_SPARSE, true);
  let off = bvhOff;
  for (const [start, count] of bvhRuns) {
    dv.setUint32(off, start, true);
    dv.setUint32(off + 4, count, true);
    off += 16 + count * 32;
  }
  off = triOff;
  for (const [start, count] of triRuns) {
    dv.setUint32(off, start, true);
    dv.setUint32(off + 4, count, true);
    off += 16 + count * 112;
  }
  buf[lightOff] = lightByte;
  return buf;
}

function identityMat4() {
  return new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
}

describe("wgpu-restir-gi-layout pure helpers", () => {
  // Verifies invertMat4 recovers an exact inverse for an affine scale-and-translate matrix and falls back to identity for singular input.
  it("inverts affine matrices and handles singular matrices cleanly", () => {
    const m = new Float32Array([2, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0.5, 0, 3, -2, 5, 1]);
    const inv = invertMat4(m);
    assert.ok(Math.abs(inv[0] - 0.5) < 1e-6);
    assert.ok(Math.abs(inv[5] - 0.25) < 1e-6);
    assert.ok(Math.abs(inv[10] - 2.0) < 1e-6);
    assert.ok(Math.abs(inv[12] + 1.5) < 1e-6);
    assert.ok(Math.abs(inv[13] - 0.5) < 1e-6);
    assert.ok(Math.abs(inv[14] + 10.0) < 1e-6);
    const singular = new Float32Array(16);
    const id = invertMat4(singular);
    assert.deepEqual([...id], [...identityMat4()]);
  });

  // Verifies parseRefitHeader decodes valid WGRF headers and rejects short, bad-magic, bad-version, and truncated buffers.
  it("parses valid WGRF headers and rejects malformed packets", () => {
    const pkt = makeFakeWgrfPacket();
    const h = parseRefitHeader(pkt);
    assert.equal(h.bvhNodeCount, 1);
    assert.equal(h.triCount, 1);
    assert.equal(h.bvhOff, 80);
    assert.equal(h.totalBytes, pkt.byteLength);

    assert.throws(() => parseRefitHeader(new Uint8Array(16)), /too short/);
    const badMagic = new Uint8Array(pkt);
    new DataView(badMagic.buffer).setUint32(0, 0x12345678, true);
    assert.throws(() => parseRefitHeader(badMagic), /Invalid WGRF/);
    const badVer = new Uint8Array(pkt);
    new DataView(badVer.buffer).setUint32(4, 99, true);
    assert.throws(() => parseRefitHeader(badVer), /Unsupported WGRF/);
    const trunc = pkt.subarray(0, pkt.byteLength - 4);
    assert.throws(() => parseRefitHeader(trunc), /Truncated WGRF/);
  });

  // Verifies computeBytesHash is deterministic and sensitive to single-byte light edits.
  it("computes deterministic FNV-1a hashes sensitive to light changes", () => {
    const a = new Uint8Array([1, 2, 3, 4, 5, 6]);
    const b = new Uint8Array([1, 2, 3, 9, 5, 6]);
    assert.equal(computeBytesHash(a, 1, 5), computeBytesHash(a, 1, 5));
    assert.notEqual(computeBytesHash(a, 1, 5), computeBytesHash(b, 1, 5));
    assert.equal(computeBytesHash(a, 10, 2), computeBytesHash(a, 0, 0));
  });

  // Acceptance target gi_half_res_target_pixels: verifies default half-res GI caps pixels at or below 230400 while giScale 1 restores native resolution.
  it("gi_half_res_target_pixels", () => {
    assert.equal(DEFAULT_GI_SCALE, 0.5);
    assert.equal(MAX_HALF_RES_GI_PIXELS, 230400);
    assert.deepEqual(selectGiResolution(640, 480), { width: 320, height: 240 });
    assert.deepEqual(selectGiResolution(1280, 720), { width: 640, height: 360 });
    const flagship = selectGiResolution(1680, 1050);
    assert.ok(flagship.width * flagship.height <= MAX_HALF_RES_GI_PIXELS);
    const bigHalf = selectGiResolution(2560, 1440);
    assert.ok(bigHalf.width * bigHalf.height <= MAX_HALF_RES_GI_PIXELS);
    assert.ok(bigHalf.width >= 1 && bigHalf.height >= 1);

    // Explicit giScale 1.0 keeps native resolution up to MAX_NATIVE_GI_PIXELS.
    assert.deepEqual(selectGiResolution(640, 480, 1.0), { width: 640, height: 480 });
    assert.deepEqual(selectGiResolution(1280, 720, 1.0), { width: 1280, height: 720 });
    const bigNative = selectGiResolution(2560, 1440, 1.0);
    assert.ok(bigNative.width * bigNative.height <= MAX_NATIVE_GI_PIXELS);
    assert.ok(bigNative.width * bigNative.height > MAX_HALF_RES_GI_PIXELS);
    assert.deepEqual(selectGiResolution(0, -5), { width: 1, height: 1 });

    // Drives WebGpuGiEngine + encodeGiFrame at flagship 1680x1050 default half-res and #giScale=1 native.
    const { device } = makeMockComputeDevice({ withTimestamps: false });
    const mod = device.createShaderModule({ label: "gi-scale", code: "// ok" });
    const eng = new WebGpuGiEngine(device, mod, mod, { upsampleMod: mod });
    eng.uploadTraceScene(makeFakeWgptPacket());
    const baseParams = {
      viewProj: identityMat4(),
      invViewProj: identityMat4(),
      eye: [0, 1.5, 2],
      exposure: 1e-3,
      ambientLux: 10,
      probeOrigin: [0, 0, 0, 0],
      probeSpacing: [1, 1, 1, 0],
      probeCounts: [1, 1, 1, 0],
      depthView: { kind: "view" },
      surfaceView: { kind: "view" },
      fallbackFloatView: { kind: "view" },
      fallbackDepthView: { kind: "view" },
    };
    const halfRes = encodeGiFrame(eng._state, device.createCommandEncoder(), {
      ...baseParams,
      width: 1680,
      height: 1050,
    });
    assert.ok(eng.giW * eng.giH <= MAX_HALF_RES_GI_PIXELS);
    assert.equal(halfRes.upsampleActive, true);
    eng.setGiScale(1.0);
    const nativeRes = eng.dispatch(device.createCommandEncoder(), {
      ...baseParams,
      width: 1280,
      height: 720,
    });
    assert.equal(eng.giW, 1280);
    assert.equal(eng.giH, 720);
    assert.equal(nativeRes.upsampleActive, false);
    eng.destroy();
  });

  // Verifies clampGiScale falls back to default on invalid input and clamps valid scales into 0.25..1.0.
  it("clamps giScale inputs cleanly", () => {
    assert.equal(clampGiScale(undefined), DEFAULT_GI_SCALE);
    assert.equal(clampGiScale(NaN), DEFAULT_GI_SCALE);
    assert.equal(clampGiScale(0), DEFAULT_GI_SCALE);
    assert.equal(clampGiScale(-1), DEFAULT_GI_SCALE);
    assert.equal(clampGiScale(0.1), 0.25);
    assert.equal(clampGiScale(0.5), 0.5);
    assert.equal(clampGiScale(1.0), 1.0);
    assert.equal(clampGiScale(3.0), 1.0);
  });

  // Verifies selectStillAmortisation steps from full rate to 1-in-2 checkerboard and 1-in-4 quad modes.
  it("selects still-frame temporal amortisation phases across thresholds", () => {
    assert.deepEqual(selectStillAmortisation(0, true), { mode: 0, phase: 0, div: 1 });
    assert.deepEqual(selectStillAmortisation(STILL_HALF_RATE_FRAMES - 1, true), { mode: 0, phase: 0, div: 1 });
    assert.deepEqual(selectStillAmortisation(STILL_HALF_RATE_FRAMES, true), { mode: 1, phase: 0, div: 2 });
    assert.deepEqual(selectStillAmortisation(STILL_HALF_RATE_FRAMES + 1, true), { mode: 1, phase: 1, div: 2 });
    assert.deepEqual(selectStillAmortisation(STILL_QUARTER_RATE_FRAMES, true), { mode: 2, phase: 0, div: 4 });
    assert.deepEqual(selectStillAmortisation(STILL_QUARTER_RATE_FRAMES + 3, true), { mode: 2, phase: 3, div: 4 });
    assert.deepEqual(selectStillAmortisation(STILL_QUARTER_RATE_FRAMES + 10, false), { mode: 0, phase: 0, div: 1 });
  });

  // Verifies isCameraAndSceneStill detects camera eye projection light and geometry changes accurately.
  it("detects still versus moving camera lights and geometry", () => {
    const vp = identityMat4();
    const state = { hasPrevVp: true, prevVp: new Float32Array(vp), prevEye: new Float32Array([1, 2, 3]) };
    const params = { viewProj: new Float32Array(vp), eye: [1, 2, 3], sceneMoving: false };
    assert.equal(isCameraAndSceneStill(state, params, false, false), true);
    assert.equal(isCameraAndSceneStill({ ...state, hasPrevVp: false }, params, false, false), false);
    assert.equal(isCameraAndSceneStill(state, params, true, false), false);
    assert.equal(isCameraAndSceneStill(state, params, false, true), false);
    assert.equal(isCameraAndSceneStill(state, { ...params, sceneMoving: true }, false, false), false);
    const movedVp = new Float32Array(vp);
    movedVp[12] = 0.01;
    assert.equal(isCameraAndSceneStill(state, { ...params, viewProj: movedVp }, false, false), false);
    assert.equal(isCameraAndSceneStill(state, { ...params, eye: [1.01, 2, 3] }, false, false), false);
  });

  // Verifies layout constants and shader URLs match the WGSL uniform struct sizes.
  it("exports aligned uniform sizes and default shader URLs", () => {
    assert.equal(GI_PARAMS_BYTES, 352);
    assert.equal(DENOISE_PARAMS_BYTES, 192);
    assert.equal(RESERVOIR_STRIDE_BYTES, 64);
    assert.equal(ATROUS_STEPS.length, 4);
    assert.equal(MAX_TS_PASSES, 10);
    assert.equal(PROBE_STILL_STRIDE, 4);
    assert.ok(DEFAULT_RESTIR_WGSL_URL.href.endsWith("restir_gi.wgsl"));
    assert.ok(DEFAULT_DENOISE_WGSL_URL.href.endsWith("denoise.wgsl"));
    assert.ok(DEFAULT_DENOISE_UPSAMPLE_WGSL_URL.href.endsWith("denoise_upsample.wgsl"));
  });
});

describe("wgpu-restir-gi-layout GPU helpers and executor dispatch", () => {
  // Verifies compileValidatedModule returns compiled modules and throws detailed errors on WGSL compilation failures.
  it("validates WGSL shader module compilation", async () => {
    const okEnv = makeMockComputeDevice();
    const mod = await compileValidatedModule(okEnv.device, "ok.wgsl", "@compute fn main() {}");
    assert.equal(mod.kind, "module");
    const errEnv = makeMockComputeDevice({ compileError: "unknown identifier" });
    await assert.rejects(
      () => compileValidatedModule(errEnv.device, "bad.wgsl", "broken"),
      /bad\.wgsl failed to compile: L12:4 unknown identifier/,
    );
  });

  // Verifies createStorageTex and uploadOrGrowStorageBuffer reuse buffers in-place and grow only when bytes exceed capacity.
  it("creates storage textures and grows storage buffers only when needed", () => {
    const { device, log } = makeMockComputeDevice();
    const tex = createStorageTex(device, 32, 16, "gi-test");
    assert.equal(tex.width, 32);
    assert.equal(tex.height, 16);
    assert.equal(tex.view.label, "gi-test");

    const r1 = uploadOrGrowStorageBuffer(device, null, new Uint8Array(10), "sbuf");
    assert.equal(r1.reallocated, true);
    assert.equal(r1.entry.size, 16);
    const r2 = uploadOrGrowStorageBuffer(device, r1.entry, new Uint8Array(8), "sbuf");
    assert.equal(r2.reallocated, false);
    assert.equal(r2.entry, r1.entry);
    const r3 = uploadOrGrowStorageBuffer(device, r2.entry, new Uint8Array(32), "sbuf");
    assert.equal(r3.reallocated, true);
    assert.equal(r1.entry.buffer.destroyed, true);
    assert.ok(log.some((e) => e.op === "writeBuffer"));
  });

  // Verifies dispatchExecutorRtGi and dispatchExecutorRtGiForSss skip baked frames and forward live frame uniforms to giEngine.
  it("dispatches live ReSTIR GI for both SSR and SSS pipelines while skipping baked scenes", () => {
    const bank = createUniformBank(20);
    const ssrIdx = 15;
    const pbrIdx = 4;
    const sssIdx = 17;
    const bakedOff = SLOT_LAYOUT[UNIFORMS.indexOf("u_bakedParams")].floatOffset;
    const subOff = SLOT_LAYOUT[UNIFORMS.indexOf("u_subsurface")].floatOffset;
    const vpOff = SLOT_LAYOUT[UNIFORMS.indexOf("u_viewProj")].floatOffset;
    bank[ssrIdx].set(identityMat4(), vpOff);
    bank[pbrIdx].set(identityMat4(), vpOff);
    bank[sssIdx][subOff + 1] = 1.0;
    const vpSlice = readBankSlice(bank[ssrIdx], UNIFORMS.indexOf("u_viewProj"), 16);
    assert.equal(vpSlice.length, 16);
    assert.equal(vpSlice[0], 1);

    const calls = [];
    const closed = [];
    const exec = {
      uniformBank: bank,
      canvas: { width: 320, height: 200 },
      probes: { width: 16, height: 16, texture: {} },
      targets: new Map([
        [0, { width: 320, height: 200, attachments: ["c0", "c1", "depth", "surf", "c4"] }],
        [35, { width: 320, height: 200, attachments: ["vel0"] }],
      ]),
      neutral: { zeroFloat2d: { view: "z2d" }, depthOne: { view: "d1" } },
      state: { boundTarget: null, passViews: ["p0", "surfView", "depthView", null, null] },
      giEngine: {
        dispatch(_enc, params) {
          calls.push(params);
          return { hasTimestamps: false, queryCount: 0, probesActive: false };
        },
      },
    };
    const frame = { encoder: {}, velocityRendered: true, giDispatched: false, hasOps: false, giTs: null };

    // Baked SSR skips dispatch.
    bank[ssrIdx][bakedOff] = 1.0;
    dispatchExecutorRtGi(exec, frame, () => closed.push("ssr"));
    assert.equal(calls.length, 0);

    // Live SSR dispatches with sssSurfaceMode false.
    bank[ssrIdx][bakedOff] = 0.0;
    dispatchExecutorRtGi(exec, frame, () => closed.push("ssr"));
    assert.equal(calls.length, 1);
    assert.equal(calls[0].sssSurfaceMode, false);
    assert.equal(calls[0].velocityView, "vel0");
    assert.equal(calls[0].giSamples, 1.0);
    assert.equal(calls[0].giScale, undefined);
    assert.equal(frame.giDispatched, true);

    // Governor-reduced giQuality forwards clamped giScale and giSamples into GI dispatch.
    exec.rtGiScale = 0.75;
    exec.giQuality = { giScale: 0.5, giSamples: 0.5 };
    const reducedFrame = { encoder: {}, velocityRendered: true, giDispatched: false, hasOps: false, giTs: null };
    dispatchExecutorRtGi(exec, reducedFrame, () => closed.push("ssr-reduced"));
    assert.equal(calls.length, 2);
    assert.equal(calls[1].giScale, 0.375);
    assert.equal(calls[1].giSamples, 0.5);
    exec.giQuality = null;

    // Live SSS combine dispatches with sssSurfaceMode true when not yet dispatched.
    const sssFrame = { encoder: {}, velocityRendered: true, giDispatched: false, hasOps: false, giTs: null };
    dispatchExecutorRtGiForSss(exec, sssFrame, () => closed.push("sss"));
    assert.equal(calls.length, 3);
    assert.equal(calls[2].sssSurfaceMode, true);
    assert.equal(exec.state.passViews[4], "surf");

    // Baked PBR skips SSS RT GI dispatch.
    bank[pbrIdx][bakedOff] = 1.0;
    const bakedSssFrame = { encoder: {}, velocityRendered: false, giDispatched: false, hasOps: false, giTs: null };
    dispatchExecutorRtGiForSss(exec, bakedSssFrame, () => closed.push("baked-sss"));
    assert.equal(calls.length, 3);
  });
});

describe("WebGpuGiEngine state, passes, refit, and timestamps", () => {
  // Verifies WebGpuGiEngine.create, full WGPT upload, WGRF refit, probe + ReSTIR + SVGF dispatch, timestamp readback, and destroy.
  it("runs full upload, incremental refit, probe and denoiser passes, and timestamp telemetry", async () => {
    const { device, log } = makeMockComputeDevice({ withTimestamps: true });
    const eng = await WebGpuGiEngine.create(device, {
      restirCode: "// mock restir",
      denoiseCode: "// mock denoise",
      seed: 42,
    });
    assert.equal(eng.hasScene, false);
    assert.throws(() => eng.uploadTraceScene(new Uint8Array(12)), /requires a WGPT or WGRF/);
    assert.throws(() => eng.uploadTraceScene(makeFakeWgrfPacket()), /upload WGPT before WGRF/);

    // Dispatch without scene is a safe no-op.
    const emptyRes = eng.dispatch(device.createCommandEncoder(), { width: 64, height: 64, viewProj: identityMat4() });
    assert.equal(emptyRes.hasTimestamps, false);

    // Full WGPT upload.
    const full = eng.uploadTraceScene(makeFakeWgptPacket({ lightByte: 7 }));
    assert.equal(full.kind, "full");
    assert.equal(eng.hasScene, true);
    assert.equal(eng.fullUploadCount, 1);

    // Dispatch with active probes, velocity, and timestamps at default half-res GI (giScale 0.5).
    const enc = device.createCommandEncoder();
    const frameParams = {
      width: 64,
      height: 48,
      viewProj: identityMat4(),
      invViewProj: identityMat4(),
      eye: [1, 2, 3],
      exposure: 1e-3,
      ambientLux: 10,
      probeOrigin: [0, 0, 0, 0.05],
      probeSpacing: [1, 1, 1, 2],
      probeCounts: [2, 2, 2, 1],
      cpuProbes: { width: 16, height: 32, texture: {} },
      depthView: { kind: "view" },
      surfaceView: { kind: "view" },
      velocityView: { kind: "view" },
      fallbackFloatView: { kind: "view" },
      fallbackDepthView: { kind: "view" },
    };
    const res = eng.dispatch(enc, frameParams);
    assert.equal(res.probesActive, true);
    assert.equal(res.upsampleActive, true);
    assert.equal(res.hasTimestamps, true);
    assert.equal(res.queryCount, 20);
    assert.equal(eng.giScale, 0.5);
    assert.equal(eng.giW, 32);
    assert.equal(eng.giH, 24);
    assert.equal(eng.frameIndex, 1);
    assert.ok(eng.denoisedDiffuseView);
    assert.ok(eng.denoisedSpecView);
    assert.equal(eng.denoisedDiffuseTexture, eng._state.upsampledDiff.texture);
    assert.equal(eng.denoisedSpecTexture, eng._state.upsampledSpec.texture);
    assert.ok(eng.activeProbeEntry);

    // Readback resolves per-stage ms including upsample and records refit ms cleanly.
    eng.recordRefitMs(1.25);
    assert.equal(eng.lastRefitMs, 1.25);
    eng.startTimestampReadback(res.queryCount, res.probesActive, res.upsampleActive);
    await new Promise((r) => setTimeout(r, 0));
    assert.ok(eng.lastGiGpuMs > 0);
    assert.ok(eng.lastStageMs.probesMs > 0);
    assert.ok(eng.lastStageMs.restirMs > 0);
    assert.ok(eng.lastStageMs.denoiseMs > 0);
    assert.ok(eng.lastStageMs.upsampleMs > 0);
    assert.equal(eng.lastStageMs.refitMs, 1.25);

    // Switching to native giScale 1.0 resizes targets to full 64x48 and skips upsample pass.
    eng.setGiScale(1.0);
    assert.equal(eng.giScale, 1.0);
    const nativeRes = eng.dispatch(device.createCommandEncoder(), frameParams);
    assert.equal(eng.giW, 64);
    assert.equal(eng.giH, 48);
    assert.equal(nativeRes.upsampleActive, false);
    assert.equal(nativeRes.queryCount, 18);
    assert.equal(eng.denoisedDiffuseTexture, eng._state.atrousDiff[1].texture);

    // Still-frame temporal amortisation drops ReSTIR workgroups at 16 and 32 still frames,
    // never aliases resHist read-write and read-only bindings in restir_temporal, and resets on motion.
    log.length = 0;
    for (let i = 0; i < STILL_QUARTER_RATE_FRAMES + 2; i++) {
      eng.dispatch(device.createCommandEncoder(), frameParams);
    }
    assert.ok(eng.stillFrames >= STILL_QUARTER_RATE_FRAMES);
    assert.equal(eng.amortiseMode, 2);
    const temporalBgs = log.filter(
      (e) =>
        e.op === "createBindGroup" &&
        e.entries?.some((x) => x.binding === 5 && x.resource?.buffer) &&
        e.entries?.some((x) => x.binding === 9 && x.resource?.buffer),
    );
    assert.ok(temporalBgs.length > 0);
    for (const bg of temporalBgs) {
      const b5 = bg.entries.find((x) => x.binding === 5).resource.buffer;
      const b9 = bg.entries.find((x) => x.binding === 9).resource.buffer;
      assert.notEqual(b5, b9, "restir_temporal must never bind the same resHist buffer at bindings 5 and 9");
    }
    const movedRes = eng.dispatch(device.createCommandEncoder(), {
      ...frameParams,
      eye: [1.5, 2, 3],
    });
    assert.equal(eng.stillFrames, 0);
    assert.equal(eng.amortiseMode, 0);
    assert.equal(movedRes.amortiseMode, 0);

    // Sparse WGRF refit patches sub-range byte offsets without reallocating BVH or triangle buffers.
    log.length = 0;
    const sparseRef = eng.uploadTraceScene(makeFakeSparseWgrfPacket({ lightByte: 7 }));
    assert.equal(sparseRef.kind, "refit");
    assert.equal(sparseRef.sparse, true);
    assert.equal(sparseRef.dirtyBvhCount, 2);
    assert.equal(sparseRef.dirtyTriCount, 1);
    assert.ok(log.some((e) => e.op === "writeBuffer" && e.label === "gi-bvh" && e.off === 3 * 32 && e.len === 2 * 32));
    assert.ok(log.some((e) => e.op === "writeBuffer" && e.label === "gi-tri" && e.off === 5 * 112 && e.len === 112));

    // Full WGRF refit updates in-place and bumps refitCount; larger BVH reallocates cleanly.
    const ref1 = eng.uploadTraceScene(makeFakeWgrfPacket({ lightByte: 9 }));
    assert.equal(ref1.kind, "refit");
    assert.equal(ref1.sparse, false);
    assert.equal(eng.refitCount, 2);
    const ref2 = eng.uploadTraceScene(makeFakeWgrfPacket({ lightByte: 9, extraBvhBytes: 64 }));
    assert.equal(ref2.kind, "refit");
    assert.equal(eng.refitCount, 3);

    eng.probeSeeded = false;
    assert.equal(eng.probeSeeded, false);
    eng.resetHistory();
    assert.equal(eng.frameIndex, 0);
    eng.destroy();
    assert.ok(log.some((e) => e.op === "destroyQuerySet"));
  });

  // Verifies lower-level state and pass helpers directly so extracted module boundaries stay independently testable.
  it("exercises state, pass encoding, and executor attach helpers directly", async () => {
    const { device, log } = makeMockComputeDevice({ withTimestamps: false });
    const mod = await compileValidatedModule(device, "m.wgsl", "// ok");
    const built = createGiLayoutsAndPipelines(device, mod, mod);
    const state = createGiEngineState(device, built, { seed: 3, giScale: 1.0 });

    applyFullTracePacket(state, makeFakeWgptPacket());
    rebuildSceneBindGroup(state);
    applyRefitTracePacket(state, makeFakeWgrfPacket());
    const sparsePkt = makeFakeSparseWgrfPacket({ bvhRuns: [[1, 3]], triRuns: [[2, 2]] });
    const sparseHdr = parseRefitHeader(sparsePkt);
    const sparseWritten = applySparseRefitRuns(
      device.queue,
      state.sceneBufs.bvh.buffer,
      sparsePkt,
      sparseHdr.bvhOff,
      sparseHdr.bvhRunCount,
      32,
    );
    assert.equal(sparseWritten, 3);
    ensureGiTargets(state, 32, 32);
    assert.equal(ensureProbeTargets(state, { width: 4, height: 4 }), false);
    assert.equal(ensureProbeTargets(state, { width: 16, height: 32 }), true);

    const params = {
      width: 32,
      height: 32,
      viewProj: identityMat4(),
      invViewProj: identityMat4(),
      eye: [0, 1, 2],
      exposure: 1e-3,
      ambientLux: 5,
      probeCounts: [2, 1, 1, 1],
      cpuProbes: { width: 16, height: 32, texture: {} },
      fallbackFloatView: { kind: "v" },
      fallbackDepthView: { kind: "d" },
    };
    writeGiFrameUniforms(state, params, true, false, true);
    writeDenoiseUniforms(state, params, {
      hasVelocity: false,
      lightsChanged: false,
      geomChanged: false,
      amort: { mode: 0, phase: 0, div: 1 },
      indirectCap: 1000,
    });

    const enc = device.createCommandEncoder();
    const runPass = (label, pipe, g0, g1, dx, dy = 1) => {
      const p = enc.beginComputePass({ label });
      p.setPipeline(pipe);
      p.setBindGroup(0, g0);
      p.setBindGroup(1, g1);
      p.dispatchWorkgroups(dx, dy, 1);
      p.end();
    };
    const pv = encodeProbeTracePass(state, enc, runPass, params);
    assert.equal(state.probeFrame, 5);
    encodeRestirGiPasses(state, runPass, pv, params.fallbackDepthView, params.fallbackFloatView, params.fallbackFloatView, 0, 1, 4, 4);
    encodeDenoisePasses(state, runPass, params.fallbackFloatView, params.fallbackFloatView, 0, 1, 4, 4);
    const passLabels = log.filter((e) => e.op === "beginComputePass").map((e) => e.label);
    assert.deepEqual(passLabels, [
      "gi-probe-warmup-0",
      "gi-probe-warmup-1",
      "gi-probe-warmup-2",
      "gi-probe-warmup-3",
      "gi-probe-trace",
      "gi-restir-initial",
      "gi-restir-temporal",
      "gi-restir-spatial",
      "dn-temporal",
      "dn-atrous-0",
      "dn-atrous-1",
      "dn-atrous-2",
      "dn-atrous-3",
    ]);
    assert.equal(state.denoisedDiffuseView, state.atrousDiff[1].view);
    assert.equal(state.denoisedSpecView, state.atrousSpec[1].view);

    const frameRes = encodeGiFrame(state, enc, params);
    assert.equal(frameRes.probesActive, true);
    assert.equal(state.frameIndex, 1);
    startGiTimestampReadback(state, 0, false);
    resetGiHistory(state);
    assert.equal(state.stillFrames, 0);
    destroyGiTargets(state);
    destroyGiEngineState(state);

    // Executor attach, scale, and toggle helpers.
    const fakeExec = { device, giEngine: null, giEnginePromise: null, rtGiEnabled: false };
    const [e1, e2] = await Promise.all([
      ensureExecutorGiEngine(fakeExec, { restirCode: "// r", denoiseCode: "// d" }),
      ensureExecutorGiEngine(fakeExec, { restirCode: "// r", denoiseCode: "// d" }),
    ]);
    assert.equal(e1, e2);
    assert.equal(e1, fakeExec.giEngine);
    setExecutorRtGiScale(fakeExec, 0.75);
    assert.equal(fakeExec.rtGiScale, 0.75);
    const up = await uploadExecutorTraceScene(fakeExec, makeFakeWgptPacket(), {
      restirCode: "// r",
      denoiseCode: "// d",
    });
    assert.equal(up.kind, "full");
    assert.ok(fakeExec.giEngine instanceof WebGpuGiEngine);
    assert.equal(fakeExec.giEngine.giScale, 0.75);
    setExecutorRtGiScale(fakeExec, 1.0);
    assert.equal(fakeExec.giEngine.giScale, 1.0);
    setExecutorRtGiEnabled(fakeExec, true);
    assert.equal(fakeExec.rtGiEnabled, true);
    setExecutorRtGiEnabled(fakeExec, false);
    assert.equal(fakeExec.rtGiEnabled, false);
    setExecutorGiQuality(fakeExec, { giScale: 0.5, giSamples: 0.5 });
    assert.deepEqual(fakeExec.giQuality, { giScale: 0.5, giSamples: 0.5 });
    setExecutorGiQuality(fakeExec, { giScale: 0.01, giSamples: 9.0 });
    assert.deepEqual(fakeExec.giQuality, { giScale: 0.25, giSamples: 1.0 });
    setExecutorGiQuality(fakeExec, {});
    assert.deepEqual(fakeExec.giQuality, { giScale: 1.0, giSamples: 1.0 });
    fakeExec.giEngine.destroy();
  });

  // Applies reduced GI scale and GI samples across resolution selection, uniform packing, probe amortisation, and 2-pass denoising.
  it("applies reduced GI scale and samples in selectGiResolution uniforms and passes", async () => {
    installMockGpuGlobals();
    assert.deepEqual(selectGiResolution(640, 400, MAX_NATIVE_GI_PIXELS, 0.5), { width: 320, height: 200 });
    assert.deepEqual(selectGiResolution(640, 400, MAX_NATIVE_GI_PIXELS, 0.05), { width: 160, height: 100 });

    const { device, log } = makeMockComputeDevice();
    const eng = await WebGpuGiEngine.create(device, { restirCode: "// r", denoiseCode: "// d" });
    eng.uploadTraceScene(makeFakeWgptPacket());

    const baseParams = {
      width: 64,
      height: 64,
      viewProj: identityMat4(),
      invViewProj: identityMat4(),
      eye: [0, 1, 2],
      exposure: 1e-3,
      ambientLux: 5,
      probeCounts: [2, 1, 1, 1],
      cpuProbes: { width: 16, height: 32, texture: {} },
      fallbackFloatView: { kind: "v" },
      fallbackDepthView: { kind: "d" },
      giScale: 0.5,
      giSamples: 0.5,
    };

    const enc0 = device.createCommandEncoder();
    const res0 = eng.dispatch(enc0, baseParams);
    assert.equal(eng.giW, 32);
    assert.equal(eng.giH, 32);
    assert.equal(res0.probesActive, true);
    assert.equal((eng._state.giU32[3] & 64) !== 0, true);
    assert.equal((eng._state.giU32[3] & 2048) !== 0, true);
    assert.equal(eng._state.giF32[34], 32.0);

    // Odd frame with reduced giSamples amortises probe tracing while keeping all 4 atrous passes to prevent speckle.
    log.length = 0;
    const enc1 = device.createCommandEncoder();
    const res1 = eng.dispatch(enc1, baseParams);
    assert.equal(res1.probesActive, false);
    const oddPasses = log.filter((e) => e.op === "beginComputePass").map((e) => e.label);
    assert.equal(oddPasses.includes("gi-probe-trace"), false);
    assert.deepEqual(oddPasses.filter((l) => l.startsWith("dn-atrous")), [
      "dn-atrous-0",
      "dn-atrous-1",
      "dn-atrous-2",
      "dn-atrous-3",
    ]);
    assert.ok(Array.isArray(res1.passLabels));
    assert.equal(res1.passLabels.includes("gi-restir-initial"), true);
    eng.destroy();
  });

  // Verifies GPU auto probe grid fallback activates when CPU probes are deferred and sizes probe targets from grid counts.
  it("activates auto probe grid from WGPT BVH when CPU probes are absent", async () => {
    const { device } = makeMockComputeDevice({ withTimestamps: false });
    const eng = await WebGpuGiEngine.create(device, { restirCode: "// r", denoiseCode: "// d" });
    const pkt = makeFakeWgptPacket();
    const dv = new DataView(pkt.buffer, 96, 32);
    dv.setFloat32(0, -2.4, true);
    dv.setFloat32(4, 0.0, true);
    dv.setFloat32(8, -2.2, true);
    dv.setFloat32(16, 2.4, true);
    dv.setFloat32(20, 3.0, true);
    dv.setFloat32(24, 2.2, true);
    eng.uploadTraceScene(pkt);

    const res = eng.dispatch(device.createCommandEncoder(), {
      width: 64,
      height: 48,
      viewProj: identityMat4(),
      invViewProj: identityMat4(),
      eye: [0, 1.5, 1.5],
      exposure: 1e-3,
      ambientLux: 10,
      probeOrigin: [0, 0, 0, 0],
      probeSpacing: [0, 0, 0, 0],
      probeCounts: [0, 0, 0, 0],
      cpuProbes: { width: 1, height: 1, texture: {} },
      depthView: { kind: "view" },
      surfaceView: { kind: "view" },
      fallbackFloatView: { kind: "view" },
      fallbackDepthView: { kind: "view" },
    });
    assert.equal(res.probesActive, true);
    assert.ok(eng.activeProbeGrid);
    assert.equal(eng.activeProbeGrid.counts[3], 1.0);
    assert.ok(eng.activeProbeEntry);
    assert.ok(eng.activeProbeEntry.width >= 8 && eng.activeProbeEntry.height >= 16);
    eng.destroy();
  });
});

function makeGiStateWithFakeDevice(fullW, fullH, giScale, { withSubmittedWorkDone = true, rejectWorkDone = false } = {}) {
  const { device } = makeMockComputeDevice({ withTimestamps: false });
  const destroyed = [];
  const origCreateTex = device.createTexture.bind(device);
  device.createTexture = (desc) => {
    const tex = origCreateTex(desc);
    const origDestroy = tex.destroy.bind(tex);
    tex.destroy = () => {
      destroyed.push(tex);
      origDestroy();
    };
    return tex;
  };
  const origCreateBuf = device.createBuffer.bind(device);
  device.createBuffer = (desc) => {
    const buf = origCreateBuf(desc);
    const origDestroy = buf.destroy.bind(buf);
    buf.destroy = () => {
      destroyed.push(buf);
      origDestroy();
    };
    return buf;
  };
  let resolveSubmitted = null;
  if (withSubmittedWorkDone) {
    device.queue.onSubmittedWorkDone = () =>
      new Promise((resolve, reject) => {
        resolveSubmitted = () => (rejectWorkDone ? reject(new Error("queue lost")) : resolve());
      });
  }
  const mod = device.createShaderModule({ label: "fake-gi", code: "// ok" });
  const built = createGiLayoutsAndPipelines(device, mod, mod);
  const state = createGiEngineState(device, built, { giScale });
  ensureGiTargets(state, fullW, fullH, giScale);
  return {
    state,
    device,
    destroyed,
    resolveSubmitted: () => resolveSubmitted?.(),
  };
}

describe("Deferred GI target destruction and sub-rect scaling", () => {
  // A quality-rung change happens while a frame is being recorded; no texture that frame already bound may be destroyed before the frame is submitted.
  it("gi_scale_change_defers_destroy_past_submit", async () => {
    const { state, destroyed, resolveSubmitted } = makeGiStateWithFakeDevice(1680, 1050, 0.5);
    const usedThisFrame = state.denoisedDiffuseTexture;
    const initialResInit = state.resInit;
    const initialUpsampled = state.upsampledDiff.texture;
    state.frameIndex = 5;
    state.stillFrames = 20;

    // Governor climbs back to full GI at the same canvas size: must reuse targets without destroying or resetting history.
    ensureGiTargets(state, 1680, 1050, 1.0);
    assert.equal(destroyed.includes(usedThisFrame), false);
    assert.equal(destroyed.length, 0);
    assert.equal(state.resInit, initialResInit);
    assert.equal(state.upsampledDiff.texture, initialUpsampled);
    assert.equal(state.frameIndex, 5);
    assert.equal(state.stillFrames, 0);
    assert.equal(state.pendingDestroy.length, 0);

    // Canvas resize must still defer destruction of old textures until after queue.submit and onSubmittedWorkDone.
    ensureGiTargets(state, 1920, 1080, 1.0);
    assert.equal(destroyed.includes(usedThisFrame), false);
    assert.equal(destroyed.length, 0);
    assert.ok(state.pendingDestroy.includes(usedThisFrame));

    const pendingCount = state.pendingDestroy.length;
    const flushPromise = flushPendingDestroy(state);
    assert.equal(state.pendingDestroy.length, 0);
    assert.equal(destroyed.length, 0);

    resolveSubmitted();
    const freed = await flushPromise;
    assert.equal(freed, pendingCount);
    assert.equal(destroyed.includes(usedThisFrame), true);
  });

  // Verifies flushPendingDestroy handles empty queues, missing onSubmittedWorkDone, and rejected work-done promises.
  it("flushes pending GI resources safely across queue states", async () => {
    const envNoHook = makeGiStateWithFakeDevice(320, 200, 0.5, { withSubmittedWorkDone: false });
    assert.equal(await flushPendingDestroy(envNoHook.state), 0);
    assert.equal(await flushPendingDestroy(null), 0);

    destroyGiTargets(envNoHook.state);
    assert.equal(envNoHook.destroyed.length, 0);
    const freedFallback = await flushPendingDestroy(envNoHook.state);
    assert.ok(freedFallback > 0);
    assert.equal(envNoHook.destroyed.length, freedFallback);

    const envReject = makeGiStateWithFakeDevice(320, 200, 0.5, {
      withSubmittedWorkDone: true,
      rejectWorkDone: true,
    });
    destroyGiTargets(envReject.state);
    const p = flushPendingDestroy(envReject.state);
    envReject.resolveSubmitted();
    const freedReject = await p;
    assert.ok(freedReject > 0);
    assert.equal(envReject.destroyed.length, freedReject);
  });

  // Verifies ensureProbeTargets defers destruction of old probe atlas textures onto pendingDestroy on resize.
  it("defers probe atlas destruction when probe dimensions change", async () => {
    const { state, destroyed, resolveSubmitted } = makeGiStateWithFakeDevice(320, 200, 0.5);
    assert.equal(ensureProbeTargets(state, { width: 16, height: 32 }), true);
    const oldProbe0 = state.probeTex[0].texture;
    const oldProbe1 = state.probeTex[1].texture;

    assert.equal(ensureProbeTargets(state, { width: 32, height: 32 }), true);
    assert.equal(destroyed.length, 0);
    assert.ok(state.pendingDestroy.includes(oldProbe0));
    assert.ok(state.pendingDestroy.includes(oldProbe1));

    const flushPromise = flushPendingDestroy(state);
    resolveSubmitted();
    assert.equal(await flushPromise, 2);
    assert.equal(destroyed.includes(oldProbe0), true);
    assert.equal(destroyed.includes(oldProbe1), true);
  });

  // Packs previous active GI dimensions into GiParams and DenoiseParams across sub-rect scale changes and forces full-rate reprojection.
  it("packs prevGiW and prevGiH into uniforms on sub-rect scale transitions", () => {
    const { state } = makeGiStateWithFakeDevice(640, 400, 0.5);
    state.sceneHeader = { triCount: 1, bvhNodeCount: 1, lightCount: 1, areaLightCount: 0 };
    const halfW = state.giW;
    const halfH = state.giH;
    state.frameIndex = 1;
    state.hasPrevVp = true;
    state.prevVp.set(identityMat4());
    state.prevEye.set([0, 1, 2]);
    state.prevGiW = halfW;
    state.prevGiH = halfH;

    // Step to full GI scale without reallocating targets.
    ensureGiTargets(state, 640, 400, 1.0);
    assert.equal(state.giW, 640);
    assert.equal(state.giH, 400);
    assert.equal(state.prevGiW, halfW);
    assert.equal(state.prevGiH, halfH);

    const params = {
      width: 640,
      height: 400,
      viewProj: identityMat4(),
      invViewProj: identityMat4(),
      eye: [0, 1, 2],
      exposure: 1e-3,
      ambientLux: 5,
    };
    assert.equal(isCameraAndSceneStill(state, params, false, false), false);
    const amort = writeGiFrameUniforms(state, params, false, false, false);
    assert.equal(amort.mode, 0);
    const expectedPacked = ((halfW & 0xffff) | ((halfH & 0xffff) << 16)) >>> 0;
    assert.equal(state.giU32[37], expectedPacked);
    assert.equal(state.dnU32[15], expectedPacked);
    assert.equal(state.dnF32[4], state.giW);
    assert.equal(state.dnF32[5], state.giH);
  });

  // Verifies flushExecutorGiPendingDestroy delegates to exec.giEngine.flushPendingDestroy and returns 0 when absent.
  it("flushes executor GI pending destructions safely when engine is present or absent", async () => {
    assert.equal(await flushExecutorGiPendingDestroy(null), 0);
    assert.equal(await flushExecutorGiPendingDestroy({}), 0);
    let calls = 0;
    const fakeExec = {
      giEngine: {
        flushPendingDestroy() {
          calls += 1;
          return Promise.resolve(14);
        },
      },
    };
    assert.equal(await flushExecutorGiPendingDestroy(fakeExec), 14);
    assert.equal(calls, 1);
  });

  // Verifies invalidateLightingHistory shortens GI temporal history without clearing frameIndex or prevVp.
  it("shortens lighting history without performing a full history reset", () => {
    const { state } = makeGiStateWithFakeDevice(320, 200, 0.5);
    state.frameIndex = 42;
    state.hasPrevVp = true;
    state.stillFrames = 18;
    state.lightsChangedCountdown = 0;

    const engine = Object.create(WebGpuGiEngine.prototype);
    engine._state = state;
    engine.invalidateLightingHistory(4);

    assert.equal(state.lightsChangedCountdown, 4);
    assert.equal(state.stillFrames, 0);
    assert.equal(state.frameIndex, 42);
    assert.equal(state.hasPrevVp, true);

    engine.invalidateLightingHistory(99);
    assert.equal(state.lightsChangedCountdown, 8);
    engine.invalidateLightingHistory(1);
    assert.equal(state.lightsChangedCountdown, 8);
  });
});

describe("clampFireflySample", () => {
  // Required acceptance test gi_firefly_clamp_bounds_outlier: clamps a 1000x outlier sample to the reservoir luminance bound with zero violations while preserving hue.
  it("gi_firefly_clamp_bounds_outlier", () => {
    const runningMean = 1.0;
    const bound = runningMean * FIREFLY_CLAMP_MULT;
    const outlier = [1000.0, 500.0, 250.0];
    const clamped = clampFireflySample(outlier, runningMean);
    const clampedLuma = 0.2126 * clamped[0] + 0.7152 * clamped[1] + 0.0722 * clamped[2];
    const violations = clampedLuma > bound + 1e-6 ? 1 : 0;
    assert.equal(violations, 0);
    assert.ok(Math.abs(clampedLuma - bound) < 1e-5);
    assert.ok(Math.abs(clamped[0] / clamped[1] - 2.0) < 1e-5);
    assert.ok(Math.abs(clamped[1] / clamped[2] - 2.0) < 1e-5);
  });

  // Passes through sub-bound radiance unchanged and applies floorBound, cap, and non-finite input sanitization.
  it("preserves sub-bound samples and handles zero floor cap and invalid inputs", () => {
    assert.deepEqual(clampFireflySample([0.5, 0.4, 0.3], 1.0), [0.5, 0.4, 0.3]);
    const floored = clampFireflySample([10, 10, 10], 0, { floorBound: 0.05 });
    const floorLuma = 0.2126 * floored[0] + 0.7152 * floored[1] + 0.0722 * floored[2];
    assert.ok(Math.abs(floorLuma - 0.05) < 1e-6);
    const capped = clampFireflySample([20, 20, 20], 10, { cap: 5.0 });
    const capLuma = 0.2126 * capped[0] + 0.7152 * capped[1] + 0.0722 * capped[2];
    assert.ok(capLuma <= 5.0 + 1e-6);
    assert.deepEqual(clampFireflySample([-5, NaN, undefined], -2), [0, 0, 0]);
    assert.deepEqual(clampFireflySample(null, NaN), [0, 0, 0]);
  });
});

describe("selectGiResolution DPR scaling", () => {
  // Scales half-res GI relative to CSS pixels on Retina DPR 2 displays while keeping native giScale 1 at full backing pixels.
  it("scales relative to CSS pixels when dpr exceeds 1 and scale is below 1", () => {
    assert.deepEqual(selectGiResolution(1680, 1050, 0.5, MAX_NATIVE_GI_PIXELS, 2), {
      width: 420,
      height: 263,
    });
    assert.deepEqual(selectGiResolution(1680, 1050, 1.0, MAX_NATIVE_GI_PIXELS, 2), {
      width: 1214,
      height: 758,
    });
    assert.deepEqual(selectGiResolution(640, 400, 0.5, MAX_NATIVE_GI_PIXELS, 1), {
      width: 320,
      height: 200,
    });
    assert.deepEqual(selectGiResolution(640, 400, 0.5, MAX_NATIVE_GI_PIXELS, NaN), {
      width: 320,
      height: 200,
    });
    assert.deepEqual(selectGiResolution(1600, 1000, 0.5, MAX_NATIVE_GI_PIXELS, 8), {
      width: 200,
      height: 125,
    });
  });
});

describe("inferGiPassLabels and aggregateGiPassTimings", () => {
  // Infers canonical compute-pass labels across probe, upsample, and truncated pass counts.
  it("infers ordered compute pass labels with and without probes and upsample", () => {
    assert.deepEqual(inferGiPassLabels(10, true, true), [
      "gi-probe-trace",
      "gi-restir-initial",
      "gi-restir-temporal",
      "gi-restir-spatial",
      "dn-temporal",
      "dn-atrous-0",
      "dn-atrous-1",
      "dn-atrous-2",
      "dn-atrous-3",
      "dn-upsample",
    ]);
    assert.deepEqual(inferGiPassLabels(8, false, false), [
      "gi-restir-initial",
      "gi-restir-temporal",
      "gi-restir-spatial",
      "dn-temporal",
      "dn-atrous-0",
      "dn-atrous-1",
      "dn-atrous-2",
      "dn-atrous-3",
    ]);
    assert.deepEqual(inferGiPassLabels(0, false, false), []);
    assert.deepEqual(inferGiPassLabels(2, true, false), ["gi-probe-trace", "gi-restir-initial"]);
  });

  // Aggregates per-pass durations into named perPassMs maps and stage totals using explicit or inferred labels.
  it("aggregates per pass timings into named maps and stage summaries", () => {
    assert.equal(aggregateGiPassTimings([]), null);
    assert.equal(aggregateGiPassTimings([0, 0, 0]), null);
    const agg = aggregateGiPassTimings([0.5, 2.0, 0.3, 0.7, 0.4, 0.1, 0.1, 0.1, 0.1, 0.2], {
      probesActive: true,
      upsampleActive: true,
      refitMs: 0.6,
    });
    assert.ok(agg);
    assert.ok(Math.abs(agg.totalMs - 4.5) < 1e-6);
    assert.equal(agg.perPassMs["gi-probe-trace"], 0.5);
    assert.equal(agg.perPassMs["gi-restir-initial"], 2.0);
    assert.equal(agg.perPassMs["dn-upsample"], 0.2);
    assert.equal(agg.stageMs.probesMs, 0.5);
    assert.ok(Math.abs(agg.stageMs.restirMs - 3.0) < 1e-6);
    assert.ok(Math.abs(agg.stageMs.denoiseMs - 0.8) < 1e-6);
    assert.equal(agg.stageMs.upsampleMs, 0.2);
    assert.equal(agg.stageMs.refitMs, 0.6);

    const custom = aggregateGiPassTimings([1.0, 2.0], {
      passLabels: ["custom-a", "custom-b"],
    });
    assert.deepEqual(custom.perPassMs, { "custom-a": 1.0, "custom-b": 2.0 });
  });
});

describe("shouldTraceProbesThisFrame", () => {
  // Amortises probe tracing to 1-in-3 while walking and 1-in-4 when still-frame amortisation activates.
  it("schedules probe traces for walking stride warmup and still stride", () => {
    assert.equal(PROBE_WALK_STRIDE, 3);
    assert.equal(
      shouldTraceProbesThisFrame({ reducedSamples: true, stillFrames: 0, probeFrame: 0, frameIndex: 1, hasActiveProbeView: true }),
      true,
    );
    assert.equal(
      shouldTraceProbesThisFrame({ reducedSamples: true, stillFrames: 0, probeFrame: 1, frameIndex: 1, hasActiveProbeView: true }),
      false,
    );
    assert.equal(
      shouldTraceProbesThisFrame({ reducedSamples: true, stillFrames: 0, probeFrame: 1, frameIndex: 3, hasActiveProbeView: true }),
      true,
    );
    assert.equal(
      shouldTraceProbesThisFrame({ reducedSamples: false, stillFrames: 0, probeFrame: 2, frameIndex: 2, hasActiveProbeView: false }),
      true,
    );
    assert.equal(
      shouldTraceProbesThisFrame({ reducedSamples: false, stillFrames: 20, probeFrame: 10, frameIndex: 21, hasActiveProbeView: true, amortMode: 1 }),
      false,
    );
    assert.equal(
      shouldTraceProbesThisFrame({ reducedSamples: false, stillFrames: 20, probeFrame: 10, frameIndex: 20, hasActiveProbeView: true, amortMode: 1 }),
      true,
    );
  });

  // Defers destroying replaced GI targets until queue.onSubmittedWorkDone resolves so earlier passes in the same encoder never read a destroyed texture.
  it("defers destroying replaced GI targets until submitted GPU work completes", async () => {
    const { device } = makeMockComputeDevice({ withTimestamps: false });
    let resolveWork = null;
    device.queue.onSubmittedWorkDone = () => new Promise((resolve) => { resolveWork = resolve; });
    const mod = await compileValidatedModule(device, "m.wgsl", "// ok");
    const built = createGiLayoutsAndPipelines(device, mod, mod);
    const state = createGiEngineState(device, built, { giScale: 0.5 });

    ensureGiTargets(state, 320, 200, 0.5, 1);
    const firstUpsampleTex = state.upsampledDiff.texture;
    let destroyed = false;
    const origDestroy = firstUpsampleTex.destroy;
    firstUpsampleTex.destroy = () => {
      destroyed = true;
      origDestroy?.call(firstUpsampleTex);
    };

    // Changing DPR at the same canvas size keeps allocations live and updates the active sub-rect.
    ensureGiTargets(state, 320, 200, 0.5, 2);
    assert.equal(state.giW, 80);
    assert.equal(state.giH, 50);
    assert.equal(destroyed, false);

    // Resizing the canvas queues the old upsample texture for deferred destruction until submitted work completes.
    ensureGiTargets(state, 400, 240, 0.5, 1);
    assert.equal(destroyed, false, "old upsample texture must remain live until submitted work completes");
    assert.ok(state.pendingDestroy.includes(firstUpsampleTex));

    const flushP = flushPendingDestroy(state);
    assert.equal(destroyed, false);
    resolveWork();
    await flushP;
    assert.equal(destroyed, true, "old upsample texture must be destroyed once submitted work completes");
    assert.equal(state.pendingDestroy.length, 0);
    destroyGiEngineState(state);
  });
});
