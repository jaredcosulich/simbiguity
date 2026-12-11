// Prototype f64 CPU reference for the 12-tap bilinear-weighted PCF shadow
// filter in `crates/simbiguity-render/src/shadow_filter.rs`.
//
// Marked as a prototype from the `investigate-checking-the-glsl-shadow-filter-
// against-its-rust-mirror` investigation: the follow-up plan replaces this JS
// copy with direct reference values emitted by Rust (`xtask`).

export const MIN_FILTER_TEXELS = 1.5;
export const MAX_FILTER_TEXELS = 24.0;
export const PCF_TAPS = 12;
export const FAR = 1.0e30;
export const JITTER_PERIOD = 16;

export const POISSON_DISK_12 = Object.freeze([
  [0.204124, 0.0],
  [-0.260699, 0.238822],
  [0.039904, -0.454688],
  [0.328595, 0.428593],
  [-0.603011, -0.106664],
  [0.571225, -0.363367],
  [-0.191064, 0.710747],
  [-0.364379, -0.70159],
  [0.790557, 0.28871],
  [-0.822442, 0.339492],
  [0.396472, -0.847237],
  [0.292982, 0.934074],
]);

/** Clamps a penumbra radius in texels to `[MIN_FILTER_TEXELS, MAX_FILTER_TEXELS]` (or `[1.0, MAX_FILTER_TEXELS]` for nearest). */
export function filterRadiusTexels(penumbraTexels, bilinear = true) {
  const minR = bilinear ? MIN_FILTER_TEXELS : 1.0;
  return Math.max(minR, Math.min(MAX_FILTER_TEXELS, penumbraTexels));
}

/** Prototype f64 mirror of `shadow_filter::shadow_rotation_angle`. */
export function shadowRotationAngle(fragX, fragY, frame) {
  const step = ((frame % JITTER_PERIOD) + JITTER_PERIOD) % JITTER_PERIOD;
  const fx = fragX + 5.588238 * step;
  const fy = fragY + 5.588238 * step;
  const dot = fx * 0.06711056 + fy * 0.00583715;
  const frac = dot - Math.floor(dot);
  const v = 52.9829189 * frac;
  return 2 * Math.PI * (v - Math.floor(v));
}

/** Single clamped texel comparison (`1.0` lit, `0.0` shadowed). */
export function compareTexel(map, size, ix, iy, receiverDistance) {
  const x = Math.max(0, Math.min(size - 1, ix));
  const y = Math.max(0, Math.min(size - 1, iy));
  return map[y * size + x] < receiverDistance ? 0.0 : 1.0;
}

/** Prototype f64 mirror of `shadow_filter::compare_bilinear`. */
export function compareBilinear(map, size, uv, receiverDistance) {
  if (size <= 0 || map.length < size * size) return 1.0;
  if (uv[0] < 0 || uv[0] > 1 || uv[1] < 0 || uv[1] > 1) return 1.0;
  const px = uv[0] * size - 0.5;
  const py = uv[1] * size - 0.5;
  const ix = Math.floor(px);
  const iy = Math.floor(py);
  const fx = px - ix;
  const fy = py - iy;
  const c00 = compareTexel(map, size, ix, iy, receiverDistance);
  const c10 = compareTexel(map, size, ix + 1, iy, receiverDistance);
  const c01 = compareTexel(map, size, ix, iy + 1, receiverDistance);
  const c11 = compareTexel(map, size, ix + 1, iy + 1, receiverDistance);
  const top = c00 + (c10 - c00) * fx;
  const bot = c01 + (c11 - c01) * fx;
  return top + (bot - top) * fy;
}

/** Prototype f64 mirror of `shadow_filter::filter_lit_fraction`. */
export function filterLitFraction(
  map,
  size,
  uv,
  radiusTexels,
  angle,
  receiverDistance,
  bilinear = true,
) {
  if (size <= 0 || map.length < size * size) return 1.0;
  const radius = filterRadiusTexels(radiusTexels, bilinear);
  const sa = Math.sin(angle);
  const ca = Math.cos(angle);
  const invSize = 1.0 / size;
  let lit = 0.0;
  for (const [ox, oy] of POISSON_DISK_12) {
    const rx = ox * ca - oy * sa;
    const ry = ox * sa + oy * ca;
    const tu = uv[0] + rx * radius * invSize;
    const tv = uv[1] + ry * radius * invSize;
    if (tu < 0 || tu > 1 || tv < 0 || tv > 1) {
      lit += 1.0;
    } else if (bilinear) {
      lit += compareBilinear(map, size, [tu, tv], receiverDistance);
    } else {
      lit += compareTexel(map, size, Math.floor(tu * size), Math.floor(tv * size), receiverDistance);
    }
  }
  return lit / PCF_TAPS;
}

/** Builds the synthetic tilted-edge shadow map matching `shadow_filter.rs::tests::tilted_edge_map`. */
export function tiltedEdgeMap(size, angleRad) {
  if (size <= 0) return new Float32Array(0);
  const dx = Math.cos(angleRad);
  const dy = Math.sin(angleRad);
  const half = size * 0.5;
  const map = new Float32Array(size * size);
  for (let i = 0; i < size * size; i++) {
    const x = (i % size) + 0.5 - half;
    const y = Math.floor(i / size) + 0.5 - half;
    map[i] = x * dy - y * dx > 0.0 ? 1.0 : FAR;
  }
  return map;
}

/**
 * Compares GPU-readback shadow visibility against `filterLitFraction` on the
 * interior `[margin, size - margin)^2` to avoid the 1-tap border clamp step.
 */
export function measureInteriorParity(
  gpuPixels,
  unshadowedPixels,
  { map, size, radiusTexels, frame, receiverDistance = 2.0, margin = 8, skipGpuOne = false },
) {
  if (size <= 0 || margin * 2 >= size) {
    return { maxErr: 0.0, meanErr: 0.0, count: 0 };
  }
  let maxErr = 0.0;
  let sumErr = 0.0;
  let count = 0;
  for (let py = margin; py < size - margin; py++) {
    for (let px = margin; px < size - margin; px++) {
      const idx = py * size + px;
      const denom = unshadowedPixels[idx];
      if (!Number.isFinite(denom) || denom === 0) {
        throw new RangeError(`Non-zero finite unshadowed pixel required at index ${idx}`);
      }
      const visGpu = gpuPixels[idx] / denom;
      if (skipGpuOne && visGpu >= 0.9999) continue;
      const uv = [(px + 0.5) / size, (py + 0.5) / size];
      const angle = shadowRotationAngle(px + 0.5, py + 0.5, frame);
      const visCpu = filterLitFraction(map, size, uv, radiusTexels, angle, receiverDistance, true);
      const err = Math.abs(visGpu - visCpu);
      if (err > maxErr) maxErr = err;
      sumErr += err;
      count++;
    }
  }
  return { maxErr, meanErr: count > 0 ? sumErr / count : 0.0, count };
}
