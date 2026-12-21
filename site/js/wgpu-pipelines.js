// wgpu-pipelines.js — 30-program WGSL shader registry, bind-group layout
// families, shader module compilation, and GPURenderPipeline cache.

import { CommandBufferError } from "./command-decode.js";
import {
  DRAW_UNIFORM_STRIDE_BYTES,
  PASS_UNIFORM_STRIDE_BYTES,
  WGSL_UNIFORMS_PREAMBLE,
} from "./wgpu-uniforms.js";

/**
 * WGSL vertex/fragment shader file pairs per Rust `Program` id (0..29),
 * matching `webgl2-executor.js::PROGRAMS` order exactly.
 */
export const WGSL_PROGRAMS = Object.freeze([
  ["mesh_vert.wgsl", "unlit.wgsl"],           // 0: Unlit
  ["mesh_vert.wgsl", "lit.wgsl"],             // 1: Lit
  ["mesh_vert.wgsl", "glow.wgsl"],            // 2: Glow
  ["instanced_vert.wgsl", "instanced.wgsl"],  // 3: Instanced
  ["mesh_vert.wgsl", "pbr.wgsl"],             // 4: Pbr
  ["fullscreen_vert.wgsl", "bloom_down.wgsl"],// 5: BloomDown
  ["fullscreen_vert.wgsl", "bloom_up.wgsl"],  // 6: BloomUp
  ["fullscreen_vert.wgsl", "composite.wgsl"], // 7: Tonemap
  ["mesh_vert.wgsl", "depth.wgsl"],           // 8: Depth
  ["fullscreen_vert.wgsl", "taa.wgsl"],       // 9: Taa
  ["fullscreen_vert.wgsl", "air.wgsl"],       // 10: Air
  ["fullscreen_vert.wgsl", "air_apply.wgsl"], // 11: AirApply
  ["instanced_vert.wgsl", "motes.wgsl"],      // 12: Motes
  ["mesh_vert.wgsl", "volume.wgsl"],          // 13: Volume
  ["fullscreen_vert.wgsl", "gtao.wgsl"],      // 14: Gtao
  ["fullscreen_vert.wgsl", "ssr.wgsl"],       // 15: Ssr
  ["mesh_vert.wgsl", "transmission.wgsl"],    // 16: Transmission
  ["fullscreen_vert.wgsl", "sss.wgsl"],       // 17: Sss
  ["fullscreen_vert.wgsl", "clouds.wgsl"],    // 18: Clouds
  ["fullscreen_vert.wgsl", "cloud_apply.wgsl"],// 19: CloudApply
  ["fullscreen_vert.wgsl", "cloud_shadow.wgsl"],// 20: CloudShadow
  ["terrain_vert.wgsl", "pbr.wgsl"],          // 21: Terrain
  ["instanced_xform_vert.wgsl", "pbr.wgsl"],  // 22: InstancedXform
  ["impostor_vert.wgsl", "impostor.wgsl"],    // 23: Impostor
  ["grass_vert.wgsl", "grass.wgsl"],          // 24: Grass
  ["ocean_vert.wgsl", "water.wgsl"],          // 25: Ocean
  ["fullscreen_vert.wgsl", "dof.wgsl"],       // 26: Dof
  ["fullscreen_vert.wgsl", "motion_blur.wgsl"],// 27: MotionBlur
  ["mesh_vert.wgsl", "velocity.wgsl"],        // 28: Velocity
  ["instanced_depth_vert.wgsl", "depth.wgsl"],// 29: InstancedDepth
]);

/** Full-screen program ids drawn via `FullscreenPass`. */
export const WGPU_PASS_PROGRAMS = Object.freeze(
  new Set(WGSL_PROGRAMS.flatMap(([vs], id) => (vs === "fullscreen_vert.wgsl" ? [id] : []))),
);

