// flip-metric.js — exact JavaScript port of crates/simbiguity-reference/src/flip.rs
// (Andersson et al. 2020 FLIP perceptual image-difference metric, default 67 ppd).
// Zero external dependencies; used to score WebGPU vs WebGL2 RGBA8 frames directly.

export const DEFAULT_PPD = 67.0;

const D65_X = 0.95047;
const D65_Y = 1.0;
const D65_Z = 1.08883;
const INV_SQRT2 = Math.SQRT1_2;

/** Converts an sRGB channel in [0, 1] to linear light (IEC 61966-2-1). */
export function srgbToLinear(c) {
  const x = c <= 0 ? 0 : c >= 1 ? 1 : c;
  return x <= 0.04045 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4);
}

function linearRgbToXyz(r, g, b) {
  return [
    0.4124564 * r + 0.3575761 * g + 0.1804375 * b,
    0.2126729 * r + 0.7151522 * g + 0.072175 * b,
    0.0193339 * r + 0.119192 * g + 0.9503041 * b,
  ];
}

function xyzToYcxcz(x, y, z) {
  const xn = x / D65_X;
  const yn = y / D65_Y;
  const zn = z / D65_Z;
  return [116.0 * yn - 16.0, 500.0 * (xn - yn), 200.0 * (yn - zn)];
}

function ycxczToXyz(y, cx, cz) {
  const yn = (y + 16.0) / 116.0;
  const xn = cx / 500.0 + yn;
  const zn = yn - cz / 200.0;
  return [xn * D65_X, yn * D65_Y, zn * D65_Z];
}

function labF(t) {
  const delta = 6.0 / 29.0;
  const delta3 = delta * delta * delta;
  const factor = 1.0 / (3.0 * delta * delta);
  const v = t > 0 ? t : 0;
  return v > delta3 ? Math.cbrt(v) : factor * v + 4.0 / 29.0;
}

function xyzToHuntLab(x, y, z) {
  const fx = labF(x / D65_X);
  const fy = labF(y / D65_Y);
  const fz = labF(z / D65_Z);
  const l = 116.0 * fy - 16.0;
  const a = 500.0 * (fx - fy);
  const b = 200.0 * (fy - fz);
  const hunt = 0.01 * l;
  return [l, a * hunt, b * hunt];
}

function gaussian1d(sigma) {
  if (sigma < 0.15) return new Float64Array([1.0]);
  const radius = Math.ceil(3.0 * sigma);
  const k = new Float64Array(2 * radius + 1);
  const inv2s2 = 1.0 / (2.0 * sigma * sigma);
  let sum = 0;
  for (let i = -radius; i <= radius; i++) {
    const v = Math.exp(-(i * i) * inv2s2);
    k[i + radius] = v;
    sum += v;
  }
  for (let i = 0; i < k.length; i++) k[i] /= sum;
  return k;
}

function featureKernels(sigma) {
  const s = Math.max(sigma, 0.7);
  const radius = Math.ceil(3.0 * s);
  const len = 2 * radius + 1;
  const s2 = s * s;
  const inv2s2 = 1.0 / (2.0 * s2);
  const g = new Float64Array(len);
  const g1 = new Float64Array(len);
  const g2 = new Float64Array(len);
  let sumG = 0;
  let posG1 = 0;
  let sumG2 = 0;
  for (let i = -radius; i <= radius; i++) {
    const e = Math.exp(-(i * i) * inv2s2);
    const idx = i + radius;
    g[idx] = e;
    g1[idx] = (-i * e) / s2;
    g2[idx] = ((i * i) / s2 - 1.0) * (e / s2);
    sumG += e;
    if (g1[idx] > 0) posG1 += g1[idx];
    sumG2 += g2[idx];
  }
  for (let i = 0; i < len; i++) g[i] /= sumG;
  if (posG1 > 0) for (let i = 0; i < len; i++) g1[i] /= posG1;
  const meanG2 = sumG2 / len;
  let posG2 = 0;
  for (let i = 0; i < len; i++) {
    g2[i] -= meanG2;
    if (g2[i] > 0) posG2 += g2[i];
  }
  if (posG2 > 0) for (let i = 0; i < len; i++) g2[i] /= posG2;
  return [g, g1, g2];
}

function convolveSeparable(src, w, h, kx, ky) {
  const rx = kx.length >> 1;
  const ry = ky.length >> 1;
  const tmp = new Float64Array(w * h);
  for (let y = 0; y < h; y++) {
    const row = y * w;
    for (let x = 0; x < w; x++) {
      let acc = 0;
      for (let ki = 0; ki < kx.length; ki++) {
        let sx = x + ki - rx;
        if (sx < 0) sx = 0;
        else if (sx >= w) sx = w - 1;
        acc += src[row + sx] * kx[ki];
      }
      tmp[row + x] = acc;
    }
  }
  const dst = new Float64Array(w * h);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      let acc = 0;
      for (let ki = 0; ki < ky.length; ki++) {
        let sy = y + ki - ry;
        if (sy < 0) sy = 0;
        else if (sy >= h) sy = h - 1;
        acc += tmp[sy * w + x] * ky[ki];
      }
      dst[y * w + x] = acc;
    }
  }
  return dst;
}

