// stand-view.js — interactive isometric & top-down canopy renderer for the Forest demo.

import { SPECIES_META } from "./readouts.js";

const TREE_STRIDE = 10;
const FALLEN_STRIDE = 8;

/** Computes isometric ground-plane projection parameters for canvas dimensions. */
export function computeIsoTransform(width, height, extentX, extentZ) {
  const span = Math.max(extentX, extentZ, 10);
  const scaleX = (width * 0.43) / span;
  const scaleY = (height * 0.20) / span;
  const heightPxPerM = (height * 0.33) / 42;
  const originX = width * 0.5;
  const originY = height * 0.68;
  return { scaleX, scaleY, heightPxPerM, originX, originY, extentX, extentZ };
}

/** Projects stand world coordinates `(x, y, z)` to isometric canvas pixels. */
export function projectIso(tx, x, y, z) {
  const cx = x - tx.extentX * 0.5;
  const cz = z - tx.extentZ * 0.5;
  const sx = tx.originX + (cx - cz) * tx.scaleX;
  const sy = tx.originY + (cx + cz) * tx.scaleY - y * tx.heightPxPerM;
  return { sx, sy };
}

/** Inverse-projects a canvas pixel `(px, py)` onto the isometric ground plane `(x, z)`. */
export function unprojectIsoGround(tx, px, py) {
  const a = (px - tx.originX) / tx.scaleX;
  const b = (py - tx.originY) / tx.scaleY;
  const cx = 0.5 * (a + b);
  const cz = 0.5 * (b - a);
  return { x: cx + tx.extentX * 0.5, z: cz + tx.extentZ * 0.5 };
}

/** Computes top-down canopy map transform. */
export function computeTopTransform(width, height, extentX, extentZ) {
  const pad = 26;
  const scale = Math.min((width - pad * 2) / extentX, (height - pad * 2) / extentZ);
  const ox = (width - extentX * scale) * 0.5;
  const oy = (height - extentZ * scale) * 0.5;
  return { ox, oy, scale, extentX, extentZ };
}

/** Maps a canvas click pixel to stand world coordinates `(x, z)` in either view mode. */
export function canvasPixelToWorld(viewMode, width, height, extentX, extentZ, px, py) {
  if (viewMode === "top") {
    const t = computeTopTransform(width, height, extentX, extentZ);
    return { x: (px - t.ox) / t.scale, z: (py - t.oy) / t.scale };
  }
  const tx = computeIsoTransform(width, height, extentX, extentZ);
  return unprojectIsoGround(tx, px, py);
}

/** Finds the nearest living tree to world point `(wx, wz)` for hover highlight. */
export function pickNearestTree(instances, wx, wz, maxDist = 5.5) {
  if (!instances || instances.length < TREE_STRIDE) return null;
  let best = null;
  let bestScore = Infinity;
  const maxD2 = maxDist * maxDist;
  for (let i = 0; i < instances.length; i += TREE_STRIDE) {
    const x = instances[i];
    const z = instances[i + 1];
    const h = instances[i + 3];
    const cr = instances[i + 4];
    const dx = x - wx;
    const dz = z - wz;
    const d2 = dx * dx + dz * dz;
    const pickR2 = Math.max(maxD2, cr * cr);
    if (d2 <= pickR2) {
      const score = d2 - h * 0.45;
      if (score < bestScore) {
        bestScore = score;
        best = {
          x,
          z,
          dbh: instances[i + 2],
          height: h,
          crownR: cr,
          species: Math.round(instances[i + 6]),
          light: instances[i + 7],
          age: Math.round(instances[i + 8]),
          id: Math.round(instances[i + 9]),
        };
      }
    }
  }
  return best;
}

/** Deterministic tiny hash in `[0, 1)` from integer `n` for organic crown lobes. */
function hash01(n) {
  let x = (n * 2654435761) >>> 0;
  x = ((x ^ (x >>> 16)) * 2246822519) >>> 0;
  return (x >>> 0) / 4294967296;
}

/** Returns a warm-sunlit meadow vs cool shaded forest-floor soil colour for `I/I₀`. */
function floorColor(light) {
  const l = Math.max(0, Math.min(1, light));
  const r = Math.round(52 + l * 138);
  const g = Math.round(68 + l * 124);
  const b = Math.round(45 + l * 54);
  return `rgb(${r},${g},${b})`;
}

