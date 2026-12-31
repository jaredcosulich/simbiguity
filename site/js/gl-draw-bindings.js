// gl-draw-bindings.js — WebGL2 mesh, render-target attachment, pass draw, and
// light-uniform binding helpers used by WebGL2Executor and re-exported from
// `gl-bindings.js`.

import {
  CommandBufferError, LIGHT_SPECTRAL_STRIDE, MAX_LIGHTS, TARGET_GI_SCENE, TARGET_SCENE,
} from "./command-decode.js";
import { replaceMeshGeometry, updateMeshVertices } from "./gl-ops.js";
import { colorImages } from "./gl-setup.js";

/** Clears the bound framebuffer and zeros auxiliary scene/GI attachments. */
export function clearBoundTarget(gl, bound, rgba) {
  gl.depthMask(true);
  gl.clearColor(...rgba);
  gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
  if (bound?.format === TARGET_SCENE || bound?.format === TARGET_GI_SCENE) {
    for (let k = 1; k < colorImages(bound.format); k++) gl.clearBufferfv(gl.COLOR, k, [0, 0, 0, 0]);
  }
}

/** Binds an uploaded mesh VAO by id, throwing if never uploaded. */
export function bindUploadedMesh(gl, meshes, id) {
  const m = meshes.get(id);
  if (!m) throw new CommandBufferError(`mesh ${id} was never uploaded`);
  gl.bindVertexArray(m.vao);
}

/** Updates an uploaded mesh's vertex buffer in place, validating float count. */
export function updateUploadedMesh(gl, meshes, id, vertices) {
  const m = meshes.get(id);
  if (!m) throw new CommandBufferError(`mesh ${id} was never uploaded`);
  gl.bindVertexArray(null);
  if (!updateMeshVertices(gl, m, vertices)) {
    throw new CommandBufferError(`mesh ${id} has ${m.floats} vertex floats, update has ${vertices.length}`);
  }
}

/** Replaces an uploaded mesh's vertices and triangle indices (variable topology). */
export function replaceUploadedMesh(gl, meshes, id, vertices, indices) {
  const m = meshes.get(id);
  if (!m) throw new CommandBufferError(`mesh ${id} was never uploaded`);
  if (!replaceMeshGeometry(gl, m, vertices, indices)) {
    throw new CommandBufferError(
      `mesh ${id} replace has invalid counts (${vertices.length} floats, ${indices.length} indices)`,
    );
  }
}

/** Attaches one face of a cube render target and returns the target to mark bound. */
export function attachCubeFace(gl, target, targetId, face) {
  if (!target.cube) throw new CommandBufferError(`target ${targetId} is not a cube`);
  gl.bindFramebuffer(gl.FRAMEBUFFER, target.fbo);
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_CUBE_MAP_POSITIVE_X + face, target.textures[0], 0);
  return target;
}

/** Attaches one layer of a flat shadow-map array target and returns the target to mark bound. */
export function attachShadowLayer(gl, target, targetId, layer) {
  if (!target.array) throw new CommandBufferError(`target ${targetId} is not a shadow array`);
  gl.bindFramebuffer(gl.FRAMEBUFFER, target.fbo);
  gl.framebufferTextureLayer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, target.textures[0], 0, layer);
  return target;
}

/** Validates and draws a full-screen triangle pass. */
export function drawFullscreenPass(gl, passPrograms, currentId, id) {
  if (!passPrograms.has(id)) {
    throw new CommandBufferError(`program ${id} is not a full-screen pass`);
  }
  if (id !== currentId) throw new CommandBufferError(`pass ${id} drawn while program ${currentId} is bound`);
  gl.bindVertexArray(null);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
}

/** Uploads the PBR light array uniform on the currently bound program. */
export function setLightsUniform(gl, current, count, value) {
  if (!current) throw new CommandBufferError("lights set before any program");
  if (count > 0) gl.uniform4fv(current.lights, value);
  gl.uniform1i(current.lightCount, count);
}

/** Uploads the PBR per-light 8-band spectral array uniform (`u_lightBands[16]`). */
export function setLightSpectraUniform(gl, current, count, value) {
  if (!current) throw new CommandBufferError("light spectra set before any program");
  if (!current.lightBands) return;
  const total = MAX_LIGHTS * LIGHT_SPECTRAL_STRIDE;
  const padded = new Float32Array(total);
  const n = Math.min(count * LIGHT_SPECTRAL_STRIDE, total, value.length);
  for (let k = 0; k < n; k++) padded[k] = value[k];
  gl.uniform4fv(current.lightBands, padded);
}
