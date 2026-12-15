// 2D hillshaded terrain + fuel cover + glowing fireline + wind-vector renderer.

let offscreen = null;
let offCtx = null;
let imgData = null;

function ensureOffscreen(w, h) {
  if (!offscreen || offscreen.width !== w || offscreen.height !== h) {
    offscreen = document.createElement("canvas");
    offscreen.width = w;
    offscreen.height = h;
    offCtx = offscreen.getContext("2d");
    imgData = offCtx.createImageData(w, h);
  }
  return { offscreen, offCtx, imgData };
}

/** Returns the base `[r, g, b]` cover tint for a standard fuel model code. */
export function baseFuelColor(code) {
  if (code === 0) return [205, 192, 168]; // cleared mineral-earth firebreak
  if (code <= 3 || (code >= 101 && code <= 109)) return [188, 180, 108]; // dry grass
  if (code <= 7 || (code >= 121 && code <= 149)) return [114, 128, 72]; // chaparral / brush
  return [56, 88, 60]; // timber / conifer litter
}

function lerp(a, b, t) {
  return a + (b - a) * t;
}

/** Computes minimum and maximum elevation and whether terrain has > 2 m relief. */
export function elevationBounds(heights) {
  let hMin = Infinity;
  let hMax = -Infinity;
  for (let i = 0; i < heights.length; i++) {
    const h = heights[i];
    if (h < hMin) hMin = h;
    if (h > hMax) hMax = h;
  }
  return { hMin, hMax, hasRelief: hMax - hMin > 2.0 };
}

/** Rasterizes terrain hillshade, fuel cover, wet drops, active flames, and charred scars into RGBA bytes. */
export function paintGridPixels(px, snapshot, hasRelief) {
  const { width, height, cellSize, heights, fuel, burn, flame, arrival, moisture, readouts } =
    snapshot;
  const baselineMoisture = (readouts.deadMoisturePct || 6) / 100;
  const nowS = readouts.timeS || 0;
  const sunX = -0.62;
  const sunY = 0.68;
  const sunZ = -0.39;
  const inv2Dx = 1 / (2 * cellSize);

  for (let row = 0; row < height; row++) {
    const rPrev = row > 0 ? row - 1 : 0;
    const rNext = row + 1 < height ? row + 1 : height - 1;
    for (let col = 0; col < width; col++) {
      const cPrev = col > 0 ? col - 1 : 0;
      const cNext = col + 1 < width ? col + 1 : width - 1;
      const idx = row * width + col;

      let shade = 1.0;
      if (hasRelief) {
        const dhdx = (heights[row * width + cNext] - heights[row * width + cPrev]) * inv2Dx;
        const dhdz = (heights[rNext * width + col] - heights[rPrev * width + col]) * inv2Dx;
        const nx = -dhdx * 2.2;
        const ny = 1.0;
        const nz = -dhdz * 2.2;
        const invLen = 1 / Math.hypot(nx, ny, nz);
        const ndl = Math.max(0.2, (nx * sunX + ny * sunY + nz * sunZ) * invLen);
        shade = 0.62 + 0.56 * ndl;
      }

      let r;
      let g;
      let b;
      const st = burn[idx];
      if (st === 1) {
        const fl = Math.min(1, Math.max(0, flame[idx] / 3.2));
        if (fl < 0.45) {
          const t = fl / 0.45;
          r = lerp(225, 255, t);
          g = lerp(65, 148, t);
          b = lerp(18, 28, t);
        } else {
          const t = (fl - 0.45) / 0.55;
          r = 255;
          g = lerp(148, 248, t);
          b = lerp(28, 170, t);
        }
      } else if (st === 2) {
        const age = Math.max(0, nowS - arrival[idx]);
        const glow = Math.exp(-age / 28);
        r = lerp(34, 138, glow) * (0.75 + 0.25 * shade);
        g = lerp(31, 44, glow) * (0.75 + 0.25 * shade);
        b = lerp(29, 22, glow) * (0.75 + 0.25 * shade);
      } else {
        const [br, bg, bb] = baseFuelColor(fuel[idx]);
        let hsh = (Math.imul(col + 13, 374761393) ^ Math.imul(row + 29, 668265263)) >>> 0;
        hsh = Math.imul(hsh ^ (hsh >>> 13), 1274126177) >>> 0;
        const grain = ((hsh & 255) / 255 - 0.5) * 12;
        r = (br + grain) * shade;
        g = (bg + grain) * shade;
        b = (bb + grain) * shade;

        const excessM = moisture[idx] - baselineMoisture;
        if (excessM > 0.06 && fuel[idx] !== 0) {
          const wt = Math.min(0.68, excessM * 1.9);
          r = lerp(r, 64, wt);
          g = lerp(g, 130, wt);
          b = lerp(b, 184, wt);
        }

        if (hasRelief) {
          const band = Math.floor(heights[idx] / 10);
          const bandR = Math.floor(heights[row * width + cNext] / 10);
          const bandD = Math.floor(heights[rNext * width + col] / 10);
          if (band !== bandR || band !== bandD) {
            r *= 0.8;
            g *= 0.8;
            b *= 0.8;
          }
        }
      }

      const o = idx * 4;
      px[o] = Math.max(0, Math.min(255, r));
      px[o + 1] = Math.max(0, Math.min(255, g));
      px[o + 2] = Math.max(0, Math.min(255, b));
      px[o + 3] = 255;
    }
  }
}

