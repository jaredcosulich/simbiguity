// gl-ops.js — the WebGL2 calls behind single draw commands that take more
// than one GL call: uploading a mesh, an instanced draw, blend and depth
// state. Each mirrors one opcode in crates/simbiguity-render/src/commands.rs.

/**
 * Uploads a mesh into a new vertex array: interleaved position + normal
 * floats (24-byte stride, attributes 0 and 1) and u32 triangle indices.
 * `surface`, when given, is the mesh's UV + tangent floats (24-byte
 * stride: attribute 3 = uv, attribute 4 = tangent with its sign in w).
 * Without it attributes 3 and 4 stay disabled and read the constant
 * defaults `setSurfaceDefaults` sets.
 * @returns {WebGLVertexArrayObject}
 */
export function createMeshVao(gl, vertices, indices, surface = null, lightmapUvs = null, skin = null, wear = null) {
  return createMesh(gl, vertices, indices, surface, lightmapUvs, skin, wear).vao;
}

/**
 * Like `createMeshVao`, but also hands back the vertex buffer and its
 * length in floats, so `updateMeshVertices` can rewrite a deforming mesh
 * in place, plus the optional per-vertex wear buffer for `updateMeshWear`.
 * @returns {{vao: WebGLVertexArrayObject, vbo: WebGLBuffer, wearbo: WebGLBuffer | null, floats: number, wearBytes: number}}
 */
export function createMesh(gl, vertices, indices, surface = null, lightmapUvs = null, skin = null, wear = null) {
  const vao = gl.createVertexArray();
  gl.bindVertexArray(vao);
  const vbo = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
  gl.bufferData(gl.ARRAY_BUFFER, vertices, gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 24, 0);
  gl.enableVertexAttribArray(1);
  gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 24, 12);
  if (surface && surface.length > 0) {
    const sbo = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, sbo);
    gl.bufferData(gl.ARRAY_BUFFER, surface, gl.STATIC_DRAW);
    gl.enableVertexAttribArray(3);
    gl.vertexAttribPointer(3, 2, gl.FLOAT, false, 24, 0);
    gl.enableVertexAttribArray(4);
    gl.vertexAttribPointer(4, 4, gl.FLOAT, false, 24, 8);
  }
  if (lightmapUvs && lightmapUvs.length > 0) {
    const lmbo = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, lmbo);
    gl.bufferData(gl.ARRAY_BUFFER, lightmapUvs, gl.STATIC_DRAW);
    gl.enableVertexAttribArray(8);
    gl.vertexAttribPointer(8, 2, gl.FLOAT, false, 8, 0);
  }
  let wearbo = null;
  let wearBytes = 0;
  if (skin && skin.length > 0) {
    const skbo = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, skbo);
    gl.bufferData(gl.ARRAY_BUFFER, skin, gl.STATIC_DRAW);
    gl.enableVertexAttribArray(9);
    gl.vertexAttribPointer(9, 4, gl.FLOAT, false, 32, 0);
    gl.enableVertexAttribArray(10);
    gl.vertexAttribPointer(10, 4, gl.FLOAT, false, 32, 16);
  } else if (wear && wear.length > 0) {
    wearbo = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, wearbo);
    gl.bufferData(gl.ARRAY_BUFFER, wear, gl.DYNAMIC_DRAW);
    gl.enableVertexAttribArray(9);
    gl.vertexAttribPointer(9, 4, gl.UNSIGNED_BYTE, true, 4, 0);
    wearBytes = wear.length;
  }
  const ibo = gl.createBuffer();
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ibo);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, indices, gl.STATIC_DRAW);
  gl.bindVertexArray(null);
  return { vao, vbo, ibo, wearbo, floats: vertices.length, indexCount: indices.length, wearBytes };
}

/**
 * Overwrites a mesh's normalized RGBA8 wear attribute buffer in place when
 * `wear` matches the allocated byte length; returns `false` if reallocation
 * via `createMesh` is needed.
 */
