// Two Metronomes (Adler) canvas renderers: coupled metronomes + φ(t) chart.

import { setupCanvas } from "./canvas-utils.js";

/** Draws two wooden-body metronomes and a central phase-difference dial. */
export function drawMetronomes(canvas, snap, antiPhase) {
  const { ctx, w, h } = setupCanvas(canvas);
  ctx.fillStyle = "#f9f7f1";
  ctx.fillRect(0, 0, w, h);

  // Shared wooden coupling beam at the base (Huygens's board)
  const beamY = h - 38;
  ctx.fillStyle = "#b08968";
  ctx.strokeStyle = "#7f5539";
  ctx.lineWidth = 1.5;
  ctx.fillRect(28, beamY, w - 56, 12);
  ctx.strokeRect(28, beamY, w - 56, 12);

  const drawOne = (cx, theta, label, color) => {
    const baseW = 76;
    const topW = 28;
    const bodyH = 112;
    const topY = beamY - bodyH;

    // Pyramid cabinet
    ctx.fillStyle = "#e6ccb2";
    ctx.strokeStyle = "#7f5539";
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.moveTo(cx - baseW * 0.5, beamY);
    ctx.lineTo(cx - topW * 0.5, topY);
    ctx.lineTo(cx + topW * 0.5, topY);
    ctx.lineTo(cx + baseW * 0.5, beamY);
    ctx.closePath();
    ctx.fill();
    ctx.stroke();

    // Brass pendulum arm swinging with sin(theta)
    const pivotY = beamY - 18;
    const swing = Math.sin(theta) * 0.62;
    const armLen = 128;
    const tipX = cx + Math.sin(swing) * armLen;
    const tipY = pivotY - Math.cos(swing) * armLen;

    ctx.strokeStyle = color;
    ctx.lineWidth = 3.2;
    ctx.beginPath();
    ctx.moveTo(cx, pivotY);
    ctx.lineTo(tipX, tipY);
    ctx.stroke();

    // Sliding bob
    const bobX = cx + Math.sin(swing) * (armLen * 0.72);
    const bobY = pivotY - Math.cos(swing) * (armLen * 0.72);
    ctx.fillStyle = color;
    ctx.beginPath();
    ctx.arc(bobX, bobY, 7.5, 0, Math.PI * 2);
    ctx.fill();

    // Pivot pin
    ctx.fillStyle = "#1b1f27";
    ctx.beginPath();
    ctx.arc(cx, pivotY, 4, 0, Math.PI * 2);
    ctx.fill();

    ctx.fillStyle = "#1b1f27";
    ctx.font = "600 12px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(label, cx, beamY + 28);
  };

  drawOne(w * 0.24, snap.theta1, "Metronome 1 (θ₁)", "#1d4ed8");
  drawOne(w * 0.76, snap.theta2, "Metronome 2 (θ₂)", "#b45309");

  // Central phase-difference dial φ = θ₁ − θ₂
  const dialX = w * 0.5;
  const dialY = h * 0.42;
  const dialR = Math.min(48, w * 0.11);

  ctx.fillStyle = "#ffffff";
  ctx.strokeStyle = "#cbd5e1";
  ctx.lineWidth = 1.5;
  ctx.beginPath();
  ctx.arc(dialX, dialY, dialR, 0, Math.PI * 2);
  ctx.fill();
  ctx.stroke();

  // Reference target φ*
  if (snap.lockedPhase !== null) {
    const tx = dialX + Math.cos(snap.lockedPhase) * (dialR - 3);
    const ty = dialY - Math.sin(snap.lockedPhase) * (dialR - 3);
    ctx.strokeStyle = "#0f766e";
    ctx.lineWidth = 1.8;
    ctx.setLineDash([4, 3]);
    ctx.beginPath();
    ctx.moveTo(dialX, dialY);
    ctx.lineTo(tx, ty);
    ctx.stroke();
    ctx.setLineDash([]);
  }

  // Live φ hand
  const px = dialX + Math.cos(snap.phi) * (dialR - 6);
  const py = dialY - Math.sin(snap.phi) * (dialR - 6);
  ctx.strokeStyle = "#6d28d9";
  ctx.lineWidth = 2.6;
  ctx.beginPath();
  ctx.moveTo(dialX, dialY);
  ctx.lineTo(px, py);
  ctx.stroke();

  ctx.fillStyle = "#1b1f27";
  ctx.font = "600 11px ui-monospace, SFMono-Regular, monospace";
  ctx.textAlign = "center";
  const deg = (snap.phi * 180) / Math.PI;
  ctx.fillText(`φ = ${deg.toFixed(1)}°`, dialX, dialY + dialR + 18);
  ctx.fillStyle = "#5b6170";
  ctx.font = "10.5px system-ui, sans-serif";
  ctx.fillText(antiPhase ? "anti-phase beam (−K)" : "in-phase beam (+K)", dialX, dialY - dialR - 10);
}

