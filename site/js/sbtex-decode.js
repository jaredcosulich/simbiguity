// sbtex-decode.js — Zero-dependency `.sbtex` v1 coarse-to-fine container
// header/mip parser, GPU compressed format selector (BC3 desktop, ETC2/ASTC
// mobile), and pure-JS BC3 (DXT5) fallback block decoder.

export const SBTEX_MAGIC = 0x58544253; // "SBTX" little-endian
export const SBTEX_VERSION = 1;
export const SBTEX_HEADER_BYTES = 32;
export const SBTEX_ENTRY_BYTES = 16;

export const FORMAT_TAGS = Object.freeze({
  1: "bc3",
  2: "etc2",
  3: "astc",
});

/**
 * Picks the optimal compressed container format for the active GPU executor.
 * Desktop GPUs prefer BC3 (DXT5); mobile GPUs (or contexts without BC3)
 * prefer ASTC 4×4 or ETC2 RGBA8; environments with no compressed texture
 * extension decode `.bc3.sbtex` to RGBA8 in pure JS.
 * @param {{ bc3?: boolean, etc2?: boolean, astc?: boolean }} supported
 * @param {{ isMobile?: boolean }} [options]
 * @returns {{ fileFormat: "bc3" | "etc2" | "astc", uploadMode: "compressed" | "decode-bc3", label: string }}
 */
export function pickTextureFormat(supported = {}, options = {}) {
  const isMobile = Boolean(
    options.isMobile ??
      (typeof globalThis.navigator?.userAgent === "string" &&
        /Android|iPhone|iPad|iPod|Mobile/i.test(globalThis.navigator.userAgent)),
  );
  if (isMobile) {
    if (supported.astc) return { fileFormat: "astc", uploadMode: "compressed", label: "ASTC 4x4" };
    if (supported.etc2) return { fileFormat: "etc2", uploadMode: "compressed", label: "ETC2" };
    if (supported.bc3) return { fileFormat: "bc3", uploadMode: "compressed", label: "BC3" };
  } else {
    if (supported.bc3) return { fileFormat: "bc3", uploadMode: "compressed", label: "BC3" };
    if (supported.etc2) return { fileFormat: "etc2", uploadMode: "compressed", label: "ETC2" };
    if (supported.astc) return { fileFormat: "astc", uploadMode: "compressed", label: "ASTC 4x4" };
  }
  return { fileFormat: "bc3", uploadMode: "decode-bc3", label: "RGBA8 (BC3 decoded)" };
}

/**
 * Parses the 32-byte header and mip entry table of a `.sbtex` v1 buffer.
 * Returns `null` if fewer bytes than the full header + entry table have arrived.
 * @param {Uint8Array} bytes
 */
export function parseSbtexHeader(bytes) {
  if (bytes.byteLength < SBTEX_HEADER_BYTES) return null;
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const magic = dv.getUint32(0, true);
  if (magic !== SBTEX_MAGIC) {
    throw new Error(`Invalid .sbtex magic 0x${magic.toString(16)}`);
  }
  const version = dv.getUint16(4, true);
  if (version !== SBTEX_VERSION) {
    throw new Error(`Unsupported .sbtex version ${version}`);
  }
  const formatCode = dv.getUint8(6);
  const formatTag = FORMAT_TAGS[formatCode];
  if (!formatTag) throw new Error(`Unknown .sbtex format code ${formatCode}`);
  const channelCount = dv.getUint8(7);
  const baseWidth = dv.getUint16(8, true);
  const baseHeight = dv.getUint16(10, true);
  const detailWidth = dv.getUint16(12, true);
  const detailHeight = dv.getUint16(14, true);
  const entryCount = dv.getUint16(16, true);
  const blockW = dv.getUint16(18, true);
  const blockH = dv.getUint16(20, true);
  const blockBytes = dv.getUint16(22, true);
  const coarseEndOffset = dv.getUint32(24, true);
  const flags = dv.getUint32(28, true);

  const tableEnd = SBTEX_HEADER_BYTES + entryCount * SBTEX_ENTRY_BYTES;
  if (bytes.byteLength < tableEnd) return null;

  const entries = [];
  let totalBytes = tableEnd;
  for (let i = 0; i < entryCount; i++) {
    const off = SBTEX_HEADER_BYTES + i * SBTEX_ENTRY_BYTES;
    const channel = dv.getUint8(off);
    const mipLevel = dv.getUint8(off + 1);
    const width = dv.getUint16(off + 2, true);
    const height = dv.getUint16(off + 4, true);
    const offset = dv.getUint32(off + 8, true);
    const size = dv.getUint32(off + 12, true);
    entries.push({ channel, mipLevel, width, height, offset, size });
    if (offset + size > totalBytes) totalBytes = offset + size;
  }

  return {
    version,
    formatCode,
    formatTag,
    channelCount,
    baseWidth,
    baseHeight,
    detailWidth,
    detailHeight,
    entryCount,
    blockW,
    blockH,
    blockBytes,
    coarseEndOffset,
    flags,
    albedoSrgb: (flags & 1) !== 0,
    packedSurface: (flags & 2) !== 0,
    entries,
    tableEnd,
    totalBytes,
  };
}

