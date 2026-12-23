// wgpu-vertex-layouts.js — WebGPU vertex buffer layout descriptors per shader
// kind (`fullscreen`, `pos_norm`, `mesh`, `mesh_skinned`, instanced variants).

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
  "mesh_skinned_vert.wgsl": "mesh_skinned",
});

const POS_NORM_SLOT = Object.freeze({
  arrayStride: 24,
  stepMode: "vertex",
  attributes: [
    { shaderLocation: 0, offset: 0, format: "float32x3" },
    { shaderLocation: 1, offset: 12, format: "float32x3" },
  ],
});

const POS_ONLY_SLOT = Object.freeze({
  arrayStride: 24,
  stepMode: "vertex",
  attributes: [{ shaderLocation: 0, offset: 0, format: "float32x3" }],
});

const SURFACE_SLOT = Object.freeze({
  arrayStride: 24,
  stepMode: "vertex",
  attributes: [
    { shaderLocation: 3, offset: 0, format: "float32x2" },
    { shaderLocation: 4, offset: 8, format: "float32x4" },
  ],
});

const UV_ONLY_SLOT = Object.freeze({
  arrayStride: 24,
  stepMode: "vertex",
  attributes: [{ shaderLocation: 3, offset: 0, format: "float32x2" }],
});

const LIGHTMAP_SLOT = Object.freeze({
  arrayStride: 8,
  stepMode: "vertex",
  attributes: [{ shaderLocation: 8, offset: 0, format: "float32x2" }],
});

const WEAR_SLOT = Object.freeze({
  arrayStride: 4,
  stepMode: "vertex",
  attributes: [{ shaderLocation: 9, offset: 0, format: "unorm8x4" }],
});

const SKIN_SLOT = Object.freeze({
  arrayStride: 32,
  stepMode: "vertex",
  attributes: [
    { shaderLocation: 9, offset: 0, format: "float32x4" },
    { shaderLocation: 10, offset: 16, format: "float32x4" },
  ],
});

const INSTANCE_OFFSET_SLOT = Object.freeze({
  arrayStride: 12,
  stepMode: "instance",
  attributes: [{ shaderLocation: 2, offset: 0, format: "float32x3" }],
});

const INSTANCE_XFORM_SLOT = Object.freeze({
  arrayStride: 48,
  stepMode: "instance",
  attributes: [
    { shaderLocation: 5, offset: 0, format: "float32x4" },
    { shaderLocation: 6, offset: 16, format: "float32x4" },
    { shaderLocation: 7, offset: 32, format: "float32x4" },
  ],
});

const INSTANCE_DEPTH_SLOT = Object.freeze({
  arrayStride: 48,
  stepMode: "instance",
  attributes: [
    { shaderLocation: 5, offset: 0, format: "float32x4" },
    { shaderLocation: 6, offset: 16, format: "float32x4" },
  ],
});

/** Returns GPUVertexBufferLayout[] for a vertex shader kind. */
export function vertexBuffersForKind(kind) {
  switch (kind) {
    case "fullscreen":
      return [];
    case "pos_norm":
      return [POS_NORM_SLOT];
    case "mesh":
      return [POS_NORM_SLOT, SURFACE_SLOT, LIGHTMAP_SLOT, WEAR_SLOT];
    case "instanced":
      return [POS_NORM_SLOT, INSTANCE_OFFSET_SLOT];
    case "instanced_xform":
      return [POS_NORM_SLOT, SURFACE_SLOT, INSTANCE_XFORM_SLOT];
    case "impostor":
      return [POS_ONLY_SLOT, UV_ONLY_SLOT, INSTANCE_XFORM_SLOT];
    case "instanced_depth":
      return [POS_ONLY_SLOT, UV_ONLY_SLOT, INSTANCE_DEPTH_SLOT];
    case "mesh_skinned":
      return [POS_NORM_SLOT, SURFACE_SLOT, LIGHTMAP_SLOT, SKIN_SLOT];
    default:
      throw new Error(`Unknown vertex layout kind: ${kind}`);
  }
}