/** Group 1 texture layout family for each program id (0..29). */
export const PROGRAM_LAYOUT_FAMILY = Object.freeze([
  "none",          // 0 unlit
  "none",          // 1 lit
  "none",          // 2 glow
  "none",          // 3 instanced
  "pbr",           // 4 pbr
  "pass",          // 5 bloom_down
  "pass",          // 6 bloom_up
  "pass",          // 7 composite
  "depth",         // 8 depth
  "pass",          // 9 taa
  "air",           // 10 air
  "pass",          // 11 air_apply
  "air",           // 12 motes
  "volume_clouds", // 13 volume
  "pass",          // 14 gtao
  "pass",          // 15 ssr
  "transmission",  // 16 transmission
  "pass",          // 17 sss
  "volume_clouds", // 18 clouds
  "pass",          // 19 cloud_apply
  "volume_clouds", // 20 cloud_shadow
  "pbr",           // 21 terrain
  "pbr",           // 22 instanced_xform
  "pbr",           // 23 impostor
  "pbr",           // 24 grass
  "pbr",           // 25 ocean
  "pass",          // 26 dof
  "pass",          // 27 motion_blur
  "pass",          // 28 velocity
  "depth",         // 29 instanced_depth
]);

/** Vertex buffer layout kind per vertex shader file name. */
export const VERTEX_LAYOUT_KIND = Object.freeze({
  "fullscreen_vert.wgsl": "fullscreen",
  "mesh_vert.wgsl": "mesh",
  "terrain_vert.wgsl": "pos_norm",
  "ocean_vert.wgsl": "pos_norm",
  "instanced_vert.wgsl": "instanced",
  "instanced_xform_vert.wgsl": "instanced_xform",
  "grass_vert.wgsl": "instanced_xform",
  "impostor_vert.wgsl": "impostor",
  "instanced_depth_vert.wgsl": "instanced_depth",
});

/** Returns GPUVertexBufferLayout[] for a vertex shader kind. */
export function vertexBuffersForKind(kind) {
  switch (kind) {
    case "fullscreen":
      return [];
    case "pos_norm":
      return [{
        arrayStride: 24,
        stepMode: "vertex",
        attributes: [
          { shaderLocation: 0, offset: 0, format: "float32x3" },
          { shaderLocation: 1, offset: 12, format: "float32x3" },
        ],
      }];
    case "mesh":
      return [
        {
          arrayStride: 24,
          stepMode: "vertex",
          attributes: [
            { shaderLocation: 0, offset: 0, format: "float32x3" },
            { shaderLocation: 1, offset: 12, format: "float32x3" },
          ],
        },
        {
          arrayStride: 24,
          stepMode: "vertex",
          attributes: [
            { shaderLocation: 3, offset: 0, format: "float32x2" },
            { shaderLocation: 4, offset: 8, format: "float32x4" },
          ],
        },
        {
          arrayStride: 8,
          stepMode: "vertex",
          attributes: [{ shaderLocation: 8, offset: 0, format: "float32x2" }],
        },
      ];
    case "instanced":
      return [
        {
          arrayStride: 24,
          stepMode: "vertex",
          attributes: [
            { shaderLocation: 0, offset: 0, format: "float32x3" },
            { shaderLocation: 1, offset: 12, format: "float32x3" },
          ],
        },
        {
          arrayStride: 12,
          stepMode: "instance",
          attributes: [{ shaderLocation: 2, offset: 0, format: "float32x3" }],
        },
      ];
    case "instanced_xform":
      return [
        {
          arrayStride: 24,
          stepMode: "vertex",
          attributes: [
            { shaderLocation: 0, offset: 0, format: "float32x3" },
            { shaderLocation: 1, offset: 12, format: "float32x3" },
          ],
        },
        {
          arrayStride: 24,
          stepMode: "vertex",
          attributes: [
            { shaderLocation: 3, offset: 0, format: "float32x2" },
            { shaderLocation: 4, offset: 8, format: "float32x4" },
          ],
        },
        {
          arrayStride: 48,
          stepMode: "instance",
          attributes: [
            { shaderLocation: 5, offset: 0, format: "float32x4" },
            { shaderLocation: 6, offset: 16, format: "float32x4" },
            { shaderLocation: 7, offset: 32, format: "float32x4" },
          ],
        },
      ];
    case "impostor":
      return [
        {
          arrayStride: 24,
          stepMode: "vertex",
          attributes: [{ shaderLocation: 0, offset: 0, format: "float32x3" }],
        },
        {
          arrayStride: 24,
          stepMode: "vertex",
          attributes: [{ shaderLocation: 3, offset: 0, format: "float32x2" }],
        },
        {
          arrayStride: 48,
          stepMode: "instance",
          attributes: [
            { shaderLocation: 5, offset: 0, format: "float32x4" },
            { shaderLocation: 6, offset: 16, format: "float32x4" },
            { shaderLocation: 7, offset: 32, format: "float32x4" },
          ],
        },
      ];
    case "instanced_depth":
      return [
        {
          arrayStride: 24,
          stepMode: "vertex",
          attributes: [{ shaderLocation: 0, offset: 0, format: "float32x3" }],
        },
        {
          arrayStride: 24,
          stepMode: "vertex",
          attributes: [{ shaderLocation: 3, offset: 0, format: "float32x2" }],
        },
        {
          arrayStride: 48,
          stepMode: "instance",
          attributes: [
            { shaderLocation: 5, offset: 0, format: "float32x4" },
            { shaderLocation: 6, offset: 16, format: "float32x4" },
          ],
        },
      ];
    default:
      throw new Error(`Unknown vertex layout kind: ${kind}`);
  }
}

