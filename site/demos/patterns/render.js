import { GS_LANDMARKS, MAP_BOUNDS, normalizeField, samplePalette } from "./config.js";

export function drawGridToCanvas(canvas, field, w, h, paletteName, isGrayScott) {
  const ctx = canvas.getContext("2d");
  if (!ctx || w <= 0 || h <= 0) return;
  const off = document.createElement("canvas");
  off.width = w;
  off.height = h;
  const octx = off.getContext("2d");
  const img = octx.createImageData(w, h);
  const norm = normalizeField(field, isGrayScott);

  for (let i = 0; i < w * h; i++) {
    const t = norm.flat ? norm.flatLevel : (field[i] - norm.lo) * norm.invSpan;
    const [r, g, b] = samplePalette(paletteName, t);
    const p = i * 4;
    img.data[p] = r;
    img.data[p + 1] = g;
    img.data[p + 2] = b;
    img.data[p + 3] = 255;
  }
  octx.putImageData(img, 0, 0);
  ctx.imageSmoothingEnabled = true;
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  ctx.drawImage(off, 0, 0, canvas.width, canvas.height);
}

export function sampleBilinearTail(field, tw, th, u, vFrac) {
  const gx = Math.max(0, Math.min(tw - 1, u * (tw - 1)));
  const x0 = Math.floor(gx);
  const x1 = Math.min(tw - 1, x0 + 1);
  const fx = gx - x0;

  let gy = vFrac * th - 0.5;
  gy = ((gy % th) + th) % th;
  const y0 = Math.floor(gy) % th;
  const y1 = (y0 + 1) % th;
  const fy = gy - Math.floor(gy);

  const v00 = field[y0 * tw + x0];
  const v10 = field[y0 * tw + x1];
  const v01 = field[y1 * tw + x0];
  const v11 = field[y1 * tw + x1];
  const top = v00 + (v10 - v00) * fx;
  const bot = v01 + (v11 - v01) * fx;
  return top + (bot - top) * fy;
}

export function drawTailStrip(canvas, field, tw, th, paletteName, isGrayScott) {
  const ctx = canvas.getContext("2d");
  if (!ctx || tw <= 0 || th <= 0) return;
  const cw = canvas.width;
  const ch = canvas.height;
  ctx.fillStyle = "#f3efe6";
  ctx.fillRect(0, 0, cw, ch);

  const norm = normalizeField(field, isGrayScott);
  const img = ctx.createImageData(cw, ch);
  const data = img.data;

  for (let i = 0; i < cw * ch; i++) {
    const p = i * 4;
    data[p] = 243;
    data[p + 1] = 239;
    data[p + 2] = 230;
    data[p + 3] = 255;
  }

  const padX = 16;
  const usableW = cw - padX * 2;
  const midY = ch * 0.54;
  const rBase = ch * 0.36;
  const rTip = ch * 0.11;

  for (let px = padX; px < cw - padX; px++) {
    const u = (px - padX) / usableW;
    const rad = rBase + (rTip - rBase) * u;
    const yStart = Math.max(0, Math.floor(midY - rad));
    const yEnd = Math.min(ch - 1, Math.ceil(midY + rad));
    for (let py = yStart; py <= yEnd; py++) {
      const ny = (py - midY) / rad;
      if (Math.abs(ny) > 1.0) continue;
      const theta = Math.asin(ny);
      const vFrac = (theta / (2 * Math.PI) + 0.5 + 1.0) % 1.0;
      const val = sampleBilinearTail(field, tw, th, u, vFrac);
      const t = norm.flat ? norm.flatLevel : (val - norm.lo) * norm.invSpan;
      const [r, g, b] = samplePalette(paletteName, t);
      const nz = Math.sqrt(Math.max(0, 1 - ny * ny));
      const light = 0.58 + 0.42 * (0.85 * nz - 0.35 * ny);
      const p = (py * cw + px) * 4;
      data[p] = Math.min(255, Math.round(r * light));
      data[p + 1] = Math.min(255, Math.round(g * light));
      data[p + 2] = Math.min(255, Math.round(b * light));
      data[p + 3] = 255;
    }
  }
  ctx.putImageData(img, 0, 0);

  ctx.fillStyle = "#5b6170";
  ctx.font = "11px system-ui, sans-serif";
  ctx.fillText("Wide tail base (spots)", padX, 13);
  ctx.textAlign = "right";
  ctx.fillText("Narrow tail tip (rings)", cw - padX, 13);
  ctx.textAlign = "left";
}

