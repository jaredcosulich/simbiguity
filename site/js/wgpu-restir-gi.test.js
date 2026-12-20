import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { SCENE_BIN_MAGIC, SCENE_BIN_VERSION } from "./webgpu-photo-layout.js";
import { createUniformBank, SLOT_LAYOUT } from "./wgpu-uniforms.js";
import { UNIFORMS } from "./command-decode.js";
import {
  DEFAULT_DENOISE_WGSL_URL,
  DEFAULT_RESTIR_WGSL_URL,
  DENOISE_PARAMS_BYTES,
  GI_PARAMS_BYTES,
  MAX_NATIVE_GI_PIXELS,
  RESERVOIR_STRIDE_BYTES,
  WGPT_REFIT_MAGIC,
  compileValidatedModule,
  computeBytesHash,
  createGiLayoutsAndPipelines,
  createStorageTex,
  dispatchExecutorRtGi,
  dispatchExecutorRtGiForSss,
  invertMat4,
  parseRefitHeader,
  selectGiResolution,
  uploadOrGrowStorageBuffer,
} from "./wgpu-restir-gi-layout.js";
import {
  ATROUS_STEPS,
  MAX_TS_PASSES,
  createGiEngineState,
  destroyGiEngineState,
  destroyGiTargets,
  ensureGiTargets,
  ensureProbeTargets,
  resetGiHistory,
  startGiTimestampReadback,
  writeGiFrameUniforms,
} from "./wgpu-restir-gi-state.js";
import {
  applyFullTracePacket,
  applyRefitTracePacket,
  encodeDenoisePasses,
  encodeGiFrame,
  encodeProbeTracePass,
  encodeRestirGiPasses,
  rebuildSceneBindGroup,
} from "./wgpu-restir-gi-passes.js";
import {
  WebGpuGiEngine,
  ensureExecutorGiEngine,
  setExecutorGiQuality,
  setExecutorRtGiEnabled,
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
    createBindGroup(desc) { return { kind: "bg", desc }; },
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
          const vals = tsNs ?? [1_000_000n, 2_500_000n, 2_500_000n, 4_000_000n, 4_000_000n, 5_000_000n, 5_000_000n, 6_000_000n, 6_000_000n, 7_000_000n, 7_000_000n, 8_000_000n, 8_000_000n, 9_000_000n, 9_000_000n, 10_000_000n, 10_000_000n, 11_000_000n];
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
  const bvhOff = 80;
  const triOff = 112;
  const matOff = 224;
  const lightOff = 352;
  const areaOff = 432;
  const fresnelOff = 496;
  const essOff = 496;
  const iesOff = 496 + 4096;
  const totalBytes = iesOff + 16;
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

  // Verifies selectGiResolution keeps native resolution below the pixel cap and scales proportionally above it.
  it("selects native GI resolution within cap and downscales ultra-wide canvases", () => {
    assert.deepEqual(selectGiResolution(640, 480), { width: 640, height: 480 });
    assert.deepEqual(selectGiResolution(1280, 720), { width: 1280, height: 720 });
    const big = selectGiResolution(2560, 1440);
    assert.ok(big.width * big.height <= MAX_NATIVE_GI_PIXELS);
    assert.ok(big.width >= 1 && big.height >= 1);
    assert.deepEqual(selectGiResolution(0, -5), { width: 1, height: 1 });
  });

  // Verifies layout constants and shader URLs match the WGSL uniform struct sizes.
  it("exports aligned uniform sizes and default shader URLs", () => {
    assert.equal(GI_PARAMS_BYTES, 352);
    assert.equal(DENOISE_PARAMS_BYTES, 192);
    assert.equal(RESERVOIR_STRIDE_BYTES, 64);
    assert.equal(ATROUS_STEPS.length, 4);
    assert.equal(MAX_TS_PASSES, 10);
    assert.ok(DEFAULT_RESTIR_WGSL_URL.href.endsWith("restir_gi.wgsl"));
    assert.ok(DEFAULT_DENOISE_WGSL_URL.href.endsWith("denoise.wgsl"));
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
    assert.equal(frame.giDispatched, true);

    // Live SSS combine dispatches with sssSurfaceMode true when not yet dispatched.
    const sssFrame = { encoder: {}, velocityRendered: true, giDispatched: false, hasOps: false, giTs: null };
    dispatchExecutorRtGiForSss(exec, sssFrame, () => closed.push("sss"));
    assert.equal(calls.length, 2);
    assert.equal(calls[1].sssSurfaceMode, true);
    assert.equal(exec.state.passViews[4], "surf");

    // Baked PBR skips SSS RT GI dispatch.
    bank[pbrIdx][bakedOff] = 1.0;
    const bakedSssFrame = { encoder: {}, velocityRendered: false, giDispatched: false, hasOps: false, giTs: null };
    dispatchExecutorRtGiForSss(exec, bakedSssFrame, () => closed.push("baked-sss"));
    assert.equal(calls.length, 2);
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

    // Dispatch with active probes, velocity, and timestamps.
    const enc = device.createCommandEncoder();
    const res = eng.dispatch(enc, {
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
    });
    assert.equal(res.probesActive, true);
    assert.equal(res.hasTimestamps, true);
    assert.equal(res.queryCount, 18);
    assert.equal(eng.giW, 64);
    assert.equal(eng.giH, 48);
    assert.equal(eng.frameIndex, 1);
    assert.ok(eng.denoisedDiffuseView);
    assert.ok(eng.denoisedSpecView);
    assert.ok(eng.activeProbeEntry);

    // Readback resolves per-stage ms cleanly.
    eng.startTimestampReadback(res.queryCount, res.probesActive);
    await new Promise((r) => setTimeout(r, 0));
    assert.ok(eng.lastGiGpuMs > 0);
    assert.ok(eng.lastStageMs.probesMs > 0);
    assert.ok(eng.lastStageMs.restirMs > 0);
    assert.ok(eng.lastStageMs.denoiseMs > 0);

    // Incremental WGRF refit updates in-place and bumps refitCount; larger BVH reallocates cleanly.
    const ref1 = eng.uploadTraceScene(makeFakeWgrfPacket({ lightByte: 9 }));
    assert.equal(ref1.kind, "refit");
    assert.equal(eng.refitCount, 1);
    const ref2 = eng.uploadTraceScene(makeFakeWgrfPacket({ lightByte: 9, extraBvhBytes: 64 }));
    assert.equal(ref2.kind, "refit");
    assert.equal(eng.refitCount, 2);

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
    const state = createGiEngineState(device, built, { seed: 3 });

    applyFullTracePacket(state, makeFakeWgptPacket());
    rebuildSceneBindGroup(state);
    applyRefitTracePacket(state, makeFakeWgrfPacket());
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

    // Executor attach and toggle helpers.
    const fakeExec = { device, giEngine: null, giEnginePromise: null, rtGiEnabled: false };
    const [e1, e2] = await Promise.all([
      ensureExecutorGiEngine(fakeExec, { restirCode: "// r", denoiseCode: "// d" }),
      ensureExecutorGiEngine(fakeExec, { restirCode: "// r", denoiseCode: "// d" }),
    ]);
    assert.equal(e1, e2);
    assert.equal(e1, fakeExec.giEngine);
    const up = await uploadExecutorTraceScene(fakeExec, makeFakeWgptPacket(), {
      restirCode: "// r",
      denoiseCode: "// d",
    });
    assert.equal(up.kind, "full");
    assert.ok(fakeExec.giEngine instanceof WebGpuGiEngine);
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
    assert.equal(eng._state.giF32[34], 32.0);

    // Odd frame with reduced giSamples amortises probe tracing and runs only 2 atrous passes.
    log.length = 0;
    const enc1 = device.createCommandEncoder();
    const res1 = eng.dispatch(enc1, baseParams);
    assert.equal(res1.probesActive, false);
    const oddPasses = log.filter((e) => e.op === "beginComputePass").map((e) => e.label);
    assert.equal(oddPasses.includes("gi-probe-trace"), false);
    assert.deepEqual(oddPasses.filter((l) => l.startsWith("dn-atrous")), ["dn-atrous-0", "dn-atrous-1"]);
    eng.destroy();
  });

  // Verifies GPU auto probe grid fallback activates when CPU probes are deferred and sizes probe targets from grid counts.
  it("activates auto probe grid from WGPT BVH when CPU probes are absent", async () => {
    const { device } = makeMockComputeDevice({ withTimestamps: false });
    const eng = await WebGpuGiEngine.create(device, { restirCode: "// r", denoiseCode: "// d" });
    const pkt = makeFakeWgptPacket();
    const dv = new DataView(pkt.buffer, 80, 32);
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