/** Draws the phase-difference trajectory φ(t) in degrees over time. */
export function drawPairChart(canvas, snap) {
  const { ctx, w, h } = setupCanvas(canvas);
  ctx.fillStyle = "#fbfaf7";
  ctx.fillRect(0, 0, w, h);

  const pad = { l: 48, r: 16, t: 18, b: 30 };
  const pw = w - pad.l - pad.r;
  const ph = h - pad.t - pad.b;

  const yOf = (rad) => pad.t + ph * (0.5 - rad / (2 * Math.PI));

  ctx.strokeStyle = "#e7e5dd";
  ctx.lineWidth = 1;
  ctx.fillStyle = "#5b6170";
  ctx.font = "11px ui-monospace, SFMono-Regular, monospace";
  ctx.textAlign = "right";
  for (const deg of [-180, -90, 0, 90, 180]) {
    const y = yOf((deg * Math.PI) / 180);
    ctx.beginPath();
    ctx.moveTo(pad.l, y);
    ctx.lineTo(pad.l + pw, y);
    ctx.stroke();
    ctx.fillText(`${deg}°`, pad.l - 6, y + 3.5);
  }

  if (snap.lockedPhase !== null) {
    const yStar = yOf(snap.lockedPhase);
    ctx.strokeStyle = "#0f766e";
    ctx.lineWidth = 1.6;
    ctx.setLineDash([6, 4]);
    ctx.beginPath();
    ctx.moveTo(pad.l, yStar);
    ctx.lineTo(pad.l + pw, yStar);
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.fillStyle = "#0f766e";
    ctx.textAlign = "right";
    const deg = (snap.lockedPhase * 180) / Math.PI;
    ctx.fillText(`φ* = ${deg.toFixed(1)}°`, pad.l + pw - 4, Math.max(pad.t + 12, yStar - 5));
  }

  const hist = snap.history || [];
  if (hist.length > 1) {
    const t0 = hist[0].t;
    const t1 = Math.max(t0 + 1e-6, hist[hist.length - 1].t);
    ctx.strokeStyle = "#6d28d9";
    ctx.lineWidth = 2.2;
    ctx.beginPath();
    let prevPhi = hist[0].phi;
    for (let i = 0; i < hist.length; i++) {
      const x = pad.l + ((hist[i].t - t0) / (t1 - t0)) * pw;
      const y = yOf(hist[i].phi);
      if (i === 0 || Math.abs(hist[i].phi - prevPhi) > Math.PI) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
      prevPhi = hist[i].phi;
    }
    ctx.stroke();

    ctx.fillStyle = "#5b6170";
    ctx.textAlign = "left";
    ctx.fillText(`${t0.toFixed(1)} s`, pad.l, h - 10);
    ctx.textAlign = "right";
    ctx.fillText(`${t1.toFixed(1)} s`, pad.l + pw, h - 10);
  }

  ctx.fillStyle = "#1b1f27";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText("Phase difference φ(t) = θ₁ − θ₂", pad.l + pw * 0.5, h - 10);
}