/**
 * Pure-JS BC3 (DXT5) block decoder to RGBA8 for GPU contexts without
 * `WEBGL_compressed_texture_s3tc` or `texture-compression-bc`.
 * @param {Uint8Array} data
 * @param {number} width
 * @param {number} height
 * @returns {Uint8Array}
 */
export function decodeBc3ToRgba(data, width, height) {
  const out = new Uint8Array(width * height * 4);
  const bw = Math.max(1, Math.ceil(width / 4));
  const bh = Math.max(1, Math.ceil(height / 4));
  const alphaPal = new Uint8Array(8);
  const rgbPal = new Uint8Array(12);

  let src = 0;
  for (let by = 0; by < bh; by++) {
    for (let bx = 0; bx < bw; bx++) {
      const a0 = data[src];
      const a1 = data[src + 1];
      alphaPal[0] = a0;
      alphaPal[1] = a1;
      if (a0 > a1) {
        for (let k = 1; k <= 6; k++) alphaPal[k + 1] = ((7 - k) * a0 + k * a1 + 3) / 7;
      } else {
        for (let k = 1; k <= 4; k++) alphaPal[k + 1] = ((5 - k) * a0 + k * a1 + 2) / 5;
        alphaPal[6] = 0;
        alphaPal[7] = 255;
      }
      // 48-bit little-endian alpha indices split into two 24-bit halves to stay exact in 32-bit int.
      const aLo = data[src + 2] | (data[src + 3] << 8) | (data[src + 4] << 16);
      const aHi = data[src + 5] | (data[src + 6] << 8) | (data[src + 7] << 16);

      const c0 = data[src + 8] | (data[src + 9] << 8);
      const c1 = data[src + 10] | (data[src + 11] << 8);
      const r0 = ((c0 >> 11) & 31) * 255 / 31;
      const g0 = ((c0 >> 5) & 63) * 255 / 63;
      const b0 = (c0 & 31) * 255 / 31;
      const r1 = ((c1 >> 11) & 31) * 255 / 31;
      const g1 = ((c1 >> 5) & 63) * 255 / 63;
      const b1 = (c1 & 31) * 255 / 31;
      rgbPal[0] = r0 + 0.5; rgbPal[1] = g0 + 0.5; rgbPal[2] = b0 + 0.5;
      rgbPal[3] = r1 + 0.5; rgbPal[4] = g1 + 0.5; rgbPal[5] = b1 + 0.5;
      if (c0 > c1) {
        rgbPal[6] = (2 * r0 + r1) / 3 + 0.5;
        rgbPal[7] = (2 * g0 + g1) / 3 + 0.5;
        rgbPal[8] = (2 * b0 + b1) / 3 + 0.5;
        rgbPal[9] = (r0 + 2 * r1) / 3 + 0.5;
        rgbPal[10] = (g0 + 2 * g1) / 3 + 0.5;
        rgbPal[11] = (b0 + 2 * b1) / 3 + 0.5;
      } else {
        rgbPal[6] = (r0 + r1) / 2 + 0.5;
        rgbPal[7] = (g0 + g1) / 2 + 0.5;
        rgbPal[8] = (b0 + b1) / 2 + 0.5;
        rgbPal[9] = 0; rgbPal[10] = 0; rgbPal[11] = 0;
      }
      const cBits =
        (data[src + 12] |
          (data[src + 13] << 8) |
          (data[src + 14] << 16) |
          (data[src + 15] << 24)) >>> 0;
      src += 16;

      for (let py = 0; py < 4; py++) {
        const y = by * 4 + py;
        if (y >= height) continue;
        for (let px = 0; px < 4; px++) {
          const x = bx * 4 + px;
          if (x >= width) continue;
          const p = py * 4 + px;
          const aIdx = p < 8 ? (aLo >>> (p * 3)) & 7 : (aHi >>> ((p - 8) * 3)) & 7;
          const cIdx = ((cBits >>> (p * 2)) & 3) * 3;
          const dst = (y * width + x) * 4;
          out[dst] = rgbPal[cIdx];
          out[dst + 1] = rgbPal[cIdx + 1];
          out[dst + 2] = rgbPal[cIdx + 2];
          out[dst + 3] = alphaPal[aIdx];
        }
      }
    }
  }
  return out;
}

/**
 * Extracts complete mip chains up to `tierDim` (finest at index 0, down to 4×4)
 * from the bytes received so far. Returns `null` if any required mip is incomplete.
 * @param {ReturnType<typeof parseSbtexHeader>} header
 * @param {Uint8Array} buf
 * @param {number} bytesLoaded
 * @param {number} tierDim
 */
export function extractTierMips(header, buf, bytesLoaded, tierDim) {
  const channels = [[], [], []];
  for (const e of header.entries) {
    if (e.channel > 2) continue;
    const dim = Math.max(e.width, e.height);
    if (dim > tierDim) continue;
    if (e.offset + e.size > bytesLoaded) return null;
    channels[e.channel].push({
      width: e.width,
      height: e.height,
      mipLevel: e.mipLevel,
      data: buf.subarray(e.offset, e.offset + e.size),
    });
  }
  const needDetail = header.channelCount >= 3;
  if (channels[0].length === 0 || channels[1].length === 0 || (needDetail && channels[2].length === 0)) {
    return null;
  }
  // Order each channel FINEST -> COARSEST (descending width) for GPU upload.
  for (const ch of channels) ch.sort((a, b) => b.width - a.width);
  return channels;
}