export function updateMeshWear(gl, mesh, wear) {
  if (!mesh || !wear || wear.length <= 0) return false;
  if (!mesh.wearbo) {
    const wearbo = gl.createBuffer();
    gl.bindVertexArray(mesh.vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, wearbo);
    gl.bufferData(gl.ARRAY_BUFFER, wear, gl.DYNAMIC_DRAW);
    gl.enableVertexAttribArray(9);
    gl.vertexAttribPointer(9, 4, gl.UNSIGNED_BYTE, true, 4, 0);
    gl.bindVertexArray(null);
    mesh.wearbo = wearbo;
    mesh.wearBytes = wear.length;
    return true;
  }
  if (wear.length !== mesh.wearBytes) return false;
  gl.bindBuffer(gl.ARRAY_BUFFER, mesh.wearbo);
  gl.bufferSubData(gl.ARRAY_BUFFER, 0, wear);
  return true;
}

/**
 * The UpdateMesh opcode: overwrites a mesh's vertex buffer with new
 * position + normal floats. The triangles are untouched, so the count must
 * match what was uploaded; a mismatch is a bug upstream and is refused.
 * @returns {boolean} whether the update was applied.
 */
export function updateMeshVertices(gl, mesh, vertices) {
  if (vertices.length !== mesh.floats) return false;
  gl.bindBuffer(gl.ARRAY_BUFFER, mesh.vbo);
  gl.bufferSubData(gl.ARRAY_BUFFER, 0, vertices);
  return true;
}

/**
 * The ReplaceMesh opcode: replaces both the vertex buffer and the triangle
 * index buffer of an uploaded mesh so variable-topology surfaces (such as
 * marching-tetrahedra liquid water) can change vertex and triangle counts
 * every frame.
 * @returns {boolean} whether the replacement was applied.
 */
export function replaceMeshGeometry(gl, mesh, vertices, indices) {
  if (!mesh || vertices.length % 6 !== 0 || indices.length % 3 !== 0) return false;
  gl.bindVertexArray(mesh.vao);
  gl.bindBuffer(gl.ARRAY_BUFFER, mesh.vbo);
  gl.bufferData(gl.ARRAY_BUFFER, vertices, gl.DYNAMIC_DRAW);
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, mesh.ibo);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, indices, gl.DYNAMIC_DRAW);
  gl.bindVertexArray(null);
  mesh.floats = vertices.length;
  mesh.indexCount = indices.length;
  return true;
}

/**
 * The values a mesh without UVs and tangents reads: uv (0, 0) and a
 * tangent along +x. Constant attribute values are context state, so this
 * runs once.
 */
export function setSurfaceDefaults(gl) {
  gl.vertexAttrib2f(3, 0, 0);
  gl.vertexAttrib4f(4, 1, 0, 0, 1);
  gl.vertexAttrib2f(8, -1, -1);
  gl.vertexAttrib4f(9, 0, 0, 0, 0);
  gl.vertexAttrib4f(10, 1, 0, 0, 0);
}

/**
 * Uploads an RGBA8 texture and builds its mipmaps on the GPU. `srgb`
 * textures (colour) are stored as SRGB8_ALPHA8 so sampling returns linear
 * light; data textures (normals, roughness) as plain RGBA8. Rows run from
 * v = 0, the way Rust wrote them, so no flip. Repeats in both directions.
 * @returns {WebGLTexture}
 */
export function createTexture(gl, width, height, pixels, srgb) {
  const tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  gl.texImage2D(gl.TEXTURE_2D, 0, srgb ? gl.SRGB8_ALPHA8 : gl.RGBA8, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
  gl.generateMipmap(gl.TEXTURE_2D);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.REPEAT);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.REPEAT);
  const aniso = gl.getExtension("EXT_texture_filter_anisotropic");
  if (aniso) gl.texParameterf(gl.TEXTURE_2D, aniso.TEXTURE_MAX_ANISOTROPY_EXT, 8);
  gl.bindTexture(gl.TEXTURE_2D, null);
  return tex;
}