/** Creates Group 0 and all 7 Group 1 bind-group layouts + matching pipeline layouts. */
export function createPipelineLayouts(device) {
  const V = globalThis.GPUShaderStage.VERTEX;
  const F = globalThis.GPUShaderStage.FRAGMENT;
  const VF = V | F;

  const group0Layout = device.createBindGroupLayout({
    label: "simbiguity-group0-uniforms-samplers",
    entries: [
      { binding: 0, visibility: VF, buffer: { type: "uniform", hasDynamicOffset: true, minBindingSize: PASS_UNIFORM_STRIDE_BYTES } },
      { binding: 1, visibility: VF, sampler: { type: "filtering" } },
      { binding: 2, visibility: VF, sampler: { type: "filtering" } },
      { binding: 3, visibility: VF, sampler: { type: "non-filtering" } },
      { binding: 4, visibility: VF, sampler: { type: "filtering" } },
      { binding: 5, visibility: VF, buffer: { type: "uniform", hasDynamicOffset: true, minBindingSize: DRAW_UNIFORM_STRIDE_BYTES } },
    ],
  });

  const tex = (binding, visibility, sampleType = "float", viewDimension = "2d") => ({
    binding,
    visibility,
    texture: { sampleType, viewDimension },
  });

  const specs = {
    none: [],
    pbr: [
      tex(0, F, "float", "2d"),                // t_albedo
      tex(1, F, "float", "2d"),                // t_metalRough
      tex(2, F, "float", "2d"),                // t_normal
      tex(3, F, "unfilterable-float", "2d-array"), // t_shadowMaps
      tex(4, F, "float", "2d-array"),          // t_bakedAtlas
      tex(5, F, "unfilterable-float", "cube"), // t_shadowCube0
      tex(6, F, "unfilterable-float", "cube"), // t_shadowCube1
      tex(7, F, "unfilterable-float", "cube"), // t_shadowCube2
      tex(8, F, "unfilterable-float", "cube"), // t_shadowCube3
      tex(9, VF, "float", "2d"),               // t_heightMap / t_terrainHeightMap
      tex(10, F, "float", "2d"),               // t_projMap / t_cloudShadowMap
      tex(11, F, "float", "2d"),               // t_essLut / t_lightLut
      tex(12, F, "float", "2d"),               // t_fresnelLut
      tex(13, F, "float", "2d"),               // t_probes
      tex(14, F, "float", "2d"),               // t_skyIbl
      tex(15, F, "float", "2d"),               // t_reflProbes
    ],
    pass: [
      tex(0, F, "float", "2d"),                // t_src0
      tex(1, F, "float", "2d"),                // t_src1
      tex(2, F, "unfilterable-float", "2d"),   // t_src2 (depth or unfilterable)
      tex(3, F, "float", "2d"),                // t_src3
      tex(4, F, "float", "2d"),                // t_src4
      tex(5, F, "float", "2d"),                // t_probes
      tex(6, F, "float", "2d-array"),          // t_bakedAtlas
      tex(7, F, "float", "2d"),                // t_skyIbl
      tex(8, F, "float", "3d"),                // t_gradingLut
      tex(9, F, "float", "2d"),                // t_reflProbes
      tex(10, F, "float", "2d"),               // t_rtDiffuse (ReSTIR GI denoised E/PI)
      tex(11, F, "float", "2d"),               // t_rtSpec (RT glossy reflections)
    ],
    air: [
      tex(0, F, "unfilterable-float", "2d"),   // t_src2 (depth)
      tex(1, F, "unfilterable-float", "2d-array"), // t_shadowMaps
      tex(2, F, "unfilterable-float", "cube"), // t_shadowCube0
      tex(3, F, "unfilterable-float", "cube"), // t_shadowCube1
      tex(4, F, "unfilterable-float", "cube"), // t_shadowCube2
      tex(5, F, "unfilterable-float", "cube"), // t_shadowCube3
    ],
    volume_clouds: [
      tex(0, F, "float", "3d"),                // t_volume
      tex(1, F, "unfilterable-float", "2d"),   // t_src2 (depth)
      tex(2, F, "float", "2d"),                // t_cloudCoverageMap
      tex(3, F, "float", "3d"),                // t_cloudDetail
      tex(4, F, "float", "2d"),                // t_src0 (previous cloud history)
    ],
    transmission: [
      tex(0, F, "float", "2d"),                // t_src0
      tex(1, F, "float", "2d"),                // t_src1
      tex(2, F, "float", "2d"),                // t_src2 (linear color)
      tex(3, F, "float", "2d"),                // t_src3
      tex(4, F, "float", "2d"),                // t_src4
    ],
    depth: [
      tex(0, F, "float", "2d"),                // t_albedo (alpha-cutout shadows)
    ],
    simple_mesh: [
      tex(0, F, "float", "2d"),                // t_albedo
      tex(1, V, "float", "2d"),                // t_grassBendMap
    ],
  };

  const group1Layouts = {};
  const pipelineLayouts = {};
  for (const [family, entries] of Object.entries(specs)) {
    const g1 = device.createBindGroupLayout({ label: `simbiguity-group1-${family}`, entries });
    group1Layouts[family] = g1;
    pipelineLayouts[family] = device.createPipelineLayout({
      label: `simbiguity-layout-${family}`,
      bindGroupLayouts: entries.length > 0 ? [group0Layout, g1] : [group0Layout],
    });
  }
  return { group0Layout, group1Layouts, pipelineLayouts };
}

