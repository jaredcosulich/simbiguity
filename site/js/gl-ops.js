// gl-ops.js — the WebGL2 calls behind single draw commands that take more
// than one GL call: uploading a mesh, an instanced draw, blend and depth
// state. Each mirrors one opcode in crates/simbiguity-render/src/commands.rs.

/**
 * Uploads a mesh into a new vertex array: interleaved position + normal
 * floats (24-byte stride, attributes 0 and 1) and u32 triangle indices.
 * @returns {WebGLVertexArrayObject}
 */
export function createMeshVao(gl, vertices, indices) {
  const vao = gl.createVertexArray();
  gl.bindVertexArray(vao);
  const vbo = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
  gl.bufferData(gl.ARRAY_BUFFER, vertices, gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 24, 0);
  gl.enableVertexAttribArray(1);
  gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 24, 12);
  const ibo = gl.createBuffer();
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ibo);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, indices, gl.STATIC_DRAW);
  gl.bindVertexArray(null);
  return vao;
}

/**
 * Draws the bound mesh once per xyz offset in `c.offsets` (attribute 2,
 * advanced once per instance).
 */
export function drawInstanced(gl, buffer, c) {
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(gl.ARRAY_BUFFER, c.offsets, gl.DYNAMIC_DRAW);
  gl.enableVertexAttribArray(2);
  gl.vertexAttribPointer(2, 3, gl.FLOAT, false, 12, 0);
  gl.vertexAttribDivisor(2, 1);
  gl.drawElementsInstanced(gl.TRIANGLES, c.count, gl.UNSIGNED_INT, 0, c.offsets.length / 3);
  gl.disableVertexAttribArray(2);
}

/** Blend mode 0 = off, 1 = alpha ("over"), 2 = additive (light adds up). */
export function setBlend(gl, mode) {
  if (mode === 0) {
    gl.disable(gl.BLEND);
    return;
  }
  gl.enable(gl.BLEND);
  if (mode === 1) gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
  else gl.blendFunc(gl.ONE, gl.ONE);
}

/** Turns the depth test and depth writes on or off independently. */
export function setDepth(gl, test, write) {
  if (test) gl.enable(gl.DEPTH_TEST); else gl.disable(gl.DEPTH_TEST);
  gl.depthMask(write);
}
