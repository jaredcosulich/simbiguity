// terrain-atlas-composite.js — Pure, deterministic 4×2 natural terrain material
// atlas compositor combining decoded CC0 `plaster` (mineral grit) and `fabric`
// (fibrous grain) scans with per-layer relief, roughness, AO and Sobel normals.

/**
 * Physical per-layer target sRGB colour and perceptual roughness matching
 * `TERRAIN_LAYER_LINEAR_COLOR` / `TERRAIN_LAYER_ROUGHNESS` in
 * `crates/simbiguity-render/src/terrain_material.rs`.
 */
export const TERRAIN_LAYER_SPECS = Object.freeze([
  { id: "grass", srgb: [74, 104, 52], rough: 0.82 },
  { id: "soil", srgb: [100, 78, 56], rough: 0.88 },
  { id: "rock", srgb: [108, 106, 102], rough: 0.74 },
  { id: "scree", srgb: [126, 122, 114], rough: 0.76 },
  { id: "sand", srgb: [158, 140, 110], rough: 0.80 },
  { id: "snow", srgb: [226, 234, 242], rough: 0.46 },
  { id: "wet_soil", srgb: [68, 70, 52], rough: 0.36 },
  { id: "dry_ridge", srgb: [146, 130, 100], rough: 0.89 },
]);

const clampByte = (v) => (v <= 0 ? 0 : v >= 255 ? 255 : Math.round(v));
const smooth = (a, b, x) => {
  const t = Math.max(0, Math.min(1, (x - a) / (b - a)));
  return t * t * (3 - 2 * t);
};

function hash2(x, y, seed) {
  let h = (Math.imul(x, 374761393) + Math.imul(y, 668265263) + Math.imul(seed, 1274126177)) | 0;
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967295;
}

/** Tileable Worley cellular noise returning `[f1, f2 - f1, cellId]`. */
export function periodicWorley(u, v, cells, seed) {
  const gx = u * cells;
  const gy = v * cells;
  const ix = Math.floor(gx);
  const iy = Math.floor(gy);
  let d1Sq = 9;
  let d2Sq = 9;
  let cid = 0.5;
  for (let dy = -1; dy <= 1; dy++) {
    const cy = ((iy + dy) % cells + cells) % cells;
    for (let dx = -1; dx <= 1; dx++) {
      const cx = ((ix + dx) % cells + cells) % cells;
      const ox = hash2(cx, cy, seed);
      const oy = hash2(cx, cy, seed + 57);
      const px = ix + dx + 0.14 + 0.72 * ox - gx;
      const py = iy + dy + 0.14 + 0.72 * oy - gy;
      const dSq = px * px + py * py;
      if (dSq < d1Sq) {
        d2Sq = d1Sq;
        d1Sq = dSq;
        cid = hash2(cx, cy, seed + 113);
      } else if (dSq < d2Sq) {
        d2Sq = dSq;
      }
    }
  }
  const d1 = Math.sqrt(d1Sq);
  const d2 = Math.sqrt(d2Sq);
  return [d1 < 1 ? d1 : 1, Math.max(0, Math.min(1, d2 - d1)), cid];
}

/** Computes mean perceived luminance across an RGBA8 buffer, clamped to `>= 16`. */
export function meanLuma(rgba) {
  let sum = 0;
  const n = rgba.length / 4;
  for (let i = 0; i < rgba.length; i += 4) {
    sum += 0.299 * rgba[i] + 0.587 * rgba[i + 1] + 0.114 * rgba[i + 2];
  }
  return Math.max(sum / Math.max(n, 1), 16);
}