/** Builds a cache key uniquely identifying a GPURenderPipeline state tuple. */
export function buildPipelineKey(programId, colorFormat, colorCount, hasDepth, blendMode, depthTest, depthWrite, cullMode) {
  return `${programId}:${colorFormat}:${colorCount}:${hasDepth ? 1 : 0}:${blendMode}:${depthTest ? 1 : 0}:${depthWrite ? 1 : 0}:${cullMode}`;
}

function blendForMode(mode, colorFormat) {
  if (mode === 0 || colorFormat === "r32float") return undefined;
  if (mode === 1) {
    return {
      color: { srcFactor: "src-alpha", dstFactor: "one-minus-src-alpha", operation: "add" },
      alpha: { srcFactor: "src-alpha", dstFactor: "one-minus-src-alpha", operation: "add" },
    };
  }
  return {
    color: { srcFactor: "one", dstFactor: "one", operation: "add" },
    alpha: { srcFactor: "one", dstFactor: "one", operation: "add" },
  };
}

function cullForMode(mode) {
  if (mode === 2) return "none";
  return mode === 1 ? "front" : "back";
}

/** Builds a WebGPU `GPURenderPipelineDescriptor` from a normalized pipeline state tuple. */
export function buildPipelineDescriptor(exec, spec, key) {
  const [vsName, fsName] = WGSL_PROGRAMS[spec.programId];
  const vsModule = getOrCompileModule(exec.device, exec.modules, exec.sources, vsName);
  const fsModule = getOrCompileModule(exec.device, exec.modules, exec.sources, fsName);
  const family = PROGRAM_LAYOUT_FAMILY[spec.programId];
  const blend = blendForMode(spec.blendMode, spec.colorFormat);
  const targets = Array.from({ length: spec.colorCount }, () =>
    blend ? { format: spec.colorFormat, blend } : { format: spec.colorFormat },
  );
  const desc = {
    label: `${vsName}+${fsName} [${key}]`,
    layout: exec.layouts.pipelineLayouts[family],
    vertex: {
      module: vsModule,
      entryPoint: "vs_main",
      buffers: vertexBuffersForKind(VERTEX_LAYOUT_KIND[vsName]),
    },
    fragment: {
      module: fsModule,
      entryPoint: "fs_main",
      targets,
    },
    primitive: {
      topology: "triangle-list",
      frontFace: "ccw",
      cullMode: cullForMode(spec.cullMode),
    },
  };
  if (spec.hasDepth) {
    desc.depthStencil = {
      format: "depth32float",
      depthWriteEnabled: spec.depthWrite,
      depthCompare: spec.depthTest ? "less" : "always",
    };
  }
  return desc;
}