/**
 * Uploads or updates a 2D half-float (`RGBA16F`) texture from packed IEEE-754
 * binary16 `Uint16Array` words (`width × height × 4`). Uses `texSubImage2D` in
 * place when `sameSize` is true so dynamic per-frame ocean cascades incur zero
 * texture reallocation.
 * @returns {WebGLTexture}
 */
export function uploadHalfFloatTexture(gl, width, height, halfPixels, tex = null, sameSize = false) {
  const t = tex ?? gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, t);
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  if (sameSize) {
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, width, height, gl.RGBA, gl.HALF_FLOAT, halfPixels);
  } else {
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, width, height, 0, gl.RGBA, gl.HALF_FLOAT, halfPixels);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  }
  gl.bindTexture(gl.TEXTURE_2D, null);
  return t;
}

/**
 * Uploads an explicit pre-built uncompressed RGBA8 mip chain (finest at index 0)
 * without re-running `generateMipmap` on the GPU.
 * @param {WebGL2RenderingContext} gl
 * @param {Array<{ width: number, height: number, data: Uint8Array }>} mips
 * @param {boolean} srgb
 * @returns {WebGLTexture}
 */
export function createMipChainTexture(gl, mips, srgb) {
  const tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  const internalFormat = srgb ? gl.SRGB8_ALPHA8 : gl.RGBA8;
  for (let level = 0; level < mips.length; level++) {
    const m = mips[level];
    gl.texImage2D(gl.TEXTURE_2D, level, internalFormat, m.width, m.height, 0, gl.RGBA, gl.UNSIGNED_BYTE, m.data);
  }
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_BASE_LEVEL, 0);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAX_LEVEL, mips.length - 1);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.REPEAT);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.REPEAT);
  const aniso = gl.getExtension("EXT_texture_filter_anisotropic");
  if (aniso) gl.texParameterf(gl.TEXTURE_2D, aniso.TEXTURE_MAX_ANISOTROPY_EXT, 8);
  gl.bindTexture(gl.TEXTURE_2D, null);
  return tex;
}

/**
 * Probes WebGL2 GPU compressed texture support (BC3 desktop, ETC2/ASTC mobile).
 * @param {WebGL2RenderingContext} gl
 */
export function probeGlCompressedFormats(gl) {
  const s3tc = gl.getExtension("WEBGL_compressed_texture_s3tc");
  const s3tcSrgb = gl.getExtension("WEBGL_compressed_texture_s3tc_srgb");
  const etc = gl.getExtension("WEBGL_compressed_texture_etc");
  const astc = gl.getExtension("WEBGL_compressed_texture_astc");
  return {
    bc3: Boolean(s3tc && s3tcSrgb),
    etc2: Boolean(etc),
    astc: Boolean(astc),
    exts: { s3tc, s3tcSrgb, etc, astc },
  };
}

/**
 * Uploads a pre-compressed GPU mip chain (`bc3`, `etc2`, or `astc`) directly
 * via `compressedTexImage2D`, setting `TEXTURE_MAX_LEVEL` so mip chains ending
 * at 4×4 are texture-complete on every WebGL2 implementation.
 * @param {WebGL2RenderingContext} gl
 * @param {Array<{ width: number, height: number, data: Uint8Array }>} mips
 * @param {"bc3" | "etc2" | "astc"} formatTag
 * @param {boolean} srgb
 * @returns {WebGLTexture}
 */