function evalOrganicLayer(layer, u, v, spec, pLum, pHgt, pRough, fLum, fHgt, nx, ny) {
  let [r, g, b] = spec.srgb;
  if (layer === 0) {
    const clump = 0.5 + 0.5 * Math.sin(u * Math.PI * 4 + pHgt * 2.4) * Math.cos(v * Math.PI * 4 - pHgt * 2.0);
    const dry = smooth(0.62, 0.88, pHgt * 0.65 + clump * 0.35);
    const shade = Math.max(0.62, Math.min(1.42, 0.72 + 0.38 * fLum + 0.26 * (pLum - 1.0) + 0.14 * clump));
    const hVal = 0.18 + 0.28 * fHgt + 0.22 * pHgt;
    return [
      r * shade + 24 * dry,
      g * shade + 14 * dry,
      b * shade * (0.92 + 0.16 * fHgt),
      hVal,
      Math.min(0.96, spec.rough + (pRough - 0.5) * 0.18 + 0.05 * dry),
      0.64 + 0.36 * hVal,
      nx,
      ny,
    ];
  }
  if (layer === 1) {
    const [d1, edge, cid] = periodicWorley(u, v, 14, 19);
    const clod = smooth(0.06, 0.24, edge) * (1 - d1 * 0.5);
    const shade = Math.max(0.55, Math.min(1.45, (0.72 + 0.32 * cid) * (0.78 + 0.44 * pLum)));
    const hVal = 0.14 + 0.30 * pHgt + 0.26 * clod;
    return [
      r * shade,
      g * shade,
      b * shade,
      hVal,
      Math.min(0.98, spec.rough + (pRough - 0.5) * 0.20),
      0.56 + 0.44 * hVal,
      nx,
      ny,
    ];
  }
  if (layer === 4) {
    const ripple = 0.5 + 0.5 * Math.sin((u * 10 + 0.35 * pHgt) * Math.PI * 2);
    const shade = (0.84 + 0.22 * ripple) * (0.86 + 0.28 * pLum);
    const hVal = 0.28 + 0.24 * ripple + 0.20 * pHgt;
    return [
      r * shade,
      g * shade,
      b * shade,
      hVal,
      Math.min(0.94, spec.rough + (pRough - 0.5) * 0.14),
      0.76 + 0.24 * hVal,
      nx,
      ny,
    ];
  }
  const drift = 0.5 + 0.5 * Math.sin((u * 3 + v * 1.5 + 0.4 * pHgt) * Math.PI * 2);
  const shade = 0.93 + 0.10 * drift + 0.05 * (pLum - 1.0);
  const hVal = 0.44 + 0.28 * drift + 0.14 * pHgt;
  return [
    r * shade,
    g * shade,
    b * shade,
    hVal,
    Math.max(0.32, Math.min(0.70, spec.rough + (pRough - 0.5) * 0.18)),
    0.84 + 0.16 * drift,
    nx * 0.45,
    ny * 0.45,
  ];
}

function evalRockScreeLayer(layer, u, v, spec, pLum, pHgt, pRough, pAo, nx, ny) {
  const [r, g, b] = spec.srgb;
  if (layer === 2) {
    const [, edgeA, cidA] = periodicWorley(u, v * 1.4, 4, 37);
    const [, edgeB, cidB] = periodicWorley(u, v, 9, 61);
    const crack = smooth(0.02, 0.15, edgeA) * (0.65 + 0.35 * smooth(0.02, 0.14, edgeB));
    const crevice = 0.48 + 0.52 * crack;
    const tone = (0.72 + 0.30 * cidA + 0.14 * (cidB - 0.5)) * (0.76 + 0.48 * pLum) * crevice;
    const warm = (cidA - 0.5) * 0.06;
    return [
      r * tone * (1 + warm),
      g * tone,
      b * tone * (1.02 - warm),
      0.42 + 0.30 * crack + 0.16 * cidA + 0.12 * pHgt,
      Math.max(0.48, Math.min(0.96, spec.rough + 0.18 * (1 - crack) + (pRough - 0.5) * 0.22)),
      0.42 + 0.58 * crack * (0.65 + 0.35 * pAo),
      nx * 1.35,
      ny * 1.35,
    ];
  }
  const [d1a, edgeA, cidA] = periodicWorley(u, v, 11, 53);
  const [d1b, edgeB, cidB] = periodicWorley(u, v, 24, 97);
  const bigStone = smooth(0.04, 0.20, edgeA) * Math.max(0, 1 - d1a * 0.85);
  const smallPebble = smooth(0.04, 0.20, edgeB) * Math.max(0, 1 - d1b * 0.82);
  const stoneMask = Math.max(bigStone, smallPebble * 0.78);
  const cid = bigStone >= smallPebble * 0.78 ? cidA : cidB;
  const tone = (0.68 + 0.52 * cid) * (0.82 + 0.36 * pLum);
  const warm = (cid - 0.5) * 0.10;
  const dustMix = smooth(0.08, 0.42, stoneMask);
  return [
    74 * (1 - dustMix) + r * tone * (1 + warm) * dustMix,
    62 * (1 - dustMix) + g * tone * dustMix,
    48 * (1 - dustMix) + b * tone * (1 - warm) * dustMix,
    0.10 + 0.78 * stoneMask + 0.12 * pHgt,
    Math.max(0.48, Math.min(0.96, spec.rough - 0.16 * dustMix + 0.14 * (1 - dustMix))),
    0.38 + 0.62 * (0.28 + 0.72 * dustMix),
    nx,
    ny,
  ];
}