export function tailSpine(u) {
  // Smooth S-curve extending from rump (244, 116) to raised tip (356, 78)
  const x = 244 + 112 * u;
  const y = 116 + 34 * Math.sin(u * Math.PI * 1.15) - 38 * u * u;
  return { x, y };
}

export function drawAnimalSilhouette(canvas, bodyCanvas, tailField, tw, th, paletteName, isGrayScott) {
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const cw = canvas.width;
  const ch = canvas.height;
  ctx.clearRect(0, 0, cw, ch);
  ctx.fillStyle = "#f3efe6";
  ctx.fillRect(0, 0, cw, ch);

  // Subtle ground shadow
  ctx.fillStyle = "rgba(27, 31, 39, 0.08)";
  ctx.beginPath();
  ctx.ellipse(cw * 0.46, ch * 0.87, cw * 0.34, 10, 0, 0, Math.PI * 2);
  ctx.fill();

  // Draw body silhouette clipped to a stylized walking big cat, filled with live body coat texture.
  ctx.save();
  ctx.beginPath();
  ctx.moveTo(64, 92);
  ctx.quadraticCurveTo(52, 82, 58, 72);
  ctx.quadraticCurveTo(70, 74, 78, 82);
  ctx.quadraticCurveTo(96, 82, 114, 96);
  ctx.quadraticCurveTo(168, 88, 224, 98);
  ctx.quadraticCurveTo(246, 102, 250, 126);
  ctx.lineTo(246, 206);
  ctx.quadraticCurveTo(244, 240, 232, 242);
  ctx.lineTo(216, 242);
  ctx.quadraticCurveTo(212, 212, 214, 174);
  ctx.quadraticCurveTo(168, 178, 126, 172);
  ctx.lineTo(120, 242);
  ctx.lineTo(104, 242);
  ctx.quadraticCurveTo(96, 204, 98, 166);
  ctx.quadraticCurveTo(78, 152, 70, 128);
  ctx.quadraticCurveTo(46, 124, 44, 110);
  ctx.quadraticCurveTo(44, 98, 64, 92);
  ctx.closePath();

  ctx.save();
  ctx.clip();
  ctx.drawImage(bodyCanvas, 34, 62, 230, 195);
  const grad = ctx.createLinearGradient(0, 82, 0, 242);
  grad.addColorStop(0, "rgba(255,255,255,0.16)");
  grad.addColorStop(0.55, "rgba(0,0,0,0.0)");
  grad.addColorStop(1, "rgba(20,14,8,0.22)");
  ctx.fillStyle = grad;
  ctx.fillRect(34, 62, 230, 195);
  ctx.restore();

  ctx.strokeStyle = "rgba(27, 31, 39, 0.45)";
  ctx.lineWidth = 1.5;
  ctx.stroke();
  ctx.restore();

  // Draw the curving tapering tail directly from the tapering-cylinder simulation.
  const norm = normalizeField(tailField, isGrayScott);
  const segs = Math.max(48, tw);
  for (let i = 0; i < segs - 1; i++) {
    const u0 = i / (segs - 1);
    const u1 = (i + 1) / (segs - 1);
    const p0 = tailSpine(u0);
    const p1 = tailSpine(u1);
    const dx = p1.x - p0.x;
    const dy = p1.y - p0.y;
    const len = Math.hypot(dx, dy) || 1;
    const nx = -dy / len;
    const ny = dx / len;
    const r0 = 15.0 * (1 - 0.68 * u0);
    const r1 = 15.0 * (1 - 0.68 * u1);
    const um = 0.5 * (u0 + u1);
    const bands = 12;
    for (let b = 0; b < bands; b++) {
      const f0 = -1 + (2 * b) / bands;
      const f1 = -1 + (2 * (b + 1)) / bands;
      const fm = 0.5 * (f0 + f1);
      const theta = Math.asin(Math.max(-0.99, Math.min(0.99, fm)));
      const vFrac = (theta / (2 * Math.PI) + 0.5 + 1.0) % 1.0;
      const val = sampleBilinearTail(tailField, tw, th, um, vFrac);
      const t = norm.flat ? norm.flatLevel : (val - norm.lo) * norm.invSpan;
      const [cr, cg, cb] = samplePalette(paletteName, t);
      const nz = Math.sqrt(Math.max(0, 1 - fm * fm));
      const shade = 0.58 + 0.42 * (0.85 * nz - 0.32 * fm);
      ctx.fillStyle = `rgb(${Math.min(255, Math.round(cr * shade))},${Math.min(255, Math.round(cg * shade))},${Math.min(255, Math.round(cb * shade))})`;
      ctx.beginPath();
      ctx.moveTo(p0.x + nx * r0 * f0, p0.y + ny * r0 * f0);
      ctx.lineTo(p1.x + nx * r1 * f0, p1.y + ny * r1 * f0);
      ctx.lineTo(p1.x + nx * r1 * f1, p1.y + ny * r1 * f1);
      ctx.lineTo(p0.x + nx * r0 * f1, p0.y + ny * r0 * f1);
      ctx.closePath();
      ctx.fill();
    }
  }

  ctx.fillStyle = "#5b6170";
  ctx.font = "11px system-ui, sans-serif";
  ctx.fillText("Body (wide 2D)", 118, 70);
  ctx.fillText("Tail (tapering cylinder)", 256, 198);
}

