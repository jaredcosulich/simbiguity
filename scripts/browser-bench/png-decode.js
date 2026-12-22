// Zero-dependency 8-bit non-interlaced PNG RGBA decoder (grayscale, RGB,
// gray+alpha, and RGBA) backed by Node's built-in `node:zlib` inflateSync.

import { inflateSync } from "node:zlib";

const PNG_SIGNATURE = Uint8Array.from([137, 80, 78, 71, 13, 10, 26, 10]);

function paethPredictor(a, b, c) {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  if (pb <= pc) return b;
  return c;
}

function parsePngChunks(buf) {
  if (buf.length < 33) {
    throw new Error("PNG buffer too short");
  }
  for (let i = 0; i < 8; i++) {
    if (buf[i] !== PNG_SIGNATURE[i]) {
      throw new Error("Invalid PNG signature");
    }
  }
  const view = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
  let width = 0;
  let height = 0;
  let bitDepth = 0;
  let colorType = 0;
  let interlace = 0;
  const idatChunks = [];
  let offset = 8;

  while (offset + 12 <= buf.length) {
    const length = view.getUint32(offset, false);
    const type = String.fromCharCode(
      buf[offset + 4],
      buf[offset + 5],
      buf[offset + 6],
      buf[offset + 7],
    );
    const dataStart = offset + 8;
    const dataEnd = dataStart + length;
    if (dataEnd + 4 > buf.length) {
      throw new Error(`Truncated PNG chunk ${type}`);
    }
    if (type === "IHDR") {
      width = view.getUint32(dataStart, false);
      height = view.getUint32(dataStart + 4, false);
      bitDepth = buf[dataStart + 8];
      colorType = buf[dataStart + 9];
      interlace = buf[dataStart + 12];
    } else if (type === "IDAT") {
      idatChunks.push(buf.subarray(dataStart, dataEnd));
    } else if (type === "IEND") {
      break;
    }
    offset = dataEnd + 4;
  }

  if (width <= 0 || height <= 0) {
    throw new Error("PNG missing valid IHDR dimensions");
  }
  if (bitDepth !== 8 || interlace !== 0) {
    throw new Error(`Unsupported PNG format (bitDepth=${bitDepth}, interlace=${interlace})`);
  }

  const channelMap = { 0: 1, 2: 3, 4: 2, 6: 4 };
  const channels = channelMap[colorType];
  if (!channels) {
    throw new Error(`Unsupported PNG colorType ${colorType}`);
  }
  return { width, height, channels, idatChunks };
}

function unfilterPngScanlines(raw, width, height, channels) {
  const stride = width * channels;
  const expectedLen = height * (stride + 1);
  if (raw.length < expectedLen) {
    throw new Error(`Decompressed PNG data too short (${raw.length} < ${expectedLen})`);
  }
  const recon = new Uint8Array(height * stride);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)];
    const srcOff = y * (stride + 1) + 1;
    const dstOff = y * stride;
    const prevOff = (y - 1) * stride;
    for (let i = 0; i < stride; i++) {
      const x = raw[srcOff + i];
      const a = i >= channels ? recon[dstOff + i - channels] : 0;
      const b = y > 0 ? recon[prevOff + i] : 0;
      const c = y > 0 && i >= channels ? recon[prevOff + i - channels] : 0;
      let val = x;
      if (filter === 1) val = (x + a) & 0xff;
      else if (filter === 2) val = (x + b) & 0xff;
      else if (filter === 3) val = (x + ((a + b) >> 1)) & 0xff;
      else if (filter === 4) val = (x + paethPredictor(a, b, c)) & 0xff;
      else if (filter !== 0) throw new Error(`Unsupported PNG scanline filter ${filter}`);
      recon[dstOff + i] = val;
    }
  }
  return recon;
}

function expandPngChannelsToRgba(recon, width, height, channels) {
  if (channels === 4) return recon;
  const rgba = new Uint8Array(width * height * 4);
  for (let i = 0, p = 0; i < width * height; i++, p += 4) {
    if (channels === 3) {
      const s = i * 3;
      rgba[p] = recon[s];
      rgba[p + 1] = recon[s + 1];
      rgba[p + 2] = recon[s + 2];
      rgba[p + 3] = 255;
    } else if (channels === 1) {
      const g = recon[i];
      rgba[p] = g;
      rgba[p + 1] = g;
      rgba[p + 2] = g;
      rgba[p + 3] = 255;
    } else {
      const s = i * 2;
      const g = recon[s];
      rgba[p] = g;
      rgba[p + 1] = g;
      rgba[p + 2] = g;
      rgba[p + 3] = recon[s + 1];
    }
  }
  return rgba;
}

/**
 * Decodes an 8-bit non-interlaced PNG buffer (grayscale, RGB, gray+alpha, or RGBA)
 * into `{ width, height, rgba: Uint8Array }`.
 */
export function decodePngRgba(input) {
  const buf = input instanceof Uint8Array ? input : new Uint8Array(input);
  const { width, height, channels, idatChunks } = parsePngChunks(buf);

  let totalIdat = 0;
  for (const chunk of idatChunks) totalIdat += chunk.length;
  const compressed = new Uint8Array(totalIdat);
  let pos = 0;
  for (const chunk of idatChunks) {
    compressed.set(chunk, pos);
    pos += chunk.length;
  }

  const raw = inflateSync(compressed);
  const recon = unfilterPngScanlines(raw, width, height, channels);
  return { width, height, rgba: expandPngChannelsToRgba(recon, width, height, channels) };
}
