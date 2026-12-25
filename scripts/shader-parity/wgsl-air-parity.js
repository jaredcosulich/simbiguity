// wgsl-air-parity.js — Headless Chromium Dawn WGSL parity for froxel volumetric
// passes (`air_inject.wgsl`, `air_integrate.wgsl`) against the Rust `f64`
// ground-truth payloads produced by `xtask/src/shader_parity_p1_vol.rs`.

import { runInWebGPUBrowser, siteJsStaticDirs } from "../webgpu-prototype/webgpu-harness.js";
import { loadRustP1Ref } from "./p1-runner.js";
import { mergeError, vecError } from "./parity-common.js";

/** Browser-side Dawn WGSL runner for `air_inject.wgsl` and `air_integrate.wgsl`. */
async function renderWgslAirParityInPage(cfg) {
  if (!navigator.gpu) return { ok: false, error: "navigator.gpu unavailable" };
  const adapter = (await navigator.gpu.requestAdapter({ powerPreference: "high-performance" }))
    || (await navigator.gpu.requestAdapter({ forceFallbackAdapter: true }));
  if (!adapter) return { ok: false, error: "adapter unavailable" };
  const device = await adapter.requestDevice();

  const { UNIFORMS } = await import("/js/command-decode.js");
  const uMod = await import("/js/wgpu-uniforms.js");
  const { createPipelineLayouts } = await import("/js/wgpu-pipelines.js");
  const { createNeutralResources, createSharedSamplers, uploadWgpuFloat2d } =
    await import("/js/wgpu-resources.js");

  const vsSrc = await (await fetch("/js/shaders/wgsl/fullscreen_vert.wgsl")).text();
  const injSrc = await (await fetch("/js/shaders/wgsl/air_inject.wgsl")).text();
  const intSrc = await (await fetch("/js/shaders/wgsl/air_integrate.wgsl")).text();
  const vsMod = device.createShaderModule({ code: `${uMod.WGSL_UNIFORMS_PREAMBLE}\n${vsSrc}` });
  const injMod = device.createShaderModule({ code: `${uMod.WGSL_UNIFORMS_PREAMBLE}\n${injSrc}` });
  const intMod = device.createShaderModule({ code: `${uMod.WGSL_UNIFORMS_PREAMBLE}\n${intSrc}` });

  const layouts = createPipelineLayouts(device);
  const samplers = createSharedSamplers(device);
  const neutral = createNeutralResources(device);
  const injPipe = device.createRenderPipeline({
    layout: layouts.pipelineLayouts.air,
    vertex: { module: vsMod, entryPoint: "vs_main", buffers: [] },
    fragment: { module: injMod, entryPoint: "fs_main", targets: [{ format: "rgba32float" }] },
    primitive: { topology: "triangle-list", frontFace: "ccw", cullMode: "none" },
  });
  const intPipe = device.createRenderPipeline({
    layout: layouts.pipelineLayouts.pass,
    vertex: { module: vsMod, entryPoint: "vs_main", buffers: [] },
    fragment: { module: intMod, entryPoint: "fs_main", targets: [{ format: "rgba32float" }] },
    primitive: { topology: "triangle-list", frontFace: "ccw", cullMode: "none" },
  });

  const passUbo = device.createBuffer({ size: uMod.PASS_UNIFORM_STRIDE_BYTES, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
  const drawUbo = device.createBuffer({ size: uMod.DRAW_UNIFORM_STRIDE_BYTES, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
  const bg0 = device.createBindGroup({
    layout: layouts.group0Layout,
    entries: [
      { binding: 0, resource: { buffer: passUbo, offset: 0, size: uMod.PASS_UNIFORM_STRIDE_BYTES } },
      { binding: 1, resource: samplers.linearRepeat }, { binding: 2, resource: samplers.linearClamp },
      { binding: 3, resource: samplers.nearestClamp }, { binding: 4, resource: samplers.linearRepeat3d },
      { binding: 5, resource: { buffer: drawUbo, offset: 0, size: uMod.DRAW_UNIFORM_STRIDE_BYTES } },
    ],
  });
  const slotIdx = (name) => UNIFORMS.indexOf(name);

  const rgbaListFlipped = (w, h, list) => {
    const arr = new Float32Array(w * h * 4);
    for (let y = 0; y < h; y++) {
      const dstY = h - 1 - y;
      for (let x = 0; x < w; x++) {
        const s = list[y * w + x] ?? [0, 0, 0, 0];
        const d = (dstY * w + x) * 4;
        arr[d] = s[0]; arr[d + 1] = s[1]; arr[d + 2] = s[2]; arr[d + 3] = s[3] ?? 1.0;
      }
    }
    return arr;
  };

  const runFs = async (pipeline, bg1, fillBank) => {
    const w = 8, h = 8;
    const outTex = device.createTexture({ size: [w, h, 1], format: "rgba32float", usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC });
    const bpr = Math.ceil((w * 16) / 256) * 256;
    const readBuf = device.createBuffer({ size: bpr * h, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ });
    const bank = new Float32Array(uMod.UNIFORM_STRIDE_FLOATS);
    fillBank(bank);
    const passDst = new Float32Array(uMod.PASS_UNIFORM_STRIDE_FLOATS);
    const drawDst = new Float32Array(uMod.DRAW_UNIFORM_STRIDE_FLOATS);
    uMod.stampPassUniformMeta(passDst, 0, bank.subarray(0, uMod.PASS_UNIFORM_STRIDE_FLOATS), w, h, { x: 0, y: 0, width: w, height: h });
    uMod.stampDrawUniform(drawDst, 0, bank.subarray(uMod.DRAW_UNIFORM_BANK_OFFSET, uMod.DRAW_UNIFORM_BANK_OFFSET + uMod.DRAW_UNIFORM_STRIDE_FLOATS));
    device.queue.writeBuffer(passUbo, 0, passDst);
    device.queue.writeBuffer(drawUbo, 0, drawDst);

    const enc = device.createCommandEncoder();
    const rp = enc.beginRenderPass({ colorAttachments: [{ view: outTex.createView(), loadOp: "clear", storeOp: "store", clearValue: { r: 0, g: 0, b: 0, a: 1 } }] });
    rp.setPipeline(pipeline); rp.setBindGroup(0, bg0, [0, 0]); rp.setBindGroup(1, bg1); rp.draw(3, 1, 0, 0); rp.end();
    enc.copyTextureToBuffer({ texture: outTex }, { buffer: readBuf, bytesPerRow: bpr }, [w, h, 1]);
    device.queue.submit([enc.finish()]);
    await readBuf.mapAsync(GPUMapMode.READ);
    const f32 = new Float32Array(readBuf.getMappedRange());
    const stride = bpr / 4;
    const pixels = new Array(w * h);
    for (let y = 0; y < h; y++) {
      const srcY = h - 1 - y;
      for (let x = 0; x < w; x++) {
        const i = srcY * stride + x * 4;
        pixels[y * w + x] = [f32[i], f32[i + 1], f32[i + 2], f32[i + 3]];
      }
    }
    readBuf.unmap(); readBuf.destroy(); outTex.destroy();
    return pixels;
  };

  const airBg1 = device.createBindGroup({
    layout: layouts.group1Layouts.air,
    entries: [
      neutral.depthOne.view, neutral.zeroFloat2dArray.view,
      neutral.shadowCube.view, neutral.shadowCube.view, neutral.shadowCube.view, neutral.shadowCube.view,
      neutral.zeroFloat2d.view,
    ].map((resource, binding) => ({ binding, resource })),
  });
  const makePassBg1 = (src0View) => {
    const z2d = neutral.zeroFloat2d.view;
    return device.createBindGroup({
      layout: layouts.group1Layouts.pass,
      entries: [src0View, z2d, neutral.depthOne.view, z2d, z2d, z2d, neutral.zeroFloat2dArray.view, z2d, neutral.identityLut3d.view, z2d, z2d, z2d]
        .map((resource, binding) => ({ binding, resource })),
    });
  };

  const loc = cfg.rustRef.air.local;
  const ae = cfg.rustRef.air.aerial;
  const mu = loc.mediumUniforms;
  const au = ae.atmosUniforms;

  const injLocal = (await runFs(injPipe, airBg1, (bank) => {
    uMod.writeUniformMat4(bank, slotIdx("u_invViewProj"), loc.invViewProj);
    uMod.writeUniformMat4(bank, slotIdx("u_reproject"), loc.invViewProj);
    uMod.writeUniformVec4(bank, slotIdx("u_eye"), [loc.eye[0], loc.eye[1], loc.eye[2], 1]);
    uMod.writeUniformF32(bank, slotIdx("u_exposure"), loc.exposure);
    uMod.writeUniformF32(bank, slotIdx("u_ambient"), loc.ambient);
    uMod.writeUniformVec4(bank, slotIdx("u_airMedium"), mu[0]);
    uMod.writeUniformVec4(bank, slotIdx("u_airGrid"), mu[1]);
    uMod.writeUniformVec4(bank, slotIdx("u_airVolume0Min"), mu[2]);
    uMod.writeUniformVec4(bank, slotIdx("u_airVolume0Max"), mu[3]);
    uMod.writeUniformVec4(bank, slotIdx("u_airVolume1Min"), mu[4]);
    uMod.writeUniformVec4(bank, slotIdx("u_airVolume1Max"), mu[5]);
    uMod.writeUniformVec4(bank, slotIdx("u_airFroxel"), loc.froxelAtlas);
    uMod.writeUniformVec4(bank, slotIdx("u_airTemporal"), [0, 0, 0, 0]);
    uMod.writeUniformVec4(bank, slotIdx("u_pass"), [loc.jitter, 0, 1 / 8, 1 / 8]);
    const flatLights = new Float32Array(32 * 4);
    flatLights.set(loc.lights.flat());
    uMod.writeUniformLights(bank, loc.lights.length, flatLights);
  })).slice(0, loc.expectedInject.length);

  const injAerial = (await runFs(injPipe, airBg1, (bank) => {
    uMod.writeUniformMat4(bank, slotIdx("u_invViewProj"), ae.invViewProj);
    uMod.writeUniformMat4(bank, slotIdx("u_reproject"), ae.invViewProj);
    uMod.writeUniformVec4(bank, slotIdx("u_eye"), [ae.eye[0], ae.eye[1], ae.eye[2], 1]);
    uMod.writeUniformF32(bank, slotIdx("u_exposure"), ae.exposure);
    uMod.writeUniformVec4(bank, slotIdx("u_airMedium"), [0, 0, 0, ae.froxels[3]]);
    uMod.writeUniformVec4(bank, slotIdx("u_airGrid"), [0, ae.froxels[1], ae.froxels[2], 0]);
    uMod.writeUniformVec4(bank, slotIdx("u_airFroxel"), ae.froxelAtlas);
    uMod.writeUniformVec4(bank, slotIdx("u_airTemporal"), [0, 0, 0, 0]);
    uMod.writeUniformVec4(bank, slotIdx("u_atmosRayleigh"), au[0]);
    uMod.writeUniformVec4(bank, slotIdx("u_atmosAerosol"), au[1]);
    uMod.writeUniformVec4(bank, slotIdx("u_atmosScale"), au[2]);
    uMod.writeUniformVec4(bank, slotIdx("u_atmosSun"), au[3]);
    uMod.writeUniformVec4(bank, slotIdx("u_atmosSunColor"), au[4]);
    uMod.writeUniformVec4(bank, slotIdx("u_atmosSkyColor"), au[5]);
    uMod.writeUniformVec4(bank, slotIdx("u_pass"), [ae.jitter, 0, 1 / 8, 1 / 8]);
  })).slice(0, ae.expectedInject.length);

  const locTex = uploadWgpuFloat2d(device, 8, 8, rgbaListFlipped(8, 8, loc.expectedInject));
  const intLocal = (await runFs(intPipe, makePassBg1(locTex.view), (bank) => {
    uMod.writeUniformMat4(bank, slotIdx("u_invViewProj"), loc.invViewProj);
    uMod.writeUniformVec4(bank, slotIdx("u_eye"), [loc.eye[0], loc.eye[1], loc.eye[2], 1]);
    uMod.writeUniformVec4(bank, slotIdx("u_airMedium"), mu[0]);
    uMod.writeUniformVec4(bank, slotIdx("u_airGrid"), mu[1]);
    uMod.writeUniformVec4(bank, slotIdx("u_airFroxel"), loc.froxelAtlas);
  })).slice(0, loc.expectedIntegrate.length);

  const aeTex = uploadWgpuFloat2d(device, 8, 8, rgbaListFlipped(8, 8, ae.expectedInject));
  const intAerial = (await runFs(intPipe, makePassBg1(aeTex.view), (bank) => {
    uMod.writeUniformMat4(bank, slotIdx("u_invViewProj"), ae.invViewProj);
    uMod.writeUniformVec4(bank, slotIdx("u_eye"), [ae.eye[0], ae.eye[1], ae.eye[2], 1]);
    uMod.writeUniformVec4(bank, slotIdx("u_airMedium"), [0, 0, 0, ae.froxels[3]]);
    uMod.writeUniformVec4(bank, slotIdx("u_airGrid"), [0, ae.froxels[1], ae.froxels[2], 0]);
    uMod.writeUniformVec4(bank, slotIdx("u_airFroxel"), ae.froxelAtlas);
    uMod.writeUniformVec4(bank, slotIdx("u_atmosRayleigh"), au[0]);
    uMod.writeUniformVec4(bank, slotIdx("u_atmosAerosol"), au[1]);
    uMod.writeUniformVec4(bank, slotIdx("u_atmosScale"), au[2]);
  })).slice(0, ae.expectedIntegrate.length);

  neutral.destroy();
  return { ok: true, rendered: { airInject: { local: injLocal, aerial: injAerial }, airIntegrate: { local: intLocal, aerial: intAerial } } };
}

/** Summarizes WGSL `air_inject.wgsl` and `air_integrate.wgsl` max absolute error against Rust. */
export function summarizeWgslAirParity(rendered, ref) {
  const arrErr = (actual, expected) => {
    let e = { maxAbs: 0, maxRel: 0 };
    for (let i = 0; i < expected.length; i++) {
      e = mergeError(e, vecError(actual[i], expected[i]));
    }
    return e;
  };
  const airInjectLocal = arrErr(rendered.airInject.local, ref.air.local.expectedInject);
  const airInjectAerial = arrErr(rendered.airInject.aerial, ref.air.aerial.expectedInject);
  const airIntegrateLocal = arrErr(rendered.airIntegrate.local, ref.air.local.expectedIntegrate);
  const airIntegrateAerial = arrErr(rendered.airIntegrate.aerial, ref.air.aerial.expectedIntegrate);
  return {
    airInject: mergeError(airInjectLocal, airInjectAerial),
    airIntegrate: mergeError(airIntegrateLocal, airIntegrateAerial),
    airInjectLocal,
    airInjectAerial,
    airIntegrateLocal,
    airIntegrateAerial,
  };
}

/** Runs WGSL `air_inject.wgsl` + `air_integrate.wgsl` parity against Rust `froxel_volume`. */
export async function runWgslAirParityInBrowser({ repoRoot, rustRef }) {
  const ref = rustRef ?? loadRustP1Ref(repoRoot);
  const run = await runInWebGPUBrowser(
    renderWgslAirParityInPage,
    { rustRef: ref },
    { repoRoot, staticDirs: siteJsStaticDirs(repoRoot), timeoutMs: 120_000 },
  );
  if (!run.available) return run;
  if (!run.value?.ok) throw new Error(`WGSL air parity failed: ${run.value?.error}`);
  return { available: true, rustRef: ref, results: summarizeWgslAirParity(run.value.rendered, ref) };
}