export function drawDispersion(canvas, dispersion, count, readouts) {
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const cw = canvas.width;
  const ch = canvas.height;
  ctx.clearRect(0, 0, cw, ch);
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, cw, ch);

  const padL = 44;
  const padR = 16;
  const padT = 18;
  const padB = 30;
  const plotW = cw - padL - padR;
  const plotH = ch - padT - padB;

  if (count < 2) return;
  const kMaxAxis = dispersion[(count - 1) * 2] || 1.5;
  let yMin = -0.35;
  let yMax = 0.25;
  for (let i = 0; i < count; i++) {
    const lam = dispersion[i * 2 + 1];
    if (lam > yMax) yMax = lam * 1.25;
    if (lam < yMin) yMin = Math.max(-1.2, lam * 1.1);
  }
  const toX = (k) => padL + (k / kMaxAxis) * plotW;
  const toY = (lam) => padT + ((yMax - lam) / (yMax - yMin)) * plotH;

  const zeroY = toY(0);
  if (readouts.turingUnstable && readouts.kMax > readouts.kMin) {
    const x1 = toX(readouts.kMin);
    const x2 = toX(readouts.kMax);
    ctx.fillStyle = "rgba(19, 115, 51, 0.13)";
    ctx.fillRect(x1, padT, x2 - x1, zeroY - padT);
  }

  ctx.strokeStyle = "rgba(27, 31, 39, 0.35)";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(padL, zeroY);
  ctx.lineTo(cw - padR, zeroY);
  ctx.stroke();

  ctx.strokeStyle = "rgba(27, 31, 39, 0.25)";
  ctx.beginPath();
  ctx.moveTo(padL, padT);
  ctx.lineTo(padL, ch - padB);
  ctx.lineTo(cw - padR, ch - padB);
  ctx.stroke();

  if (readouts.tailTipCutoffK > 0 && readouts.tailTipCutoffK <= kMaxAxis) {
    const tx = toX(readouts.tailTipCutoffK);
    ctx.save();
    ctx.setLineDash([4, 3]);
    ctx.strokeStyle = "#9a5b13";
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.moveTo(tx, padT);
    ctx.lineTo(tx, ch - padB);
    ctx.stroke();
    ctx.restore();
    ctx.fillStyle = "#9a5b13";
    ctx.font = "10.5px system-ui, sans-serif";
    ctx.textAlign = tx > cw - 85 ? "right" : "left";
    ctx.fillText("tail tip kθ", tx + (tx > cw - 85 ? -4 : 4), padT + 12);
    ctx.textAlign = "left";
  }

  ctx.strokeStyle = readouts.turingUnstable ? "#137333" : "#b42318";
  ctx.lineWidth = 2.2;
  ctx.beginPath();
  for (let i = 0; i < count; i++) {
    const k = dispersion[i * 2];
    const lam = Math.max(yMin, Math.min(yMax, dispersion[i * 2 + 1]));
    const x = toX(k);
    const y = toY(lam);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.stroke();

  if (readouts.turingUnstable && readouts.kPeak > 0) {
    const px = toX(readouts.kPeak);
    const py = toY(readouts.maxGrowthRate);
    ctx.fillStyle = "#137333";
    ctx.beginPath();
    ctx.arc(px, py, 4, 0, Math.PI * 2);
    ctx.fill();
    ctx.font = "10.5px system-ui, sans-serif";
    ctx.fillText(`k*=${readouts.kPeak.toFixed(2)}`, px + 6, Math.max(padT + 12, py - 4));
  }

  ctx.fillStyle = "#5b6170";
  ctx.font = "11px system-ui, sans-serif";
  ctx.fillText("Re(λ)", 6, padT + 10);
  ctx.fillText("0", 28, zeroY + 4);
  ctx.textAlign = "center";
  ctx.fillText("Wavenumber k (rad / unit length)", padL + plotW * 0.5, ch - 8);
  ctx.textAlign = "left";
}