function evalWetDryLayer(layer, u, v, spec, pLum, pHgt, fHgt, nx, ny) {
  const [r, g, b] = spec.srgb;
  if (layer === 6) {
    const puddle = 1 - smooth(0.28, 0.56, pHgt);
    const moss = smooth(0.58, 0.84, pHgt) * fHgt;
    const shade = (0.74 + 0.42 * pLum) * (1 - 0.30 * puddle);
    const hVal = 0.14 + 0.34 * pHgt + 0.16 * fHgt;
    return [
      r * shade,
      g * shade + 24 * moss,
      b * shade,
      hVal,
      Math.max(0.08, Math.min(0.62, spec.rough * (1 - 0.62 * puddle) + 0.22 * moss)),
      0.58 + 0.42 * hVal,
      nx * (1 - 0.75 * puddle),
      ny * (1 - 0.75 * puddle),
    ];
  }
  const [, edge, cid] = periodicWorley(u, v, 8, 83);
  const crust = smooth(0.04, 0.22, edge);
  const lichen = smooth(0.74, 0.92, fHgt) * 16;
  const shade = (0.76 + 0.34 * cid) * (0.80 + 0.40 * pLum);
  return [
    r * shade + lichen,
    g * shade + lichen * 1.1,
    b * shade + lichen * 0.7,
    0.32 + 0.34 * crust + 0.22 * pHgt,
    Math.min(0.98, spec.rough + 0.08 * (1 - crust)),
    0.54 + 0.46 * crust,
    nx,
    ny,
  ];
}

function evalLayerTexel(layer, u, v, spec, pLum, pHgt, pRough, pAo, fLum, fHgt, nx, ny) {
  if (layer === 2 || layer === 3) {
    return evalRockScreeLayer(layer, u, v, spec, pLum, pHgt, pRough, pAo, nx, ny);
  }
  if (layer === 6 || layer === 7) {
    return evalWetDryLayer(layer, u, v, spec, pLum, pHgt, fHgt, nx, ny);
  }
  return evalOrganicLayer(layer, u, v, spec, pLum, pHgt, pRough, fLum, fHgt, nx, ny);
}

function bakeTileNormals(
  layer, ts, w, x0, y0, tileHeights, tileRoughs, tileAos, scanNx, scanNy, surface,
) {
  const gain = layer === 2 || layer === 3 ? 4.2 : layer === 5 ? 1.4 : 2.6;
  for (let ly = 0; ly < ts; ly++) {
    const ym = (ly + ts - 1) % ts;
    const yp = (ly + 1) % ts;
    for (let lx = 0; lx < ts; lx++) {
      const xm = (lx + ts - 1) % ts;
      const xp = (lx + 1) % ts;
      const li = ly * ts + lx;
      const gx = (tileHeights[ly * ts + xp] - tileHeights[ly * ts + xm]) * gain;
      const gy = (tileHeights[yp * ts + lx] - tileHeights[ym * ts + lx]) * gain;
      const inv = 1 / Math.sqrt(gx * gx + gy * gy + 1);
      const nx = Math.max(-1, Math.min(1, -gx * inv * 0.72 + scanNx[li] * 0.45));
      const ny = Math.max(-1, Math.min(1, -gy * inv * 0.72 + scanNy[li] * 0.45));
      const di = ((y0 + ly) * w + (x0 + lx)) * 4;
      surface[di] = clampByte((nx * 0.5 + 0.5) * 255);
      surface[di + 1] = clampByte((ny * 0.5 + 0.5) * 255);
      surface[di + 2] = clampByte(tileRoughs[li] * 255);
      surface[di + 3] = clampByte(tileAos[li] * 255);
    }
  }
}

/**
 * Composites a single terrain layer tile (`0..7`) into the shared `4 × 2`
 * `albedo` (sRGB + height) and `surface` (packed Nxy + roughness + AO) buffers.
 */
