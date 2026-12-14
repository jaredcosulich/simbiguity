// 2D canvas renderer for simbiguity-lightning: night storm, rolling-sphere rod, η sweep, and Lichtenberg wood.

import { drawLightningSegments } from "./render-bolt.js";
import { drawRollingSphereOverlay, drawVillageStructures } from "./render-structures.js";

/** Maps world coordinates (metres, +Y up) into canvas pixel coordinates. */
export function worldToCanvas(wx, wy, worldW, worldH, cw, ch, pad) {
  const innerW = cw - pad.left - pad.right;
  const innerH = ch - pad.top - pad.bottom;
  const sx = innerW / Math.max(worldW, 1e-6);
  const sy = innerH / Math.max(worldH, 1e-6);
  const scale = Math.min(sx, sy);
  const ox = pad.left + (innerW - worldW * scale) * 0.5;
  const oy = pad.top + (innerH - worldH * scale) * 0.5;
  return {
    x: ox + wx * scale,
    y: oy + (worldH - wy) * scale,
    scale,
    ox,
    oy,
  };
}

function drawPotentialOverlay(ctx, snap, map, cw, ch, alpha) {
  const { width, height, cellSize, potentials } = snap;
  if (!potentials || potentials.length === 0) return;
  const off = document.createElement("canvas");
  off.width = width;
  off.height = height;
  const octx = off.getContext("2d");
  const img = octx.createImageData(width, height);
  const data = img.data;

  for (let y = 0; y < height; y++) {
    const destY = height - 1 - y;
    for (let x = 0; x < width; x++) {
      const phi = Math.max(0, Math.min(1, potentials[y * width + x]));
      // Deep indigo (φ=0 discharge) → electric cyan → warm amber (φ=1 ground)
      const r = Math.round(20 + 225 * Math.pow(phi, 1.4));
      const g = Math.round(35 + 170 * Math.sin(phi * Math.PI * 0.85));
      const b = Math.round(95 + 150 * (1 - phi));
      const p = (destY * width + x) * 4;
      data[p] = r;
      data[p + 1] = g;
      data[p + 2] = b;
      data[p + 3] = Math.round(alpha * 255);
    }
  }
  octx.putImageData(img, 0, 0);

  const topLeft = map(0, (height - 1) * cellSize);
  const botRight = map((width - 1) * cellSize, 0);
  ctx.save();
  ctx.imageSmoothingEnabled = true;
  ctx.drawImage(off, topLeft.x, topLeft.y, botRight.x - topLeft.x, botRight.y - topLeft.y);
  ctx.restore();
}

function drawWoodBackground(ctx, cw, ch) {
  const grad = ctx.createLinearGradient(0, 0, cw, ch);
  grad.addColorStop(0, "#b98a5a");
  grad.addColorStop(0.5, "#a87948");
  grad.addColorStop(1, "#926538");
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, cw, ch);

  // Subtle horizontal oak wood grain lines
  ctx.save();
  ctx.strokeStyle = "rgba(68, 39, 14, 0.14)";
  ctx.lineWidth = 1.4;
  for (let i = 0; i < 42; i++) {
    const yBase = (i / 42) * ch;
    ctx.beginPath();
    for (let x = 0; x <= cw; x += 24) {
      const wave = Math.sin(x * 0.012 + i * 0.7) * 5 + Math.cos(x * 0.005 - i * 0.3) * 3;
      if (x === 0) ctx.moveTo(x, yBase + wave);
      else ctx.lineTo(x, yBase + wave);
    }
    ctx.stroke();
  }
  ctx.restore();
}

function drawNightSky(ctx, cw, ch, flashBoost) {
  const grad = ctx.createLinearGradient(0, 0, 0, ch);
  grad.addColorStop(0, flashBoost > 0 ? "#182442" : "#0b1121");
  grad.addColorStop(0.65, flashBoost > 0 ? "#24355a" : "#152038");
  grad.addColorStop(1, "#1b2436");
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, cw, ch);

  // Storm cloud bank at the top
  ctx.save();
  ctx.fillStyle = "rgba(18, 26, 44, 0.92)";
  for (let i = 0; i < 9; i++) {
    const cx = (i / 8) * cw;
    const r = 46 + (i % 3) * 16;
    ctx.beginPath();
    ctx.arc(cx, 18 + (i % 2) * 10, r, 0, Math.PI * 2);
    ctx.fill();
  }
  ctx.restore();
}

/** Renders the active lightning snapshot onto a 2D `<canvas>`. */
export function renderLightningCanvas(canvas, snap, options) {
  const ctx = canvas.getContext("2d");
  if (!ctx || !snap) return;
  const cw = canvas.width;
  const ch = canvas.height;
  const scene = options.scene || "storm";

  const worldW = (snap.width - 1) * snap.cellSize;
  const worldH = (snap.height - 1) * snap.cellSize;
  const pad =
    scene === "lichtenberg"
      ? { left: 26, right: 26, top: 22, bottom: 22 }
      : { left: 16, right: 16, top: 18, bottom: 26 };

  const map = (wx, wy) => worldToCanvas(wx, wy, worldW, worldH, cw, ch, pad);

  if (scene === "lichtenberg") {
    drawWoodBackground(ctx, cw, ch);
    if (options.showField) {
      drawPotentialOverlay(ctx, snap, map, cw, ch, 0.45);
    }
    // Outer copper ring & central nail electrode
    const center = map(worldW * 0.5, worldH * 0.5);
    const ringR = worldW * 0.48 * center.scale;
    ctx.save();
    ctx.strokeStyle = "rgba(196, 118, 62, 0.85)";
    ctx.lineWidth = 4;
    ctx.beginPath();
    ctx.arc(center.x, center.y, ringR, 0, Math.PI * 2);
    ctx.stroke();
    ctx.restore();

    drawLightningSegments(ctx, snap, map, scene);

    ctx.save();
    ctx.fillStyle = "#d9d4ce";
    ctx.strokeStyle = "#3a291c";
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.arc(center.x, center.y, 5.5, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
    ctx.restore();
  } else {
    drawNightSky(ctx, cw, ch, snap.readouts.contacted ? 1 : 0);
    if (options.showField) {
      drawPotentialOverlay(ctx, snap, map, cw, ch, 0.52);
    }
    if (options.showSphere && (scene === "rod" || scene === "storm")) {
      drawRollingSphereOverlay(ctx, snap, map, snap.readouts.sphereRadius, scene);
    }
    if (scene === "storm" || scene === "rod") {
      drawVillageStructures(ctx, snap, map, scene);
    } else {
      const g0 = map(0, 0);
      ctx.fillStyle = "#121a28";
      ctx.fillRect(0, g0.y, cw, ch - g0.y);
      ctx.strokeStyle = "rgba(140, 175, 225, 0.35)";
      ctx.beginPath();
      ctx.moveTo(0, g0.y);
      ctx.lineTo(cw, g0.y);
      ctx.stroke();
    }
    drawLightningSegments(ctx, snap, map, scene);
  }
}