/** Compiles one WGSL source file with the shared Uniforms preamble, caching by name. */
export function getOrCompileModule(device, moduleCache, sources, name) {
  let mod = moduleCache.get(name);
  if (mod) return mod;
  const body = sources[name];
  if (typeof body !== "string") {
    throw new CommandBufferError(`missing WGSL shader source ${name}`);
  }
  mod = device.createShaderModule({
    label: name,
    code: `${WGSL_UNIFORMS_PREAMBLE}\n${body}`,
  });
  moduleCache.set(name, mod);
  return mod;
}

/** Looks up a ready pipeline (including prewarmed ones) or lazily compiles synchronously. */
export function getOrCreatePipeline(exec, programId, targetSpec, state) {
  if (programId < 0 || programId >= WGSL_PROGRAMS.length) {
    throw new CommandBufferError(`unknown program ${programId}`);
  }
  const isShadowPass =
    (programId === 8 || programId === 29) &&
    Boolean(state.boundTarget?.array || state.boundTarget?.cube);
  const effectiveCull = isShadowPass ? 2 : state.cullMode;
  const key = buildPipelineKey(
    programId,
    targetSpec.colorFormat,
    targetSpec.colorCount,
    targetSpec.hasDepth,
    state.blendMode,
    state.depthTest,
    state.depthWrite,
    effectiveCull,
  );
  const cached = exec.pipelines.get(key);
  if (cached && typeof cached.then !== "function") return cached;

  const desc = buildPipelineDescriptor(
    exec,
    {
      programId,
      colorFormat: targetSpec.colorFormat,
      colorCount: targetSpec.colorCount,
      hasDepth: targetSpec.hasDepth,
      blendMode: state.blendMode,
      depthTest: state.depthTest,
      depthWrite: state.depthWrite,
      cullMode: effectiveCull,
    },
    key,
  );
  const pipeline = exec.device.createRenderPipeline(desc);
  exec.syncPipelineCreateCount = (exec.syncPipelineCreateCount ?? 0) + 1;
  exec.pipelines.set(key, pipeline);
  return pipeline;
}
