// wgsl-parity-rust.js — Headless Chromium Dawn WGSL shader parity against
// Rust ground-truth `f64` reference payloads (`shadow_filter.rs`, `tonemap.rs`,
// `vision.rs`).

import { runInWebGPUBrowser, siteJsStaticDirs } from "../webgpu-prototype/webgpu-harness.js";
import { loadRustShadowFilterRef, summarizeVariantParity } from "./shadow-filter.js";
import { buildShadowMaps, buildShadowSceneGeometry } from "./webgl2-runner.js";
import {
  loadRustCompositeRef,
  summarizeCompositeVariant,
  summarizeVisionPerceiveInvariants,
} from "./composite-runner.js";

/** Browser-side WGSL `mesh_vert.wgsl` + `pbr.wgsl` shadow-filter parity runner. */
async function renderWgslShadowParityInPage(cfg) {
  if (!navigator.gpu) return { ok: false, error: "navigator.gpu unavailable" };
  const adapter = (await navigator.gpu.requestAdapter({ powerPreference: "high-performance" }))
    || (await navigator.gpu.requestAdapter({ forceFallbackAdapter: true }));
  if (!adapter) return { ok: false, error: "adapter unavailable" };
  const device = await adapter.requestDevice();

  const { UNIFORMS } = await import("/js/command-decode.js");
  const uMod = await import("/js/wgpu-uniforms.js");
  const { createPipelineLayouts, vertexBuffersForKind } = await import("/js/wgpu-pipelines.js");
  const { createNeutralResources, createSharedSamplers, createWgpuMesh } = await import("/js/wgpu-resources.js");

  const vsSrc = await (await fetch("/js/shaders/wgsl/mesh_vert.wgsl")).text();
  const fsSrc = await (await fetch("/js/shaders/wgsl/pbr.wgsl")).text();
  const vsMod = device.createShaderModule({ code: `${uMod.WGSL_UNIFORMS_PREAMBLE}\n${vsSrc}` });
  const fsMod = device.createShaderModule({ code: `${uMod.WGSL_UNIFORMS_PREAMBLE}\n${fsSrc}` });

  const layouts = createPipelineLayouts(device);
  const samplers = createSharedSamplers(device);
  const neutral = createNeutralResources(device);
  const pipeline = device.createRenderPipeline({
    layout: layouts.pipelineLayouts.pbr,
    vertex: { module: vsMod, entryPoint: "vs_main", buffers: vertexBuffersForKind("mesh") },
    fragment: { module: fsMod, entryPoint: "fs_main", targets: [{ format: "rgba32float" }] },
    primitive: { topology: "triangle-list", frontFace: "ccw", cullMode: "none" },
  });

  const size = cfg.size;
  const vCount = cfg.verts.length / 12;
  const posNorm = new Float32Array(vCount * 6);
  const surf = new Float32Array(vCount * 6);
  for (let i = 0; i < vCount; i++) {
    posNorm.set(cfg.verts.slice(i * 12, i * 12 + 6), i * 6);
    surf.set(cfg.verts.slice(i * 12 + 6, i * 12 + 12), i * 6);
  }
  const mesh = createWgpuMesh(device, posNorm, new Uint32Array([0, 1, 2, 3, 4, 5]), surf);
  const shadowTex = device.createTexture({ size: [size, size, 4], format: "r32float", usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST });
  const shadowView = shadowTex.createView({ dimension: "2d-array", baseArrayLayer: 0, arrayLayerCount: 4 });
  const outTex = device.createTexture({ size: [size, size, 1], format: "rgba32float", usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC });
  const bpr = Math.ceil((size * 16) / 256) * 256;
  const readBuf = device.createBuffer({ size: bpr * size, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ });
  const passUbo = device.createBuffer({ size: uMod.PASS_UNIFORM_STRIDE_BYTES, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
  const drawUbo = device.createBuffer({ size: uMod.DRAW_UNIFORM_STRIDE_BYTES, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });

  const bg0 = device.createBindGroup({
    layout: layouts.group0Layout,
    entries: [
      { binding: 0, resource: { buffer: passUbo, offset: 0, size: uMod.PASS_UNIFORM_STRIDE_BYTES } },
      { binding: 1, resource: samplers.linearRepeat },
      { binding: 2, resource: samplers.linearClamp },
      { binding: 3, resource: samplers.nearestClamp },
      { binding: 4, resource: samplers.linearRepeat3d },
      { binding: 5, resource: { buffer: drawUbo, offset: 0, size: uMod.DRAW_UNIFORM_STRIDE_BYTES } },
    ],
  });
  const bg1 = device.createBindGroup({
    layout: layouts.group1Layouts.pbr,
    entries: [
      neutral.neutral[0].view, neutral.neutral[1].view, neutral.neutral[2].view,
      shadowView, neutral.zeroFloat2dArray.view,
      neutral.shadowCube.view, neutral.shadowCube.view, neutral.shadowCube.view, neutral.shadowCube.view,
      neutral.whiteLin.view, neutral.whiteLin.view, neutral.whiteLin.view, neutral.whiteLin.view,
      neutral.zeroFloat2d.view, neutral.zeroFloat2d.view, neutral.zeroFloat2d.view,
    ].map((resource, binding) => ({ binding, resource })),
  });

  const slotIdx = (name) => UNIFORMS.indexOf(name);
  const lights = new Float32Array(32 * 4);
  lights[1] = 1; lights[4] = 1; lights[5] = 1; lights[6] = 1; lights[7] = 1; lights[14] = 1;

  const drawPass = async (lightSize, frame, dataArr) => {
    const flipped = new Float32Array(size * size);
    for (let y = 0; y < size; y++) {
      for (let x = 0; x < size; x++) flipped[(size - 1 - y) * size + x] = dataArr[y * size + x];
    }
    device.queue.writeTexture({ texture: shadowTex, origin: [0, 0, 0] }, flipped, { bytesPerRow: size * 4, rowsPerImage: size }, [size, size, 1]);

    const bank = new Float32Array(uMod.UNIFORM_STRIDE_FLOATS);
    uMod.writeUniformMat4(bank, slotIdx("u_model"), cfg.identity);
    uMod.writeUniformMat4(bank, slotIdx("u_viewProj"), cfg.orthoMat);
    uMod.writeUniformVec4(bank, slotIdx("u_color"), [1, 1, 1, 1]);
    uMod.writeUniformVec4(bank, slotIdx("u_surface"), [1, 0, 0, 1.5]);
    uMod.writeUniformVec4(bank, slotIdx("u_sheen"), [0, 0, 0, 1]);
    uMod.writeUniformVec4(bank, slotIdx("u_film"), [0, 0, 1, 0]);
    uMod.writeUniformVec4(bank, slotIdx("u_eye"), [-size * 0.5, 1e5, size * 0.5, 1]);
    uMod.writeUniformF32(bank, slotIdx("u_exposure"), 3.0);
    uMod.writeUniformF32(bank, slotIdx("u_linearOut"), 1.0);
    uMod.writeUniformVec4(bank, slotIdx("u_uvScale"), [1, 1, 0, 0]);
    uMod.writeUniformVec4(bank, slotIdx("u_triplanar"), [0, 0, 1, 0]);
    uMod.writeUniformVec4(bank, slotIdx("u_cloudShadow"), [0, 0, 1, 0]);
    uMod.writeUniformVec4(bank, slotIdx("u_lightLutParams"), [32, 32, 0, 0]);
    uMod.writeUniformLights(bank, 1, lights);
    uMod.writeUniformMat4(bank, slotIdx("u_shadowMat[0]"), cfg.orthoMat);
    uMod.writeUniformVec4(bank, slotIdx("u_shadowParams[0]"), [1.0, lightSize, 0.0, size]);
    uMod.writeUniformF32(bank, slotIdx("u_shadowFrame"), frame);
    const passDst = new Float32Array(uMod.PASS_UNIFORM_STRIDE_FLOATS);
    const drawDst = new Float32Array(uMod.DRAW_UNIFORM_STRIDE_FLOATS);
    uMod.stampPassUniformMeta(passDst, 0, bank.subarray(0, uMod.PASS_UNIFORM_STRIDE_FLOATS), size, size, { x: 0, y: 0, width: size, height: size });
    uMod.stampDrawUniform(drawDst, 0, bank.subarray(uMod.DRAW_UNIFORM_BANK_OFFSET, uMod.DRAW_UNIFORM_BANK_OFFSET + uMod.DRAW_UNIFORM_STRIDE_FLOATS));
    device.queue.writeBuffer(passUbo, 0, passDst);
    device.queue.writeBuffer(drawUbo, 0, drawDst);

    const enc = device.createCommandEncoder();
    const pass = enc.beginRenderPass({ colorAttachments: [{ view: outTex.createView(), loadOp: "clear", storeOp: "store", clearValue: { r: 0, g: 0, b: 0, a: 1 } }] });
    pass.setPipeline(pipeline); pass.setBindGroup(0, bg0, [0, 0]); pass.setBindGroup(1, bg1);
    pass.setVertexBuffer(0, mesh.vbo); pass.setVertexBuffer(1, mesh.sbo); pass.setVertexBuffer(2, mesh.lmbo); pass.setVertexBuffer(3, mesh.wearbo);
    pass.setIndexBuffer(mesh.ibo, "uint32"); pass.drawIndexed(6, 1, 0, 0, 0); pass.end();
    enc.copyTextureToBuffer({ texture: outTex }, { buffer: readBuf, bytesPerRow: bpr }, [size, size, 1]);
    device.queue.submit([enc.finish()]);
    await readBuf.mapAsync(GPUMapMode.READ);
    const f32 = new Float32Array(readBuf.getMappedRange());
    const stride = bpr / 4;
    const out = new Array(size * size);
    for (let y = 0; y < size; y++) {
      const srcY = size - 1 - y;
      for (let x = 0; x < size; x++) out[y * size + x] = f32[srcY * stride + x * 4];
    }
    readBuf.unmap();
    return out;
  };

  const softLightSize = cfg.softRadius / 1.5;
  const baseline = {
    unlit: await drawPass(softLightSize, 0, cfg.litArr),
    soft0: await drawPass(softLightSize, 0, cfg.edgeArr),
    soft7: await drawPass(softLightSize, 7, cfg.edgeArr),
    soft16: await drawPass(softLightSize, 16, cfg.edgeArr),
    sunHard: await drawPass(cfg.sunLightSize, 0, cfg.edgeArr),
    allDark: await drawPass(softLightSize, 0, cfg.darkArr),
  };
  neutral.destroy();
  return { ok: true, rendered: { baseline } };
}

/** Runs WGSL `pbr.wgsl` shadow-filter parity against Rust `shadow_filter.rs`. */
export async function runWgslShadowParityInBrowser({
  repoRoot,
  rustRef,
  mapSize = 64,
  edgeAngleDeg = 30,
}) {
  const ref = rustRef ?? loadRustShadowFilterRef(repoRoot, { size: mapSize, edgeAngleDeg });
  const geom = buildShadowSceneGeometry(ref.size);
  const maps = buildShadowMaps(ref);
  const run = await runInWebGPUBrowser(
    renderWgslShadowParityInPage,
    {
      size: ref.size,
      verts: geom.verts,
      orthoMat: geom.orthoMat,
      identity: geom.identity,
      edgeArr: Array.from(maps.edgeMap),
      litArr: Array.from(maps.allLitMap),
      darkArr: Array.from(maps.allDarkMap),
      softRadius: ref.softRadius,
      sunLightSize: ref.sunLightSize,
    },
    { repoRoot, staticDirs: siteJsStaticDirs(repoRoot), timeoutMs: 120_000 },
  );
  if (!run.available) return run;
  if (!run.value?.ok) throw new Error(`WGSL shadow parity failed: ${run.value?.error}`);
  return { available: true, rustRef: ref, results: summarizeVariantParity(run.value.rendered, ref) };
}

/** Browser-side WGSL `fullscreen_vert.wgsl` + `composite.wgsl` parity runner. */
async function renderWgslCompositeParityInPage(cfg) {
  if (!navigator.gpu) return { ok: false, error: "navigator.gpu unavailable" };
  const adapter = (await navigator.gpu.requestAdapter({ powerPreference: "high-performance" }))
    || (await navigator.gpu.requestAdapter({ forceFallbackAdapter: true }));
  if (!adapter) return { ok: false, error: "adapter unavailable" };
  const device = await adapter.requestDevice();

  const { UNIFORMS } = await import("/js/command-decode.js");
  const uMod = await import("/js/wgpu-uniforms.js");
  const { createPipelineLayouts } = await import("/js/wgpu-pipelines.js");
  const { createNeutralResources, createSharedSamplers, uploadWgpuFloat2d, uploadWgpuGradingLut3d } =
    await import("/js/wgpu-resources.js");

  const vsSrc = await (await fetch("/js/shaders/wgsl/fullscreen_vert.wgsl")).text();
  const fsSrc = await (await fetch("/js/shaders/wgsl/composite.wgsl")).text();
  const vsMod = device.createShaderModule({ code: `${uMod.WGSL_UNIFORMS_PREAMBLE}\n${vsSrc}` });
  const fsMod = device.createShaderModule({ code: `${uMod.WGSL_UNIFORMS_PREAMBLE}\n${fsSrc}` });

  const layouts = createPipelineLayouts(device);
  const samplers = createSharedSamplers(device);
  const neutral = createNeutralResources(device);
  const pipeline = device.createRenderPipeline({
    layout: layouts.pipelineLayouts.pass,
    vertex: { module: vsMod, entryPoint: "vs_main", buffers: [] },
    fragment: { module: fsMod, entryPoint: "fs_main", targets: [{ format: "rgba32float" }] },
    primitive: { topology: "triangle-list", frontFace: "ccw", cullMode: "none" },
  });

  const rgbListFlipped = (w, h, list) => {
    const arr = new Float32Array(w * h * 4);
    for (let y = 0; y < h; y++) {
      const dstY = h - 1 - y;
      for (let x = 0; x < w; x++) {
        const s = list[y * w + x], d = (dstY * w + x) * 4;
        arr[d] = s[0]; arr[d + 1] = s[1]; arr[d + 2] = s[2]; arr[d + 3] = 1.0;
      }
    }
    return arr;
  };
  const makeTex = (w, h, list) => uploadWgpuFloat2d(device, w, h, rgbListFlipped(w, h, list));
  const ref = cfg.rustRef;
  const blackTex = makeTex(1, 1, [[0, 0, 0]]);
  const tonemapTex = makeTex(ref.tonemap.width, ref.tonemap.height, ref.tonemap.inputs);
  const visionTex = makeTex(ref.visionPerceive.width, ref.visionPerceive.height, ref.visionPerceive.inputs);
  const blurTex = makeTex(ref.visionBlur.width, ref.visionBlur.height, ref.visionBlur.inputs);
  const blurMixedSceneTex = ref.visionBlurMixed
    ? makeTex(ref.visionBlurMixed.width, ref.visionBlurMixed.height, ref.visionBlurMixed.scene)
    : blackTex;
  const blurMixedU1Tex = ref.visionBlurMixed
    ? makeTex(ref.visionBlurMixed.u1Width, ref.visionBlurMixed.u1Height, ref.visionBlurMixed.u1)
    : blackTex;
  const bloomSceneTex = makeTex(ref.bloomComposite.width, ref.bloomComposite.height, ref.bloomComposite.scene);
  const bloomU1Tex = makeTex(ref.bloomComposite.u1Width, ref.bloomComposite.u1Height, ref.bloomComposite.u1);
  const gradeTex = makeTex(ref.grading.width, ref.grading.height, ref.grading.inputs);
  const lutDaylight = uploadWgpuGradingLut3d(device, ref.grading.lutSize, Uint32Array.from(ref.grading.luts.daylight));
  const lutOvercast = uploadWgpuGradingLut3d(device, ref.grading.lutSize, Uint32Array.from(ref.grading.luts.overcast));
  const grainTex = makeTex(1, 1, [ref.grain.input]);
  const rcasTex = makeTex(ref.rcas.width, ref.rcas.height, ref.rcas.inputs);
  const vigTex = Object.fromEntries(ref.vignetteCases.map((vc) => [vc.name, makeTex(1, 1, [vc.input])]));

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

  const drawPass = async (w, h, { src0, src1 = blackTex, lut3d = lutDaylight, pass, vision = [0, 0, 0, 0], lens = [0, 0, 0, 0], grade = [0, 0, 0, 0] }) => {
    const outTex = device.createTexture({ size: [w, h, 1], format: "rgba32float", usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC });
    const bpr = Math.ceil((w * 16) / 256) * 256;
    const readBuf = device.createBuffer({ size: bpr * h, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ });
    const z2d = neutral.zeroFloat2d.view;
    const bg1 = device.createBindGroup({
      layout: layouts.group1Layouts.pass,
      entries: [src0.view, src1.view, neutral.depthOne.view, z2d, z2d, z2d, neutral.zeroFloat2dArray.view, z2d, lut3d.view, z2d, z2d, z2d]
        .map((resource, binding) => ({ binding, resource })),
    });
    const bank = new Float32Array(uMod.UNIFORM_STRIDE_FLOATS);
    uMod.writeUniformVec4(bank, slotIdx("u_pass"), [pass[0], pass[1], 1.0 / w, 1.0 / h]);
    uMod.writeUniformVec4(bank, slotIdx("u_vision"), vision);
    uMod.writeUniformVec4(bank, slotIdx("u_cameraLens"), lens);
    uMod.writeUniformVec4(bank, slotIdx("u_cameraGrade"), grade);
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
        pixels[y * w + x] = [f32[i], f32[i + 1], f32[i + 2]];
      }
    }
    readBuf.unmap(); readBuf.destroy(); outTex.destroy();
    return pixels;
  };

  const vignette = {};
  for (const vc of ref.vignetteCases) vignette[vc.name] = await drawPass(vc.width, vc.height, { src0: vigTex[vc.name], pass: [0, 1], lens: vc.cameraLens });
  const grading = {};
  for (const gc of ref.grading.cases) {
    grading[gc.name] = await drawPass(ref.grading.width, ref.grading.height, { src0: gradeTex, lut3d: gc.lut === "daylight" ? lutDaylight : lutOvercast, pass: [0, 1], grade: [gc.strength, 0, 0, 0] });
  }
  const grain = {};
  for (const gf of ref.grain.frames) grain[String(gf.frame)] = await drawPass(ref.grain.width, ref.grain.height, { src0: grainTex, pass: [0, 1], grade: [0, ref.grain.grainAmp, gf.frame, 0] });
  const rendered = {
    tonemap: await drawPass(ref.tonemap.width, ref.tonemap.height, { src0: tonemapTex, pass: [0, 1] }),
    visionPerceive: await drawPass(ref.visionPerceive.width, ref.visionPerceive.height, { src0: visionTex, pass: [0, 0], vision: [ref.visionPerceive.invExposure, ref.visionPerceive.ppd, 0, 0] }),
    visionBlur: await drawPass(ref.visionBlur.width, ref.visionBlur.height, { src0: blurTex, pass: [0, 0], vision: [ref.visionBlur.invExposure, ref.visionBlur.ppd, 0, 0] }),
    visionBlurMixed: ref.visionBlurMixed
      ? await drawPass(ref.visionBlurMixed.width, ref.visionBlurMixed.height, { src0: blurMixedSceneTex, src1: blurMixedU1Tex, pass: [ref.visionBlurMixed.strength, 0], vision: [ref.visionBlurMixed.invExposure, ref.visionBlurMixed.ppd, 0, 0] })
      : null,
    bloomComposite: await drawPass(ref.bloomComposite.width, ref.bloomComposite.height, { src0: bloomSceneTex, src1: bloomU1Tex, pass: [ref.bloomComposite.strength, 0] }),
    vignette, grading, grain,
    rcas: await drawPass(ref.rcas.width, ref.rcas.height, { src0: rcasTex, pass: [0, 0], grade: [0, 0, 0, ref.rcas.strength] }),
  };
  neutral.destroy();
  return { ok: true, rendered };
}

/** Runs WGSL `composite.wgsl` P0 parity against Rust `tonemap.rs` + `vision.rs`. */
export async function runWgslCompositeParityInBrowser({ repoRoot, rustRef }) {
  const ref = rustRef ?? loadRustCompositeRef(repoRoot);
  const run = await runInWebGPUBrowser(
    renderWgslCompositeParityInPage,
    { rustRef: ref },
    { repoRoot, staticDirs: siteJsStaticDirs(repoRoot), timeoutMs: 120_000 },
  );
  if (!run.available) return run;
  if (!run.value?.ok) throw new Error(`WGSL composite parity failed: ${run.value?.error}`);
  return {
    available: true,
    rustRef: ref,
    results: summarizeCompositeVariant(run.value.rendered, ref),
    visionInvariants: summarizeVisionPerceiveInvariants(run.value.rendered.visionPerceive, ref),
  };
}
