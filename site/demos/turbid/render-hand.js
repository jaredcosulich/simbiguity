import { candleGlowBytes, fitCanvas, toneMapChannel } from "./draw-utils.js";

export function drawFingerCandle(canvas, data) {
  const { ctx, w, h } = fitCanvas(canvas);
  const thick = data.summary.thicknessMm;
  const slabW = Math.min(w * 0.42, Math.max(120, thick * 14));
  const slabX = Math.round((w - slabW) * 0.44);
  const slabY = 22;
  const slabH = h - 46;
  const sz = (z) => slabX + (z / thick) * slabW;
  const sy = (x) => slabY + slabH * 0.5 + (x / 16) * (slabH * 0.44);

  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#12131a";
  ctx.fillRect(0, 0, w, h);

  // Candle flame on the left
  const flameX = Math.round(slabX * 0.5);
  const flameY = slabY + slabH * 0.5;
  const glowGrad = ctx.createRadialGradient(flameX, flameY, 4, flameX, flameY, 54);
  glowGrad.addColorStop(0, "rgba(255, 240, 180, 0.95)");
  glowGrad.addColorStop(0.45, "rgba(251, 146, 60, 0.55)");
  glowGrad.addColorStop(1, "rgba(251, 146, 60, 0)");
  ctx.fillStyle = glowGrad;
  ctx.fillRect(0, slabY, slabX, slabH);
  ctx.fillStyle = "#fde68a";
  ctx.beginPath();
  ctx.ellipse(flameX, flameY, 9, 17, 0, 0, Math.PI * 2);
  ctx.fill();

  // Finger slab body
  const [trR, trG, trB] = data.summary.transmittanceRgb;
  const fingerGrad = ctx.createLinearGradient(slabX, 0, slabX + slabW, 0);
  fingerGrad.addColorStop(0, "#5c2720");
  fingerGrad.addColorStop(1, "#2a1214");
  ctx.fillStyle = fingerGrad;
  ctx.fillRect(slabX, slabY, slabW, slabH);
  ctx.strokeStyle = "rgba(255,210,190,0.45)";
  ctx.strokeRect(slabX, slabY, slabW, slabH);

  // Seeded RGB photon paths inside finger
  const colors = ["rgba(239, 68, 68, 0.55)", "rgba(34, 197, 94, 0.45)", "rgba(96, 165, 250, 0.65)"];
  ctx.save();
  ctx.beginPath();
  ctx.rect(slabX, slabY, slabW, slabH);
  ctx.clip();
  ctx.lineWidth = 1.15;
  for (let ch = 2; ch >= 0; ch--) {
    ctx.strokeStyle = colors[ch];
    for (const tr of data.channelTraces[ch]) {
      const pts = tr.points;
      if (pts.length < 4) continue;
      ctx.beginPath();
      ctx.moveTo(sz(pts[1]), sy(pts[0]));
      for (let i = 2; i < pts.length; i += 2) {
        ctx.lineTo(sz(pts[i + 1]), sy(pts[i]));
      }
      ctx.stroke();
    }
  }
  ctx.restore();

  // Transmitted red glow on the right side of the finger
  const outX = Math.round(slabX + slabW + (w - (slabX + slabW)) * 0.5);
  const [dispR, dispG, dispB] = candleGlowBytes(data.summary.candleGlowRgb);
  const outGrad = ctx.createRadialGradient(outX, flameY, 4, outX, flameY, 58);
  outGrad.addColorStop(0, `rgb(${dispR},${dispG},${dispB})`);
  outGrad.addColorStop(0.55, `rgba(${dispR},${Math.round(dispG * 0.6)},${Math.round(dispB * 0.4)},0.55)`);
  outGrad.addColorStop(1, "rgba(18,19,26,0)");
  ctx.fillStyle = outGrad;
  ctx.beginPath();
  ctx.arc(outX, flameY, 58, 0, Math.PI * 2);
  ctx.fill();

  ctx.fillStyle = "#e2e8f0";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText("Candle", flameX, h - 8);
  ctx.fillText(`Finger slab (${thick.toFixed(0)} mm)`, slabX + slabW / 2, h - 8);
  ctx.fillText(`R ${(trR * 100).toFixed(2)}% / B ${(trB * 100).toFixed(4)}%`, outX, h - 8);
  void trG;
}

export function drawMaterialsGlow(canvas, data) {
  const { ctx, w, h } = fitCanvas(canvas);
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#12131a";
  ctx.fillRect(0, 0, w, h);

  const mats = data.materials.slice(0, 3); // Milk, Marble, Skin
  const colW = w / mats.length;
  const cy = h * 0.46;
  const maxR = Math.min(colW * 0.42, h * 0.34);

  mats.forEach((mat, idx) => {
    const cx = colW * (idx + 0.5);
    const prof = mat.profile;
    const peak = Math.max(prof[0].rgb[0], prof[0].rgb[1], prof[0].rgb[2], 1e-6);

    // Draw concentric rings from outside in using diffusion RGB reflectance
    for (let b = prof.length - 1; b >= 0; b--) {
      const rPx = ((b + 1) / prof.length) * maxR;
      const rgb = prof[b].rgb;
      ctx.fillStyle = `rgb(${toneMapChannel(rgb[0], peak)},${toneMapChannel(rgb[1], peak)},${toneMapChannel(rgb[2], peak)})`;
      ctx.beginPath();
      ctx.arc(cx, cy, rPx, 0, Math.PI * 2);
      ctx.fill();
    }

    ctx.fillStyle = "#f8fafc";
    ctx.font = "bold 12px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(mat.name, cx, 18);
    ctx.fillStyle = "#cbd5e1";
    ctx.font = "11px system-ui, sans-serif";
    const [lr, lg, lb] = mat.meanFreePathMm;
    ctx.fillText(`ℓ_d R/G/B: ${lr.toFixed(1)} / ${lg.toFixed(1)} / ${lb.toFixed(1)} mm`, cx, h - 10);
  });
}