export function createCompressedTexture(gl, mips, formatTag, srgb) {
  const { exts } = probeGlCompressedFormats(gl);
  let internalFormat = 0;
  if (formatTag === "bc3") {
    internalFormat = srgb
      ? exts.s3tcSrgb?.COMPRESSED_SRGB_ALPHA_S3TC_DXT5_EXT
      : exts.s3tc?.COMPRESSED_RGBA_S3TC_DXT5_EXT;
  } else if (formatTag === "etc2") {
    internalFormat = srgb
      ? exts.etc?.COMPRESSED_SRGB8_ALPHA8_ETC2_EAC
      : exts.etc?.COMPRESSED_RGBA8_ETC2_EAC;
  } else if (formatTag === "astc") {
    internalFormat = srgb
      ? exts.astc?.COMPRESSED_SRGB8_ALPHA8_ASTC_4x4_KHR
      : exts.astc?.COMPRESSED_RGBA_ASTC_4x4_KHR;
  }
  if (!internalFormat) {
    throw new Error(`WebGL2 compressed texture format ${formatTag} (srgb=${srgb}) is unsupported`);
  }
  const tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, tex);
  for (let level = 0; level < mips.length; level++) {
    const m = mips[level];
    gl.compressedTexImage2D(gl.TEXTURE_2D, level, internalFormat, m.width, m.height, 0, m.data);
  }
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_BASE_LEVEL, 0);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAX_LEVEL, mips.length - 1);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.REPEAT);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.REPEAT);
  const aniso = gl.getExtension("EXT_texture_filter_anisotropic");
  if (aniso) gl.texParameterf(gl.TEXTURE_2D, aniso.TEXTURE_MAX_ANISOTROPY_EXT, 8);
  gl.bindTexture(gl.TEXTURE_2D, null);
  return tex;
}

export {
  allocateStreamedCompressedTexture,
  getStreamedTextureMeta,
  writeStreamedLevel,
} from "./gl-streamed-texture.js";

/**
 * Uploads a single-channel 3D texture (a density grid) as R8: `data` holds
 * `width × height × depth` bytes, x fastest, then y, then z. Sampling is
 * trilinear (LINEAR, no mipmaps) and clamps at the edges on all three axes,
 * so a ray marcher reads a smooth field and never wraps round to the far
 * side. Pass `tex` (made by an earlier call at the same size) to overwrite
 * its texels in place with texSubImage3D instead of allocating new storage:
 * a simulation refreshes its volume every frame.
 * @returns {WebGLTexture}
 */
export function uploadVolumeTexture(gl, width, height, depth, data, tex = null, repeat = false) {
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  if (tex) {
    gl.bindTexture(gl.TEXTURE_3D, tex);
    gl.texSubImage3D(gl.TEXTURE_3D, 0, 0, 0, 0, width, height, depth, gl.RED, gl.UNSIGNED_BYTE, data);
    gl.bindTexture(gl.TEXTURE_3D, null);
    return tex;
  }
  const t = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_3D, t);
  gl.texImage3D(gl.TEXTURE_3D, 0, gl.R8, width, height, depth, 0, gl.RED, gl.UNSIGNED_BYTE, data);
  gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  const wrap = repeat ? gl.REPEAT : gl.CLAMP_TO_EDGE;
  gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_S, wrap);
  gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_T, wrap);
  gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_R, wrap);
  gl.bindTexture(gl.TEXTURE_3D, null);
  return t;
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

/**
 * Draws the bound mesh once per full per-instance transform in `c.transforms`
 * (12 floats / 48 bytes per instance: attributes 5 = pos+scale, 6 = quat,
 * 7 = tint, advanced once per instance).
 */
export function drawInstancedTransforms(gl, buffer, c) {
  const count = c.transforms.length / 12;
  if (count <= 0) return;
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(gl.ARRAY_BUFFER, c.transforms, gl.DYNAMIC_DRAW);
  for (let k = 0; k < 3; k++) {
    const loc = 5 + k;
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, 4, gl.FLOAT, false, 48, k * 16);
    gl.vertexAttribDivisor(loc, 1);
  }
  gl.drawElementsInstanced(gl.TRIANGLES, c.count, gl.UNSIGNED_INT, 0, count);
  for (let k = 0; k < 3; k++) {
    gl.vertexAttribDivisor(5 + k, 0);
    gl.disableVertexAttribArray(5 + k);
  }
}

