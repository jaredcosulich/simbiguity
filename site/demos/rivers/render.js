// Pure color-mapping, arrow-field sampling, and Canvas2D renderer for Rivers.

function clamp01(t) {
  if (!Number.isFinite(t)) return 0;
  return t < 0 ? 0 : t > 1 ? 1 : t;
}

function lerp(a, b, t) {
  return a + (b - a) * t;
}

/** Maps dry terrain elevation and hillshade factor `[0..1]` to an `[r, g, b]` triple. */
export function terrainRgb(elevation, minBed, maxBed, shade) {
  const span = Math.max(maxBed - minBed, 1e-3);
  const t = clamp01((elevation - minBed) / span);
  // Warm valley earth -> sage -> upland limestone/granite.
  let r, g, b;
  if (t < 0.5) {
    const u = t * 2;
    r = lerp(126, 152, u);
    g = lerp(118, 145, u);
    b = lerp(96, 114, u);
  } else {
    const u = (t - 0.5) * 2;
    r = lerp(152, 204, u);
    g = lerp(145, 196, u);
    b = lerp(114, 182, u);
  }
  const lit = 0.72 + 0.42 * clamp01(shade);
  return [
    Math.min(255, Math.round(r * lit)),
    Math.min(255, Math.round(g * lit)),
    Math.min(255, Math.round(b * lit)),
  ];
}

/** Maps water depth and overlay mode (`depth` | `froude`) to an `[r, g, b, alpha]` tuple. */
export function waterRgba(depth, froude, overlay = "depth") {
  if (!Number.isFinite(depth) || depth <= 0.015) return [0, 0, 0, 0];
  const alpha = clamp01(0.32 + 0.68 * (1 - Math.exp(-depth * 1.45)));

  if (overlay === "froude") {
    // Cool indigo/blue (subcritical Fr < 1) -> bright gold (critical Fr ~ 1) -> crimson (supercritical Fr > 1.5).
    const fr = Math.max(0, Number.isFinite(froude) ? froude : 0);
    if (fr < 1.0) {
      const u = clamp01(fr);
      return [
        Math.round(lerp(28, 64, u)),
        Math.round(lerp(96, 196, u)),
        Math.round(lerp(182, 214, u)),
        alpha,
      ];
    }
    const u = clamp01((fr - 1.0) / 1.5);
    return [
      Math.round(lerp(246, 214, u)),
      Math.round(lerp(196, 56, u)),
      Math.round(lerp(42, 42, u)),
      alpha,
    ];
  }

  // Depth colormap: shallow turquoise -> river azure -> deep navy.
  const dNorm = clamp01(depth / 2.6);
  const r = Math.round(lerp(108, 18, dNorm));
  const g = Math.round(lerp(202, 74, dNorm));
  const b = Math.round(lerp(218, 148, dNorm));
  return [r, g, b, alpha];
}

/** Builds an RGBA Uint8ClampedArray (`width * height * 4`) for a river snapshot. */
export function rasterizeField(snapshot, overlay = "depth") {
  const { width, height, cellSize, bed, depth, froude } = snapshot;
  const rgba = new Uint8ClampedArray(width * height * 4);
  if (width <= 0 || height <= 0) return rgba;

  let minBed = Infinity;
  let maxBed = -Infinity;
  for (let i = 0; i < bed.length; i++) {
    if (bed[i] < minBed) minBed = bed[i];
    if (bed[i] > maxBed) maxBed = bed[i];
  }
  if (!Number.isFinite(minBed)) {
    minBed = 0;
    maxBed = 1;
  }

  const invDx = 1 / Math.max(cellSize || 1, 1e-3);
  for (let z = 0; z < height; z++) {
    for (let x = 0; x < width; x++) {
      const idx = z * width + x;
      const xl = Math.max(0, x - 1);
      const xr = Math.min(width - 1, x + 1);
      const zu = Math.max(0, z - 1);
      const zd = Math.min(height - 1, z + 1);
      const dzdx = (bed[z * width + xr] - bed[z * width + xl]) * 0.5 * invDx;
      const dzdz = (bed[zd * width + x] - bed[zu * width + x]) * 0.5 * invDx;
      // Northwest directional light for topographic relief.
      const nx = -dzdx;
      const nz = -dzdz;
      const ny = 1.0;
      const invLen = 1 / Math.hypot(nx, ny, nz);
      const shade = clamp01((nx * -0.55 + ny * 0.72 + nz * -0.42) * invLen * 0.9 + 0.35);

      const [tr, tg, tb] = terrainRgb(bed[idx], minBed, maxBed, shade);
      const [wr, wg, wb, wa] = waterRgba(depth[idx], froude[idx], overlay);

      const out = idx * 4;
      rgba[out] = Math.round(tr * (1 - wa) + wr * wa);
      rgba[out + 1] = Math.round(tg * (1 - wa) + wg * wa);
      rgba[out + 2] = Math.round(tb * (1 - wa) + wb * wa);
      rgba[out + 3] = 255;
    }
  }
  return rgba;
}