/** Renders the complete forest stand in either `"iso"` or `"top"` view mode. */
export function drawForestStand(canvas, opts) {
  const {
    viewMode,
    instances,
    fallen,
    lightGrid,
    gridNx,
    gridNz,
    extentX,
    extentZ,
    year,
    hoverTree,
  } = opts;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const w = Math.max(320, Math.round(canvas.clientWidth || 720));
  const h = Math.max(220, Math.round(canvas.clientHeight || 450));
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }

  ctx.save();
  ctx.scale(dpr, dpr);

  const sky = ctx.createLinearGradient(0, 0, 0, h);
  sky.addColorStop(0, "#cfe1f2");
  sky.addColorStop(0.55, "#eef3ec");
  sky.addColorStop(1, "#e5e0d4");
  ctx.fillStyle = sky;
  ctx.fillRect(0, 0, w, h);

  if (viewMode === "top") {
    drawTopView(ctx, w, h, extentX, extentZ, gridNx, gridNz, lightGrid, instances, fallen, hoverTree);
  } else {
    drawIsoView(ctx, w, h, extentX, extentZ, gridNx, gridNz, lightGrid, instances, fallen, hoverTree, year);
  }

  // Subtle corner scale / year badge.
  ctx.fillStyle = "rgba(26, 29, 36, 0.80)";
  ctx.fillRect(12, 12, 162, 26);
  ctx.fillStyle = "#ffffff";
  ctx.font = "600 12px system-ui, sans-serif";
  ctx.textBaseline = "middle";
  ctx.textAlign = "left";
  ctx.fillText(`Year ${year} · ${Math.round(extentX)}×${Math.round(extentZ)} m`, 20, 25);

  ctx.restore();
}

function drawCrownLobes(ctx, spCode, meta, mid, top, baseY, crownBasePx, rx, ry, id, light) {
  const shadeAlpha = 0.78 + 0.20 * Math.min(1, light);
  ctx.globalAlpha = shadeAlpha;

  if (spCode === 3) {
    // Tiered conical Scots pine silhouette.
    ctx.fillStyle = meta.color;
    const tiers = 3;
    const botY = baseY - crownBasePx;
    const spanY = Math.max(4, botY - top.sy);
    for (let t = 0; t < tiers; t++) {
      const f0 = t / tiers;
      const f1 = (t + 1.2) / tiers;
      const yTop = top.sy + spanY * f0 * 0.78;
      const yBot = top.sy + spanY * Math.min(1, f1);
      const wTier = rx * (0.48 + 0.55 * f1);
      ctx.beginPath();
      ctx.moveTo(top.sx, yTop);
      ctx.lineTo(mid.sx - wTier, yBot);
      ctx.lineTo(mid.sx + wTier, yBot);
      ctx.closePath();
      ctx.fill();
    }
    ctx.fillStyle = "rgba(255, 252, 224, 0.16)";
    ctx.beginPath();
    ctx.moveTo(top.sx, top.sy);
    ctx.lineTo(mid.sx - rx * 0.55, mid.sy);
    ctx.lineTo(mid.sx + rx * 0.08, mid.sy);
    ctx.closePath();
    ctx.fill();
    ctx.globalAlpha = 1;
    return;
  }

  // Organic multi-lobe broadleaf crown (seeded per tree id).
  const j1 = (hash01(id * 3 + 1) - 0.5) * 0.32;
  const j2 = (hash01(id * 3 + 2) - 0.5) * 0.28;
  const wScale = spCode === 1 ? 0.72 : 1.0;
  const hScale = spCode === 1 ? 1.15 : 0.96;
  const wr = rx * wScale;
  const hr = ry * hScale;

  // Lower-right shaded under-crown lobe.
  ctx.fillStyle = "rgba(18, 34, 22, 0.34)";
  ctx.beginPath();
  ctx.ellipse(mid.sx + wr * 0.18, mid.sy + hr * 0.22, wr * 0.82, hr * 0.74, 0, 0, Math.PI * 2);
  ctx.fill();

  // Main clustered foliage lobes.
  ctx.fillStyle = meta.color;
  const lobes = [
    [-0.36 + j1 * 0.4, 0.12, 0.66, 0.66],
    [0.36 + j2 * 0.4, 0.14, 0.66, 0.64],
    [j1 * 0.5, -0.26, 0.74, 0.72],
    [0, 0.04, 0.84, 0.76],
  ];
  for (const [ox, oy, sr, sh] of lobes) {
    ctx.beginPath();
    ctx.ellipse(mid.sx + ox * wr, mid.sy + oy * hr, wr * sr, hr * sh, 0, 0, Math.PI * 2);
    ctx.fill();
  }

  // Sunlit upper-left foliage highlights.
  ctx.fillStyle = "rgba(255, 250, 214, 0.22)";
  ctx.beginPath();
  ctx.ellipse(mid.sx - wr * 0.24, mid.sy - hr * 0.30, wr * 0.42, hr * 0.34, -0.25, 0, Math.PI * 2);
  ctx.fill();
  ctx.globalAlpha = 1;
}