export function drawGrayScottMap(canvas, activeFeed, activeKill, isGrayScott) {
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const cw = canvas.width;
  const ch = canvas.height;
  ctx.clearRect(0, 0, cw, ch);

  const { kMin, kMax, fMin, fMax, padL, padR, padT, padB } = MAP_BOUNDS;
  const plotW = cw - padL - padR;
  const plotH = ch - padT - padB;

  ctx.fillStyle = "#161a24";
  ctx.fillRect(0, 0, cw, ch);

  const toX = (k) => padL + ((k - kMin) / (kMax - kMin)) * plotW;
  const toY = (f) => padT + ((fMax - f) / (fMax - fMin)) * plotH;

  ctx.beginPath();
  for (let i = 0; i <= 80; i++) {
    const f = fMin + (fMax - fMin) * (i / 80);
    const kUpper = Math.min(kMax, 0.5 * Math.sqrt(f) - f);
    const x = toX(kUpper);
    const y = toY(f);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  for (let i = 80; i >= 0; i--) {
    const f = fMin + (fMax - fMin) * (i / 80);
    const kLower = Math.max(kMin, 0.5 * Math.sqrt(f) - f - 0.011);
    ctx.lineTo(toX(kLower), toY(f));
  }
  ctx.closePath();
  ctx.fillStyle = "rgba(88, 213, 211, 0.16)";
  ctx.fill();

  ctx.strokeStyle = "rgba(255, 255, 255, 0.35)";
  ctx.lineWidth = 1.2;
  ctx.beginPath();
  for (let i = 0; i <= 80; i++) {
    const f = fMin + (fMax - fMin) * (i / 80);
    const kBound = 0.5 * Math.sqrt(f) - f;
    const x = toX(kBound);
    const y = toY(f);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.stroke();

  ctx.font = "11px system-ui, sans-serif";
  for (const lm of GS_LANDMARKS) {
    const lx = toX(lm.kill);
    const ly = toY(lm.feed);
    ctx.fillStyle = lm.color;
    ctx.beginPath();
    ctx.arc(lx, ly, 4, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillText(lm.name, lx + 7, ly + 4);
  }

  if (isGrayScott && activeFeed > 0 && activeKill > 0) {
    const ax = toX(activeKill);
    const ay = toY(activeFeed);
    ctx.strokeStyle = "#ffffff";
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.arc(ax, ay, 7, 0, Math.PI * 2);
    ctx.stroke();
  }

  ctx.strokeStyle = "rgba(255, 255, 255, 0.25)";
  ctx.beginPath();
  ctx.moveTo(padL, padT);
  ctx.lineTo(padL, ch - padB);
  ctx.lineTo(cw - padR, ch - padB);
  ctx.stroke();

  ctx.fillStyle = "#b8c0d4";
  ctx.font = "11px system-ui, sans-serif";
  ctx.fillText("Feed F", 4, padT + 10);
  ctx.textAlign = "center";
  ctx.fillText("Kill rate k", padL + plotW * 0.5, ch - 8);
  ctx.textAlign = "left";
}
