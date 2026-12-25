// gl-streamed-texture.js — Allocate-once immutable WebGL2 mipmapped texture
// streaming (`texStorage2D` + `compressedTexSubImage2D` / `texSubImage2D`) and
// `WebGL2Executor` streamed texture slot lifecycle helpers.

import { probeGlCompressedFormats } from "./gl-ops.js";

const STREAMED_GL_META = new WeakMap();

function resolveGlStreamedFormat(gl, formatTag, srgb) {
  if (!formatTag || formatTag === "rgba8") {
    return { internalFormat: srgb ? gl.SRGB8_ALPHA8 : gl.RGBA8, compressed: false };
  }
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
  return { internalFormat, compressed: true };
}

/**
 * Allocates an immutable mipmapped 2D texture via `texStorage2D` for
 * allocate-once coarse-to-fine streaming (`bc3`, `etc2`, `astc`, or `rgba8`).
 * Clamps `TEXTURE_BASE_LEVEL` to the coarsest level until finer mips arrive.
 * @param {WebGL2RenderingContext} gl
 * @param {"bc3" | "etc2" | "astc" | "rgba8"} formatTag
 * @param {boolean} srgb
 * @param {number} topWidth
 * @param {number} levelCount
 * @returns {WebGLTexture}
 */
export function allocateStreamedCompressedTexture(gl, formatTag, srgb, topWidth, levelCount) {
  const { internalFormat, compressed } = resolveGlStreamedFormat(gl, formatTag, srgb);
  const levels = Math.max(1, levelCount | 0);
  const dim = Math.max(4, topWidth | 0);
  const tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.texStorage2D(gl.TEXTURE_2D, levels, internalFormat, dim, dim);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_BASE_LEVEL, levels - 1);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAX_LEVEL, levels - 1);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.REPEAT);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.REPEAT);
  const aniso = gl.getExtension("EXT_texture_filter_anisotropic");
  if (aniso) gl.texParameterf(gl.TEXTURE_2D, aniso.TEXTURE_MAX_ANISOTROPY_EXT, 8);
  gl.bindTexture(gl.TEXTURE_2D, null);
  STREAMED_GL_META.set(tex, {
    formatTag: formatTag || "rgba8",
    internalFormat,
    compressed,
    srgb: Boolean(srgb),
    topWidth: dim,
    levelCount: levels,
    baseLevel: levels,
  });
  return tex;
}

/**
 * Returns the allocation metadata recorded for a texture created by
 * `allocateStreamedCompressedTexture`, or `null` for non-streamed textures.
 */
export function getStreamedTextureMeta(tex) {
  return tex ? STREAMED_GL_META.get(tex) ?? null : null;
}

/**
 * Uploads one mip level into a texture allocated by
 * `allocateStreamedCompressedTexture` using `compressedTexSubImage2D` (or
 * `texSubImage2D` for `rgba8`) and lowers `TEXTURE_BASE_LEVEL` whenever a
 * finer level lands.
 * @param {WebGL2RenderingContext} gl
 * @param {WebGLTexture} tex
 * @param {number} level
 * @param {{ width: number, height: number, data: Uint8Array }} mip
 */
export function writeStreamedLevel(gl, tex, level, mip) {
  const meta = STREAMED_GL_META.get(tex);
  if (!meta) {
    throw new Error("writeStreamedLevel called on non-streamed WebGL texture");
  }
  const lvl = Math.max(0, Math.min(meta.levelCount - 1, level | 0));
  gl.bindTexture(gl.TEXTURE_2D, tex);
  if (meta.compressed) {
    gl.compressedTexSubImage2D(
      gl.TEXTURE_2D,
      lvl,
      0,
      0,
      mip.width,
      mip.height,
      meta.internalFormat,
      mip.data,
    );
  } else {
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texSubImage2D(
      gl.TEXTURE_2D,
      lvl,
      0,
      0,
      mip.width,
      mip.height,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      mip.data,
    );
  }
  if (lvl < meta.baseLevel) {
    meta.baseLevel = lvl;
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_BASE_LEVEL, lvl);
  }
  gl.bindTexture(gl.TEXTURE_2D, null);
}

/** Allocates immutable streamed storage on `exec.textures[id]` unless already matching. */
export function allocateGlStreamedSlot(exec, id, formatTag, srgb, topDim, levels, replaceTex) {
  const existing = exec.textures.get(id);
  const meta = getStreamedTextureMeta(existing);
  const normFmt = formatTag || "rgba8";
  const normLevels = Math.max(1, levels | 0);
  const normDim = Math.max(4, topDim | 0);
  if (
    meta &&
    meta.formatTag === normFmt &&
    meta.srgb === Boolean(srgb) &&
    meta.topWidth === normDim &&
    meta.levelCount === normLevels
  ) {
    return;
  }
  const tex = allocateStreamedCompressedTexture(exec.gl, normFmt, srgb, normDim, normLevels);
  replaceTex(exec, id, tex);
}

/** Uploads one mip level into a previously allocated streamed WebGL2 texture slot `id`. */
export function writeGlStreamedSlot(exec, id, level, mip) {
  const tex = exec.textures.get(id);
  if (!tex) throw new Error(`streamed texture ${id} is not allocated`);
  writeStreamedLevel(exec.gl, tex, level, mip);
}

/** Releases or shrinks streamed WebGL2 texture slot `id` (`keepTopDim > 0` reallocates smaller). */
export function releaseGlStreamedSlot(exec, id, keepTopDim, replaceTex) {
  const existing = exec.textures.get(id);
  if (!existing) return;
  const meta = getStreamedTextureMeta(existing);
  const keep = Math.max(0, keepTopDim | 0);
  if (keep > 0 && meta) {
    if (meta.topWidth === keep) return;
    const levels = Math.max(1, Math.round(Math.log2(Math.max(4, keep) / 4)) + 1);
    const tex = allocateStreamedCompressedTexture(exec.gl, meta.formatTag, meta.srgb, keep, levels);
    replaceTex(exec, id, tex);
    return;
  }
  exec.gl.deleteTexture(existing);
  exec.textures.delete(id);
  exec._boundTex0 = null;
  exec._boundTex1 = null;
  exec._boundTex2 = null;
}