function drawIsoView(ctx, w, h, extentX, extentZ, nx, nz, lightGrid, instances, fallen, hoverTree, year) {
  const tx = computeIsoTransform(w, h, extentX, extentZ);
  const cw = extentX / nx;
  const cd = extentZ / nz;

  // Draw isometric ground cells coloured by Beer–Lambert forest-floor light.
  for (let iz = 0; iz < nz; iz++) {
    for (let ix = 0; ix < nx; ix++) {
      const l = lightGrid ? lightGrid[ix + nx * iz] : 1;
      const p0 = projectIso(tx, ix * cw, 0, iz * cd);
      const p1 = projectIso(tx, (ix + 1) * cw, 0, iz * cd);
      const p2 = projectIso(tx, (ix + 1) * cw, 0, (iz + 1) * cd);
      const p3 = projectIso(tx, ix * cw, 0, (iz + 1) * cd);
      ctx.beginPath();
      ctx.moveTo(p0.sx, p0.sy);
      ctx.lineTo(p1.sx, p1.sy);
      ctx.lineTo(p2.sx, p2.sy);
      ctx.lineTo(p3.sx, p3.sy);
      ctx.closePath();
      ctx.fillStyle = floorColor(l);
      ctx.fill();
    }
  }

  // Earth slab edge bevel along front two sides of the stand.
  const cLeft = projectIso(tx, 0, 0, extentZ);
  const cFront = projectIso(tx, extentX, 0, extentZ);
  const cRight = projectIso(tx, extentX, 0, 0);
  const slabH = 12;
  ctx.fillStyle = "#5c4d3c";
  ctx.beginPath();
  ctx.moveTo(cLeft.sx, cLeft.sy);
  ctx.lineTo(cFront.sx, cFront.sy);
  ctx.lineTo(cFront.sx, cFront.sy + slabH);
  ctx.lineTo(cLeft.sx, cLeft.sy + slabH);
  ctx.closePath();
  ctx.fill();
  ctx.fillStyle = "#463a2d";
  ctx.beginPath();
  ctx.moveTo(cFront.sx, cFront.sy);
  ctx.lineTo(cRight.sx, cRight.sy);
  ctx.lineTo(cRight.sx, cRight.sy + slabH);
  ctx.lineTo(cFront.sx, cFront.sy + slabH);
  ctx.closePath();
  ctx.fill();

  // Recent fallen logs resting on the forest floor.
  if (fallen && fallen.length >= FALLEN_STRIDE) {
    for (let i = 0; i < fallen.length; i += FALLEN_STRIDE) {
      const fx = fallen[i];
      const fz = fallen[i + 1];
      const fDbh = fallen[i + 2];
      const fH = fallen[i + 3];
      const fellYr = fallen[i + 5];
      const ang = fallen[i + 6];
      const decay = Math.max(0, 1 - Math.max(0, year - fellYr) / 45);
      if (decay <= 0.05) continue;
      const len = Math.min(fH * 0.55, 11);
      const ex = Math.max(0, Math.min(extentX, fx + Math.cos(ang) * len));
      const ez = Math.max(0, Math.min(extentZ, fz + Math.sin(ang) * len));
      const a = projectIso(tx, fx, 0, fz);
      const b = projectIso(tx, ex, 0, ez);
      ctx.strokeStyle = `rgba(98, 72, 48, ${(0.25 + 0.65 * decay).toFixed(2)})`;
      ctx.lineWidth = Math.max(1.4, fDbh * 0.055);
      ctx.lineCap = "round";
      ctx.beginPath();
      ctx.moveTo(a.sx, a.sy);
      ctx.lineTo(b.sx, b.sy);
      ctx.stroke();
    }
  }

  // Depth-sort living trees back-to-front by (x + z).
  const nTrees = instances ? Math.floor(instances.length / TREE_STRIDE) : 0;
  const order = new Array(nTrees);
  for (let i = 0; i < nTrees; i++) {
    const off = i * TREE_STRIDE;
    order[i] = { off, depth: instances[off] + instances[off + 1] };
  }
  order.sort((a, b) => a.depth - b.depth);

  for (let i = 0; i < nTrees; i++) {
    const off = order[i].off;
    const x = instances[off];
    const z = instances[off + 1];
    const dbh = instances[off + 2];
    const height = instances[off + 3];
    const crownR = instances[off + 4];
    const crownBase = instances[off + 5];
    const spCode = Math.round(instances[off + 6]);
    const light = instances[off + 7];
    const id = Math.round(instances[off + 9]);
    const meta = SPECIES_META[spCode] || SPECIES_META[0];

    const base = projectIso(tx, x, 0, z);
    const mid = projectIso(tx, x, crownBase + (height - crownBase) * 0.52, z);
    const top = projectIso(tx, x, height, z);
    const trunkW = Math.max(1.1, Math.min(7.0, dbh * 0.08));
    const rx = Math.max(2.6, crownR * tx.scaleX * 1.1);
    const ry = Math.max(2.6, (height - crownBase) * tx.heightPxPerM * 0.54);

    // Ground shadow ellipse.
    ctx.fillStyle = "rgba(18, 28, 20, 0.16)";
    ctx.beginPath();
    ctx.ellipse(base.sx + rx * 0.22, base.sy + 1, rx * 0.72, rx * 0.30, 0, 0, Math.PI * 2);
    ctx.fill();

    // Trunk.
    ctx.strokeStyle = meta.bark;
    ctx.lineWidth = trunkW;
    ctx.lineCap = "butt";
    ctx.beginPath();
    ctx.moveTo(base.sx, base.sy);
    ctx.lineTo(mid.sx, mid.sy);
    ctx.stroke();

    drawCrownLobes(ctx, spCode, meta, mid, top, base.sy, crownBase * tx.heightPxPerM, rx, ry, id, light);

    if (hoverTree && hoverTree.id === id) {
      ctx.strokeStyle = "#f59e0b";
      ctx.lineWidth = 2.2;
      ctx.beginPath();
      ctx.ellipse(mid.sx, mid.sy, rx + 3, ry + 3, 0, 0, Math.PI * 2);
      ctx.stroke();
    }
  }
}