export function compositeLayerInto(
  layer, scans, ts, w, albedo, surface, invPlaster, invFabric,
  tileHeights, tileRoughs, tileAos, scanNx, scanNy,
) {
  const plaster = scans.plaster;
  const fabric = scans.fabric ?? scans.plaster;
  const pW = plaster.albedo.width;
  const pH = plaster.albedo.height;
  const fW = fabric.albedo.width;
  const fH = fabric.albedo.height;
  const spec = TERRAIN_LAYER_SPECS[layer];
  const x0 = (layer & 3) * ts;
  const y0 = (layer >> 2) * ts;
  const ox = (layer * 73) % pW;
  const oy = (layer * 137) % pH;

  for (let ly = 0; ly < ts; ly++) {
    const v = (ly + 0.5) / ts;
    for (let lx = 0; lx < ts; lx++) {
      const u = (lx + 0.5) / ts;
      const px = (Math.floor((lx * pW) / ts) + ox) % pW;
      const py = (Math.floor((ly * pH) / ts) + oy) % pH;
      const pi = (py * pW + px) * 4;
      const pLum = (0.299 * plaster.albedo.data[pi] + 0.587 * plaster.albedo.data[pi + 1] + 0.114 * plaster.albedo.data[pi + 2]) * invPlaster;
      const pHgt = plaster.albedo.data[pi + 3] / 255;
      const pNx = (plaster.surface.data[pi] - 128) / 127;
      const pNy = (plaster.surface.data[pi + 1] - 128) / 127;
      const pRough = plaster.surface.data[pi + 2] / 255;
      const pAo = plaster.surface.data[pi + 3] / 255;

      const fx = (Math.floor((lx * fW * 2) / ts) + ox) % fW;
      const fy = (Math.floor((ly * fH * 2) / ts) + oy) % fH;
      const fi = (fy * fW + fx) * 4;
      const fLum = (0.299 * fabric.albedo.data[fi] + 0.587 * fabric.albedo.data[fi + 1] + 0.114 * fabric.albedo.data[fi + 2]) * invFabric;
      const fHgt = fabric.albedo.data[fi + 3] / 255;

      const [r, g, b, hVal, rough, ao, nx, ny] = evalLayerTexel(
        layer, u, v, spec, pLum, pHgt, pRough, pAo, fLum, fHgt, pNx, pNy,
      );
      const li = ly * ts + lx;
      const di = ((y0 + ly) * w + (x0 + lx)) * 4;
      tileHeights[li] = Math.max(0, Math.min(1, hVal));
      tileRoughs[li] = rough;
      tileAos[li] = ao;
      scanNx[li] = nx;
      scanNy[li] = ny;
      albedo[di] = clampByte(r);
      albedo[di + 1] = clampByte(g);
      albedo[di + 2] = clampByte(b);
      albedo[di + 3] = clampByte(tileHeights[li] * 255);
    }
  }
  bakeTileNormals(layer, ts, w, x0, y0, tileHeights, tileRoughs, tileAos, scanNx, scanNy, surface);
}

/**
 * Composites a `4 × 2` (`(4*tile) × (2*tile)`) RGBA8 natural terrain material
 * atlas from decoded CC0 `plaster` (organic mineral grit) and `fabric`
 * (fibrous organic grain) scans. Pure and deterministic.
 */
export function compositeTerrainAtlas(scans, tileSize = 128) {
  const ts = tileSize;
  const w = ts * 4;
  const h = ts * 2;
  const albedo = new Uint8Array(w * h * 4);
  const surface = new Uint8Array(w * h * 4);
  const plaster = scans.plaster;
  const fabric = scans.fabric ?? scans.plaster;
  const invPlaster = 1.0 / meanLuma(plaster.albedo.data);
  const invFabric = 1.0 / meanLuma(fabric.albedo.data);
  const tileHeights = new Float32Array(ts * ts);
  const tileRoughs = new Float32Array(ts * ts);
  const tileAos = new Float32Array(ts * ts);
  const scanNx = new Float32Array(ts * ts);
  const scanNy = new Float32Array(ts * ts);
  for (let layer = 0; layer < TERRAIN_LAYER_SPECS.length; layer++) {
    compositeLayerInto(
      layer, scans, ts, w, albedo, surface, invPlaster, invFabric,
      tileHeights, tileRoughs, tileAos, scanNx, scanNy,
    );
  }
  return { width: w, height: h, albedo, surface, detail: plaster.detail };
}