/** Computes subsampled flow arrow segments `[{ x, y, dx, dy, speed, froude }]` in canvas pixels. */
export function sampleFlowArrows(snapshot, canvasWidth, canvasHeight, stride = 4) {
  const { width, height, depth, vx, vz, froude } = snapshot;
  const arrows = [];
  if (width <= 0 || height <= 0 || canvasWidth <= 0 || canvasHeight <= 0) return arrows;

  const sx = canvasWidth / width;
  const sy = canvasHeight / height;
  const step = Math.max(1, stride | 0);
  const maxLen = Math.min(sx, sy) * step * 0.82;

  for (let z = Math.floor(step / 2); z < height; z += step) {
    for (let x = Math.floor(step / 2); x < width; x += step) {
      const idx = z * width + x;
      if (depth[idx] <= 0.04) continue;
      const u = vx[idx];
      const v = vz[idx];
      const speed = Math.hypot(u, v);
      if (speed < 0.08) continue;
      const len = Math.min(maxLen, (speed / 4.5) * maxLen);
      arrows.push({
        x: (x + 0.5) * sx,
        y: (z + 0.5) * sy,
        dx: (u / speed) * len,
        dy: (v / speed) * len,
        speed,
        froude: froude[idx],
      });
    }
  }
  return arrows;
}

/** Renders the terrain, water/Froude colormap, optional flow arrows, and legend onto a 2D canvas. */
export function renderRiverCanvas(canvas, snapshot, { overlay = "depth", arrows = true } = {}) {
  const ctx = canvas.getContext("2d");
  if (!ctx || !snapshot || snapshot.width <= 0 || snapshot.height <= 0) return;

  const { width, height } = snapshot;
  const rgba = rasterizeField(snapshot, overlay);

  // Draw rasterized grid onto an offscreen canvas and scale smoothly to the stage canvas.
  const off = typeof OffscreenCanvas !== "undefined"
    ? new OffscreenCanvas(width, height)
    : Object.assign(document.createElement("canvas"), { width, height });
  const octx = off.getContext("2d");
  const img = octx.createImageData(width, height);
  img.data.set(rgba);
  octx.putImageData(img, 0, 0);

  ctx.imageSmoothingEnabled = true;
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  ctx.drawImage(off, 0, 0, canvas.width, canvas.height);

  if (arrows) {
    const segments = sampleFlowArrows(snapshot, canvas.width, canvas.height, 4);
    ctx.save();
    ctx.lineCap = "round";
    ctx.lineWidth = Math.max(1.25, canvas.width / 460);
    for (const a of segments) {
      const x1 = a.x - a.dx * 0.45;
      const y1 = a.y - a.dy * 0.45;
      const x2 = a.x + a.dx * 0.55;
      const y2 = a.y + a.dy * 0.55;
      ctx.strokeStyle = a.froude > 1.0 ? "rgba(255, 245, 200, 0.9)" : "rgba(255, 255, 255, 0.78)";
      ctx.beginPath();
      ctx.moveTo(x1, y1);
      ctx.lineTo(x2, y2);
      const angle = Math.atan2(a.dy, a.dx);
      const head = Math.max(3.5, Math.hypot(a.dx, a.dy) * 0.34);
      ctx.moveTo(x2, y2);
      ctx.lineTo(x2 - head * Math.cos(angle - 0.55), y2 - head * Math.sin(angle - 0.55));
      ctx.moveTo(x2, y2);
      ctx.lineTo(x2 - head * Math.cos(angle + 0.55), y2 - head * Math.sin(angle + 0.55));
      ctx.stroke();
    }
    ctx.restore();
  }

  // Compact bottom-left overlay legend pill.
  ctx.save();
  const pad = 10;
  const barW = 136;
  const barH = 10;
  const boxW = barW + 20;
  const boxH = 38;
  const bx = pad;
  const by = canvas.height - boxH - pad;
  ctx.fillStyle = "rgba(18, 22, 30, 0.72)";
  ctx.beginPath();
  ctx.roundRect(bx, by, boxW, boxH, 6);
  ctx.fill();

  const grad = ctx.createLinearGradient(bx + 10, 0, bx + 10 + barW, 0);
  if (overlay === "froude") {
    grad.addColorStop(0.0, "#1c60b6");
    grad.addColorStop(0.45, "#40c4d6");
    grad.addColorStop(0.6, "#f6c42a");
    grad.addColorStop(1.0, "#d6382a");
  } else {
    grad.addColorStop(0.0, "#6ccada");
    grad.addColorStop(1.0, "#124a94");
  }
  ctx.fillStyle = grad;
  ctx.fillRect(bx + 10, by + 8, barW, barH);

  ctx.fillStyle = "#f4f6fa";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textBaseline = "top";
  if (overlay === "froude") {
    ctx.fillText("Fr 0", bx + 10, by + 21);
    ctx.fillText("1.0", bx + 78, by + 21);
    ctx.fillText("2.5+", bx + 124, by + 21);
  } else {
    ctx.fillText("Shallow", bx + 10, by + 21);
    ctx.fillText("Deep (2.5m+)", bx + 84, by + 21);
  }
  ctx.restore();
}