function csfFilter(plane, w, h, w1, s1, w2, s2) {
  const k1 = gaussian1d(s1);
  const k2 = gaussian1d(s2);
  const b1 = convolveSeparable(plane, w, h, k1, k1);
  const b2 = convolveSeparable(plane, w, h, k2, k2);
  const inv = 1.0 / (w1 + w2);
  const out = new Float64Array(plane.length);
  for (let i = 0; i < out.length; i++) out[i] = (w1 * b1[i] + w2 * b2[i]) * inv;
  return out;
}

function toYcxczPlanes(rgba, n) {
  const y = new Float64Array(n);
  const cx = new Float64Array(n);
  const cz = new Float64Array(n);
  for (let i = 0; i < n; i++) {
    const o = i * 4;
    const [X, Y, Z] = linearRgbToXyz(
      srgbToLinear(rgba[o] / 255),
      srgbToLinear(rgba[o + 1] / 255),
      srgbToLinear(rgba[o + 2] / 255),
    );
    const [yp, cxp, czp] = xyzToYcxcz(X, Y, Z);
    y[i] = yp;
    cx[i] = cxp;
    cz[i] = czp;
  }
  return [y, cx, cz];
}

function extractFeatures(yPlane, w, h, ppd) {
  const yn = new Float64Array(yPlane.length);
  for (let i = 0; i < yn.length; i++) {
    const v = (yPlane[i] + 16.0) / 116.0;
    yn[i] = v < 0 ? 0 : v > 1 ? 1 : v;
  }
  const sigma = Math.max(Math.min(0.5 * 0.082 * ppd, Math.min(w, h) * 0.25), 0.7);
  const [g, g1, g2] = featureKernels(sigma);
  return {
    gx: convolveSeparable(yn, w, h, g1, g),
    gy: convolveSeparable(yn, w, h, g, g1),
    gxx: convolveSeparable(yn, w, h, g2, g),
    gyy: convolveSeparable(yn, w, h, g, g2),
  };
}

/**
 * Computes Andersson et al. 2020 FLIP between two top-down RGBA8 images.
 * @returns {{ flipMean: number, flipMax: number, meanAbsDiff: number }}
 */
export function computeFlipRgba(refRgba, testRgba, width, height, ppd = DEFAULT_PPD) {
  const n = width * height;
  if (n === 0) return { flipMean: 0, flipMax: 0, meanAbsDiff: 0 };
  const [ry, rcx, rcz] = toYcxczPlanes(refRgba, n);
  const [ty, tcx, tcz] = toYcxczPlanes(testRgba, n);

  const rfY = csfFilter(ry, width, height, 0.8562, 0.02 * ppd, 0.1438, 0.06 * ppd);
  const rfCx = csfFilter(rcx, width, height, 0.8056, 0.02 * ppd, 0.1944, 0.12 * ppd);
  const rfCz = csfFilter(rcz, width, height, 0.6512, 0.04 * ppd, 0.3488, 0.25 * ppd);
  const tfY = csfFilter(ty, width, height, 0.8562, 0.02 * ppd, 0.1438, 0.06 * ppd);
  const tfCx = csfFilter(tcx, width, height, 0.8056, 0.02 * ppd, 0.1944, 0.12 * ppd);
  const tfCz = csfFilter(tcz, width, height, 0.6512, 0.04 * ppd, 0.3488, 0.25 * ppd);

  const rFeat = extractFeatures(ry, width, height, ppd);
  const tFeat = extractFeatures(ty, width, height, ppd);

  let sum = 0;
  let maxErr = 0;
  let absSum = 0;
  for (let i = 0; i < n; i++) {
    const rLab = xyzToHuntLab(...ycxczToXyz(rfY[i], rfCx[i], rfCz[i]));
    const tLab = xyzToHuntLab(...ycxczToXyz(tfY[i], tfCx[i], tfCz[i]));
    const deHyab = Math.abs(rLab[0] - tLab[0]) + Math.hypot(rLab[1] - tLab[1], rLab[2] - tLab[2]);
    const deC = Math.pow(Math.min(Math.max(deHyab / 100.0, 0), 1), 0.7);
    const deEdge = Math.hypot(rFeat.gx[i] - tFeat.gx[i], rFeat.gy[i] - tFeat.gy[i]) * INV_SQRT2;
    const dePoint = Math.hypot(rFeat.gxx[i] - tFeat.gxx[i], rFeat.gyy[i] - tFeat.gyy[i]) * INV_SQRT2;
    const deF = Math.pow(Math.min(Math.max(Math.max(deEdge, dePoint), 0), 1), 0.5);
    const err = deC <= 0 ? 0 : Math.min(Math.max(Math.pow(deC, 1.0 - deF), 0), 1);
    sum += err;
    if (err > maxErr) maxErr = err;
    const o = i * 4;
    absSum += (Math.abs(refRgba[o] - testRgba[o]) + Math.abs(refRgba[o + 1] - testRgba[o + 1]) + Math.abs(refRgba[o + 2] - testRgba[o + 2])) / (3 * 255);
  }
  return { flipMean: sum / n, flipMax: maxErr, meanAbsDiff: absSum / n };
}