/**
 * Uploads or updates the clipmap terrain's packed RGBA8 height atlas
 * (`words` is `Uint32Array` of `width × height` packed RGBA8 texels).
 * Sampled via `texelFetch` in `terrain.vert`, so NEAREST + CLAMP_TO_EDGE.
 * @returns {WebGLTexture}
 */
export function uploadTerrainTexture(gl, width, height, words, tex = null, sameSize = false) {
  const bytes = new Uint8Array(words.buffer, words.byteOffset, words.byteLength);
  const t = tex ?? gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, t);
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  if (sameSize) {
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, width, height, gl.RGBA, gl.UNSIGNED_BYTE, bytes);
  } else {
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, bytes);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  }
  return t;
}

/**
 * Uploads or updates the grass field's packed RGBA8 per-tile wind bend texture
 * (`words` is `Uint32Array` of `width × height` packed RGBA8 texels).
 * Sampled bilinearly in `grass.vert`, so LINEAR + CLAMP_TO_EDGE.
 * @returns {WebGLTexture}
 */
export function uploadGrassTexture(gl, width, height, words, tex = null, sameSize = false) {
  const bytes = new Uint8Array(words.buffer, words.byteOffset, words.byteLength);
  const t = tex ?? gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, t);
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  if (sameSize) {
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, width, height, gl.RGBA, gl.UNSIGNED_BYTE, bytes);
  } else {
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, bytes);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  }
  return t;
}

/**
 * Uploads or updates a `size × size × size` 3D RGBA8 colour-grading LUT
 * (`words` is `Uint32Array` of `size³` packed RGBA8 texels, R fastest then G
 * then B). Trilinearly filtered and clamped at the cube faces.
 * @returns {WebGLTexture}
 */
export function uploadGradingLutTexture(gl, size, words, tex = null, sameSize = false) {
  const bytes = new Uint8Array(words.buffer, words.byteOffset, words.byteLength);
  const t = tex ?? gl.createTexture();
  gl.bindTexture(gl.TEXTURE_3D, t);
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  if (sameSize) {
    gl.texSubImage3D(gl.TEXTURE_3D, 0, 0, 0, 0, size, size, size, gl.RGBA, gl.UNSIGNED_BYTE, bytes);
  } else {
    gl.texImage3D(gl.TEXTURE_3D, 0, gl.RGBA8, size, size, size, 0, gl.RGBA, gl.UNSIGNED_BYTE, bytes);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_R, gl.CLAMP_TO_EDGE);
  }
  return t;
}

/**
 * Uploads or updates a tileable `size × size × size` 3D RGBA8 cloud detail &
 * curl-distortion volume (`words` is `Uint32Array` of `size³` packed RGBA8
 * texels). Trilinearly filtered and wrapped (`REPEAT`) on all three axes.
 * @returns {WebGLTexture}
 */
export function uploadCloudDetailTexture(gl, size, words, tex = null, sameSize = false) {
  const bytes = new Uint8Array(words.buffer, words.byteOffset, words.byteLength);
  const t = tex ?? gl.createTexture();
  gl.bindTexture(gl.TEXTURE_3D, t);
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  if (sameSize) {
    gl.texSubImage3D(gl.TEXTURE_3D, 0, 0, 0, 0, size, size, size, gl.RGBA, gl.UNSIGNED_BYTE, bytes);
  } else {
    gl.texImage3D(gl.TEXTURE_3D, 0, gl.RGBA8, size, size, size, 0, gl.RGBA, gl.UNSIGNED_BYTE, bytes);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_S, gl.REPEAT);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_T, gl.REPEAT);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_R, gl.REPEAT);
  }
  return t;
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

/** Sets face culling: 0 = back (default), 1 = front, 2 = off (two-sided). */
export function setCull(gl, mode) {
  if (mode === 2) {
    gl.disable(gl.CULL_FACE);
    return;
  }
  gl.enable(gl.CULL_FACE);
  gl.cullFace(mode === 1 ? gl.FRONT : gl.BACK);
}
