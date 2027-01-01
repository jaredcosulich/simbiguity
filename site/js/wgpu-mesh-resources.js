// wgpu-mesh-resources.js — GPU vertex/index/auxiliary buffer allocation,
// in-place updates, and variable-topology replacement for WebGPU meshes.

import {
  alignBufferBytes,
  buildDefaultLightmapUvs,
  buildDefaultSurface,
} from "./wgpu-texture-pack.js";

/** Allocates and uploads a 4-byte-aligned WebGPU buffer from a typed array. */
function createUploadedBuffer(device, typedArray, usage) {
  const byteLength = typedArray.byteLength;
  const size = alignBufferBytes(byteLength);
  const buf = device.createBuffer({ size, usage: usage | globalThis.GPUBufferUsage.COPY_DST });
  const bytes = new Uint8Array(typedArray.buffer, typedArray.byteOffset, byteLength);
  if (size === byteLength) {
    device.queue.writeBuffer(buf, 0, bytes);
  } else {
    const padded = new Uint8Array(size);
    padded.set(bytes);
    device.queue.writeBuffer(buf, 0, padded);
  }
  return buf;
}

/** Allocates default surface, lightmap-UV, and wear buffers sized for `vertexCount` vertices. */
function createDefaultAuxBuffers(device, vertexCount, surface = null, lightmapUvs = null, wear = null) {
  const U = globalThis.GPUBufferUsage;
  const surfData = surface && surface.length > 0 ? surface : buildDefaultSurface(vertexCount);
  const lmData = lightmapUvs && lightmapUvs.length > 0 ? lightmapUvs : buildDefaultLightmapUvs(vertexCount);
  const wearData = wear && wear.length === vertexCount * 4 ? wear : new Uint8Array(vertexCount * 4);
  return {
    sbo: createUploadedBuffer(device, surfData, U.VERTEX),
    lmbo: createUploadedBuffer(device, lmData, U.VERTEX),
    wearbo: createUploadedBuffer(device, wearData, U.VERTEX),
    wearBytes: wearData.length,
  };
}

/** Creates GPU vertex/surface/lightmap/wear/skin/index buffers for one uploaded mesh. */
export function createWgpuMesh(
  device,
  vertices,
  indices,
  surface = null,
  lightmapUvs = null,
  skin = null,
  wear = null,
) {
  const U = globalThis.GPUBufferUsage;
  const vertexCount = Math.max(1, Math.floor(vertices.length / 6));
  const aux = createDefaultAuxBuffers(device, vertexCount, surface, lightmapUvs, wear);
  const idxData = indices instanceof Uint32Array ? indices : new Uint32Array(indices);
  return {
    vbo: createUploadedBuffer(device, vertices, U.VERTEX),
    sbo: aux.sbo,
    lmbo: aux.lmbo,
    wearbo: aux.wearbo,
    skbo: skin && skin.length > 0 ? createUploadedBuffer(device, skin, U.VERTEX) : null,
    ibo: createUploadedBuffer(device, idxData, U.INDEX),
    floats: vertices.length,
    wearBytes: aux.wearBytes,
    indexCount: idxData.length,
  };
}

/** Releases a mesh's GPU buffers safely. */
export function destroyWgpuMesh(mesh) {
  if (!mesh) return;
  mesh.vbo?.destroy?.();
  mesh.sbo?.destroy?.();
  mesh.lmbo?.destroy?.();
  mesh.wearbo?.destroy?.();
  mesh.skbo?.destroy?.();
  mesh.ibo?.destroy?.();
}

/** Updates a mesh's normalized RGBA8 wear vertex buffer in place when byte count matches. */
export function updateWgpuMeshWear(device, mesh, wear) {
  if (!mesh || !mesh.wearbo || !wear || wear.length !== mesh.wearBytes) return false;
  const bytes = wear instanceof Uint8Array
    ? wear
    : new Uint8Array(wear.buffer, wear.byteOffset, wear.byteLength);
  device.queue.writeBuffer(mesh.wearbo, 0, bytes);
  return true;
}

/** Updates a mesh's position+normal vertex buffer in place when float count matches. */
export function updateWgpuMesh(device, mesh, vertices) {
  if (vertices.length !== mesh.floats) return false;
  device.queue.writeBuffer(
    mesh.vbo,
    0,
    new Uint8Array(vertices.buffer, vertices.byteOffset, vertices.byteLength),
  );
  return true;
}

/**
 * Replaces a mesh's vertex and index buffers for variable-topology geometry
 * (opcode 50 `ReplaceMesh`), growing auxiliary default attribute buffers when
 * the vertex count exceeds their current capacity.
 */
export function replaceWgpuMesh(device, mesh, vertices, indices) {
  if (!mesh || vertices.length % 6 !== 0 || indices.length % 3 !== 0) return false;
  const U = globalThis.GPUBufferUsage;
  const vertexCount = Math.max(1, Math.floor(vertices.length / 6));
  const idxData = indices instanceof Uint32Array ? indices : new Uint32Array(indices);
  mesh.vbo?.destroy?.();
  mesh.ibo?.destroy?.();
  mesh.vbo = createUploadedBuffer(device, vertices, U.VERTEX);
  mesh.ibo = createUploadedBuffer(device, idxData, U.INDEX);
  if (vertexCount * 4 > mesh.wearBytes) {
    mesh.sbo?.destroy?.();
    mesh.lmbo?.destroy?.();
    mesh.wearbo?.destroy?.();
    const aux = createDefaultAuxBuffers(device, vertexCount);
    mesh.sbo = aux.sbo;
    mesh.lmbo = aux.lmbo;
    mesh.wearbo = aux.wearbo;
    mesh.wearBytes = aux.wearBytes;
  }
  mesh.floats = vertices.length;
  mesh.indexCount = idxData.length;
  return true;
}