function drawTopView(ctx, w, h, extentX, extentZ, nx, nz, lightGrid, instances, fallen, hoverTree) {
  const t = computeTopTransform(w, h, extentX, extentZ);
  const cw = extentX / nx;
  const cd = extentZ / nz;

  for (let iz = 0; iz < nz; iz++) {
    for (let ix = 0; ix < nx; ix++) {
      const l = lightGrid ? lightGrid[ix + nx * iz] : 1;
      ctx.fillStyle = floorColor(l);
      ctx.fillRect(t.ox + ix * cw * t.scale, t.oy + iz * cd * t.scale, cw * t.scale + 0.5, cd * t.scale + 0.5);
    }
  }

  if (fallen && fallen.length >= FALLEN_STRIDE) {
    ctx.strokeStyle = "rgba(92, 66, 40, 0.7)";
    ctx.lineCap = "round";
    for (let i = 0; i < fallen.length; i += FALLEN_STRIDE) {
      const fx = t.ox + fallen[i] * t.scale;
      const fz = t.oy + fallen[i + 1] * t.scale;
      const len = Math.min(fallen[i + 3] * 0.5, 10);
      const ang = fallen[i + 6];
      const ex = Math.max(0, Math.min(extentX, fallen[i] + Math.cos(ang) * len));
      const ez = Math.max(0, Math.min(extentZ, fallen[i + 1] + Math.sin(ang) * len));
      ctx.lineWidth = Math.max(1.5, fallen[i + 2] * 0.05);
      ctx.beginPath();
      ctx.moveTo(fx, fz);
      ctx.lineTo(t.ox + ex * t.scale, t.oy + ez * t.scale);
      ctx.stroke();
    }
  }

  const nTrees = instances ? Math.floor(instances.length / TREE_STRIDE) : 0;
  const order = new Array(nTrees);
  for (let i = 0; i < nTrees; i++) {
    const off = i * TREE_STRIDE;
    order[i] = { off, h: instances[off + 3] };
  }
  order.sort((a, b) => a.h - b.h);

  for (let i = 0; i < nTrees; i++) {
    const off = order[i].off;
    const cx = t.ox + instances[off] * t.scale;
    const cz = t.oy + instances[off + 1] * t.scale;
    const cr = Math.max(2.2, instances[off + 4] * t.scale);
    const spCode = Math.round(instances[off + 6]);
    const id = Math.round(instances[off + 9]);
    const meta = SPECIES_META[spCode] || SPECIES_META[0];

    ctx.fillStyle = meta.color;
    ctx.globalAlpha = 0.78;
    ctx.beginPath();
    ctx.arc(cx, cz, cr, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = "rgba(18, 28, 20, 0.35)";
    ctx.lineWidth = 0.8;
    ctx.stroke();
    ctx.globalAlpha = 1;

    if (hoverTree && hoverTree.id === id) {
      ctx.strokeStyle = "#f59e0b";
      ctx.lineWidth = 2.4;
      ctx.beginPath();
      ctx.arc(cx, cz, cr + 2.5, 0, Math.PI * 2);
      ctx.stroke();
    }
  }

  ctx.strokeStyle = "#5c4d3c";
  ctx.lineWidth = 1.5;
  ctx.strokeRect(t.ox, t.oy, extentX * t.scale, extentZ * t.scale);
}
