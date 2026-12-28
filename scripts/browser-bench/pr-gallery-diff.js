// Pure RGBA pixel-diff calculation and diff thumbnail synthesis for PR real-GPU galleries.

/** Default Rec.709 luminance difference threshold for pixel diffs (`8 / 255`). */
export const DEFAULT_PIXEL_LUMINANCE_DELTA = 8 / 255;

/**
 * Returns the fraction of pixels whose Rec.709 luminance differs by strictly
 * more than `threshold` (default `8 / 255`) between two equal-sized RGBA buffers.
 */
export function pixelDiffFraction(
  rgbaA,
  rgbaB,
  threshold = DEFAULT_PIXEL_LUMINANCE_DELTA,
) {
  if (!rgbaA || !rgbaB) return 1;
  if (rgbaA.length !== rgbaB.length) return 1;
  const pixelCount = Math.floor(rgbaA.length / 4);
  if (pixelCount === 0) return 0;

  const inv255 = 1 / 255;
  let changed = 0;
  for (let p = 0; p < pixelCount * 4; p += 4) {
    const lumA = (0.2126 * rgbaA[p] + 0.7152 * rgbaA[p + 1] + 0.0722 * rgbaA[p + 2]) * inv255;
    const lumB = (0.2126 * rgbaB[p] + 0.7152 * rgbaB[p + 1] + 0.0722 * rgbaB[p + 2]) * inv255;
    if (Math.abs(lumA - lumB) > threshold) {
      changed += 1;
    }
  }
  return changed / pixelCount;
}

/**
 * Builds an RGBA diff visualization thumbnail from two equal-sized RGBA frames:
 * unchanged pixels render as dimmed grayscale while changed pixels glow red/magenta.
 */
export function buildDiffThumbnailRgba(
  rgbaA,
  rgbaB,
  width,
  height,
  threshold = DEFAULT_PIXEL_LUMINANCE_DELTA,
) {
  const pixelCount = Math.max(0, Math.floor(width) * Math.floor(height));
  const out = new Uint8Array(pixelCount * 4);
  const inv255 = 1 / 255;
  for (let i = 0, p = 0; i < pixelCount; i++, p += 4) {
    const lumA = (0.2126 * rgbaA[p] + 0.7152 * rgbaA[p + 1] + 0.0722 * rgbaA[p + 2]) * inv255;
    const lumB = (0.2126 * rgbaB[p] + 0.7152 * rgbaB[p + 1] + 0.0722 * rgbaB[p + 2]) * inv255;
    const diff = Math.abs(lumA - lumB);
    if (diff > threshold) {
      const amp = Math.min(1, 0.35 + diff * 3.0);
      out[p] = Math.round(235 * amp + 20);
      out[p + 1] = Math.round(35 * (1 - amp * 0.6));
      out[p + 2] = Math.round(90 * amp + 25);
      out[p + 3] = 255;
    } else {
      const gray = Math.round(lumB * 92 + 18);
      out[p] = gray;
      out[p + 1] = gray;
      out[p + 2] = gray;
      out[p + 3] = 255;
    }
  }
  return out;
}
