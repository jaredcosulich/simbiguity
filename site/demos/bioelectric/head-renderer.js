/**
 * Head EEG/MEG diverging scalp topoplot renderer with 10-20 electrodes
 * and current dipole projection overlay.
 */

import {
  bilinearSampleGrid,
  divergingColor,
  drawArrow,
  drawColorbar,
  gridMaxAbs,
} from "./draw-utils.js";

function renderFieldPixels(ctx, w, h, cx, cy, radius, grid, gridRes, scale, isZero, palette) {
  const img = ctx.createImageData(w, h);
  const data = img.data;
  for (let py = 0; py < h; py++) {
    const v = (py - cy) / radius;
    for (let px = 0; px < w; px++) {
      const u = (px - cx) / radius;
      const val = bilinearSampleGrid(grid, gridRes, u, v);
      if (val === null) continue;

      const norm = isZero ? 0 : val / scale;
      const [r, g, b] = divergingColor(norm, palette);

      let shade = 1.0;
      if (!isZero) {
        const contourDist = Math.abs(((norm * 4) % 1 + 1) % 1 - 0.5);
        if (contourDist > 0.455) shade = 0.86;
      }

      const idx = (py * w + px) * 4;
      data[idx] = Math.round(r * shade);
      data[idx + 1] = Math.round(g * shade);
      data[idx + 2] = Math.round(b * shade);
      data[idx + 3] = 255;
    }
  }
  ctx.putImageData(img, 0, 0);
}

function drawHeadOutline(ctx, cx, cy, radius) {
  // Nose triangle at top
  ctx.beginPath();
  ctx.moveTo(cx - radius * 0.13, cy - radius * 0.99);
  ctx.lineTo(cx, cy - radius * 1.13);
  ctx.lineTo(cx + radius * 0.13, cy - radius * 0.99);
  ctx.closePath();
  ctx.fillStyle = "#f1f3f5";
  ctx.fill();
  ctx.strokeStyle = "#343a40";
  ctx.lineWidth = 2;
  ctx.stroke();

  // Left & right ears
  for (const side of [-1, 1]) {
    ctx.beginPath();
    ctx.ellipse(
      cx + side * radius * 1.04,
      cy,
      radius * 0.06,
      radius * 0.16,
      0,
      0,
      Math.PI * 2,
    );
    ctx.fillStyle = "#f1f3f5";
    ctx.fill();
    ctx.strokeStyle = "#343a40";
    ctx.lineWidth = 1.8;
    ctx.stroke();
  }

  // Head circle border
  ctx.beginPath();
  ctx.arc(cx, cy, radius, 0, Math.PI * 2);
  ctx.strokeStyle = "#212529";
  ctx.lineWidth = 2.2;
  ctx.stroke();
}

function drawElectrodesOverlay(ctx, cx, cy, radius, electrodes) {
  ctx.font = "600 10px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  for (const el of electrodes) {
    const ex = cx + el.u * radius;
    const ey = cy + el.v * radius;
    ctx.beginPath();
    ctx.arc(ex, ey, 3.2, 0, Math.PI * 2);
    ctx.fillStyle = "#111";
    ctx.fill();
    ctx.strokeStyle = "#fff";
    ctx.lineWidth = 1.2;
    ctx.stroke();
    ctx.fillStyle = "rgba(17,17,17,0.82)";
    ctx.fillText(el.name, ex, ey - 9);
  }
}

function drawDipoleMarker(ctx, cx, cy, radius, dipole) {
  const { posX, posZ, momX, momZ } = dipole;
  const rHead = 0.092;
  const px = cx + (posX / rHead) * radius * 0.86;
  const py = cy - (posZ / rHead) * radius * 0.86;
  const mHoriz = Math.hypot(momX, momZ);
  const arrowLen = 22;

  ctx.save();
  ctx.fillStyle = "#111";
  ctx.strokeStyle = "#fff";
  ctx.lineWidth = 3;
  ctx.beginPath();
  ctx.arc(px, py, 5.5, 0, Math.PI * 2);
  ctx.stroke();
  ctx.fill();

  if (mHoriz > 1e-12) {
    const ax = (momX / mHoriz) * arrowLen;
    const ay = (-momZ / mHoriz) * arrowLen;
    drawArrow(ctx, px, py, px + ax, py + ay, "#111", "#fff");
  } else {
    ctx.beginPath();
    ctx.arc(px, py, 9.5, 0, Math.PI * 2);
    ctx.strokeStyle = "#111";
    ctx.lineWidth = 2;
    ctx.stroke();
    ctx.beginPath();
    ctx.arc(px, py, 2.5, 0, Math.PI * 2);
    ctx.fillStyle = "#ffd43b";
    ctx.fill();
  }
  ctx.restore();
}

function drawZeroBanner(ctx, cx, cy, zeroBanner) {
  ctx.save();
  ctx.fillStyle = "rgba(33, 37, 41, 0.88)";
  const bw = 210;
  const bh = 36;
  ctx.beginPath();
  ctx.roundRect(cx - bw / 2, cy - bh / 2, bw, bh, 8);
  ctx.fill();
  ctx.fillStyle = "#fff";
  ctx.font = "700 13px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(zeroBanner, cx, cy);
  ctx.restore();
}

export function drawTopoplot(canvas, grid, gridRes, options) {
  const ctx = canvas.getContext("2d");
  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);

  const cx = w / 2;
  const cy = h / 2 + 6;
  const radius = Math.min(w, h) * 0.40;
  const maxAbs = gridMaxAbs(grid);
  const isZero = maxAbs < 1e-6;
  const scale = isZero ? 1 : maxAbs;

  renderFieldPixels(ctx, w, h, cx, cy, radius, grid, gridRes, scale, isZero, options.palette);
  drawHeadOutline(ctx, cx, cy, radius);
  if (options.electrodes) drawElectrodesOverlay(ctx, cx, cy, radius, options.electrodes);
  if (options.dipole) drawDipoleMarker(ctx, cx, cy, radius, options.dipole);
  if (isZero && options.zeroBanner) drawZeroBanner(ctx, cx, cy, options.zeroBanner);
  drawColorbar(ctx, cx, h - 22, radius * 1.4, options.palette, scale, options.unit, isZero);
}