function drawFlameBloom(ctx, snapshot, sx, sy) {
  const { width, height, burn, flame } = snapshot;
  ctx.save();
  ctx.globalCompositeOperation = "lighter";
  for (let row = 0; row < height; row++) {
    for (let col = 0; col < width; col++) {
      const idx = row * width + col;
      if (burn[idx] !== 1) continue;
      const cx = (col + 0.5) * sx;
      const cy = (row + 0.5) * sy;
      const radius = sx * (1.35 + Math.min(1.5, flame[idx] * 0.4));
      const grad = ctx.createRadialGradient(cx, cy, 0, cx, cy, radius);
      grad.addColorStop(0.0, "rgba(255, 225, 110, 0.36)");
      grad.addColorStop(0.45, "rgba(255, 115, 20, 0.18)");
      grad.addColorStop(1.0, "rgba(255, 50, 0, 0.0)");
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(cx, cy, radius, 0, Math.PI * 2);
      ctx.fill();
    }
  }
  ctx.restore();
}

function drawWindArrows(ctx, snapshot, cw, sx, sy) {
  const { width, height, windX, windZ } = snapshot;
  let maxW = 0;
  for (let i = 0; i < windX.length; i++) {
    const sp = Math.hypot(windX[i], windZ[i]);
    if (sp > maxW) maxW = sp;
  }
  if (maxW <= 0.15) return;

  ctx.save();
  ctx.strokeStyle = "rgba(255, 255, 255, 0.58)";
  ctx.fillStyle = "rgba(255, 255, 255, 0.68)";
  ctx.lineWidth = Math.max(1.2, cw / 540);
  for (let row = 4; row < height; row += 9) {
    for (let col = 5; col < width; col += 10) {
      const idx = row * width + col;
      const vx = windX[idx];
      const vz = windZ[idx];
      const sp = Math.hypot(vx, vz);
      if (sp < 0.1) continue;
      const x0 = (col + 0.5) * sx;
      const y0 = (row + 0.5) * sy;
      const len = Math.min(sx * 4.6, sx * (1.4 + (sp / Math.max(maxW, 1)) * 3.0));
      const ux = vx / sp;
      const uz = vz / sp;
      const x1 = x0 + ux * len;
      const y1 = y0 + uz * len;
      ctx.beginPath();
      ctx.moveTo(x0, y0);
      ctx.lineTo(x1, y1);
      ctx.stroke();

      const head = Math.max(3.5, sx * 0.72);
      ctx.beginPath();
      ctx.moveTo(x1, y1);
      ctx.lineTo(x1 - ux * head - uz * head * 0.55, y1 - uz * head + ux * head * 0.55);
      ctx.lineTo(x1 - ux * head + uz * head * 0.55, y1 - uz * head - ux * head * 0.55);
      ctx.closePath();
      ctx.fill();
    }
  }
  ctx.restore();
}

function drawPeakMarker(ctx, snapshot, cw, ch, sx, sy) {
  const { width, heights } = snapshot;
  let peakIdx = 0;
  for (let i = 1; i < heights.length; i++) {
    if (heights[i] > heights[peakIdx]) peakIdx = i;
  }
  const pCol = peakIdx % width;
  const pRow = Math.floor(peakIdx / width);
  const pxPos = Math.max(36, Math.min(cw - 36, (pCol + 0.5) * sx));
  const pyPos = Math.max(24, Math.min(ch - 38, (pRow + 0.5) * sy));
  ctx.save();
  ctx.font = `600 ${Math.round(Math.max(11, cw / 56))}px system-ui, sans-serif`;
  ctx.fillStyle = "rgba(20, 24, 28, 0.78)";
  ctx.fillRect(pxPos - 28, pyPos - 18, 56, 18);
  ctx.fillStyle = "#f4f1e8";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(`▲ ${Math.round(heights[peakIdx])}m`, pxPos, pyPos - 9);
  ctx.restore();
}

function drawScaleBar(ctx, cellSize, cw, ch, sx) {
  const barMeters = 100;
  const barPx = (barMeters / cellSize) * sx;
  const pad = Math.round(cw * 0.025);
  ctx.save();
  ctx.fillStyle = "rgba(18, 22, 26, 0.65)";
  ctx.fillRect(pad - 6, ch - pad - 24, barPx + 12, 26);
  ctx.fillStyle = "#f5f3ec";
  ctx.fillRect(pad, ch - pad - 8, barPx, 3);
  ctx.font = `600 ${Math.round(Math.max(10, cw / 60))}px system-ui, sans-serif`;
  ctx.textAlign = "left";
  ctx.textBaseline = "bottom";
  ctx.fillText(`${barMeters} m`, pad, ch - pad - 10);
  ctx.restore();
}

/** Renders the wildfire grid, hillshade, contours, wind arrows, and scale bar. */
export function renderWildfireCanvas(canvas, snapshot, options = {}) {
  const ctx = canvas.getContext("2d");
  if (!ctx || !snapshot || snapshot.width === 0 || snapshot.height === 0) return;

  const { width, height, cellSize, heights } = snapshot;
  const { offscreen: bufCanvas, offCtx: bctx, imgData: idata } = ensureOffscreen(width, height);
  const { hasRelief } = elevationBounds(heights);
  paintGridPixels(idata.data, snapshot, hasRelief);
  bctx.putImageData(idata, 0, 0);

  const cw = canvas.width;
  const ch = canvas.height;
  ctx.clearRect(0, 0, cw, ch);
  ctx.imageSmoothingEnabled = true;
  ctx.drawImage(bufCanvas, 0, 0, cw, ch);

  const sx = cw / width;
  const sy = ch / height;
  drawFlameBloom(ctx, snapshot, sx, sy);
  if (options.showWind !== false) drawWindArrows(ctx, snapshot, cw, sx, sy);
  if (hasRelief) drawPeakMarker(ctx, snapshot, cw, ch, sx, sy);
  drawScaleBar(ctx, cellSize, cw, ch, sx);
}
