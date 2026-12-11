// View 1: Equal-variance Gaussian Signal Detection Theory distributions & ROC curve.

import { setupCanvas } from "./canvas.js";

const byId = (id) => document.getElementById(id);

function shadeTail(ctx, pdf, threshold, key, fill, tx, ty, xMax) {
  ctx.fillStyle = fill;
  ctx.beginPath();
  let started = false;
  for (const pt of pdf) {
    if (pt.x >= threshold) {
      if (!started) {
        ctx.moveTo(tx(pt.x), ty(0));
        started = true;
      }
      ctx.lineTo(tx(pt.x), ty(pt[key]));
    }
  }
  if (started) {
    ctx.lineTo(tx(xMax), ty(0));
    ctx.closePath();
    ctx.fill();
  }
}

function strokePdfCurve(ctx, pdf, key, color, lineWidth, tx, ty) {
  ctx.strokeStyle = color;
  ctx.lineWidth = lineWidth;
  ctx.beginPath();
  pdf.forEach((pt, i) => {
    if (i === 0) ctx.moveTo(tx(pt.x), ty(pt[key]));
    else ctx.lineTo(tx(pt.x), ty(pt[key]));
  });
  ctx.stroke();
}

function drawCriterionLine(ctx, c, color, label, side, tx, ty, pad) {
  const cx = tx(c);
  ctx.save();
  ctx.strokeStyle = color;
  ctx.lineWidth = 2;
  ctx.setLineDash([5, 4]);
  ctx.beginPath();
  ctx.moveTo(cx, pad.t + 20);
  ctx.lineTo(cx, ty(0));
  ctx.stroke();
  ctx.restore();
  ctx.fillStyle = color;
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = side === "left" ? "right" : "left";
  ctx.fillText(label, cx + (side === "left" ? -6 : 6), pad.t + 32);
}

/** Draws noise and signal-plus-noise evidence PDFs with d' bracket and both criteria. */
export function drawSdtDistributions(res) {
  const { ctx, w, h } = setupCanvas(byId("sdt-dist-canvas"));
  const pad = { l: 42, r: 16, t: 18, b: 32 };
  const pw = w - pad.l - pad.r;
  const ph = h - pad.t - pad.b;

  const xMin = -4.5;
  const xMax = 4.5;
  const yMax = 0.49;
  const tx = (x) => pad.l + ((x - xMin) / (xMax - xMin)) * pw;
  const ty = (y) => pad.t + ph - (y / yMax) * ph;

  ctx.strokeStyle = "#e5e7eb";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(pad.l, ty(0));
  ctx.lineTo(pad.l + pw, ty(0));
  ctx.stroke();

  shadeTail(ctx, res.pdf, res.observerA.criterion, "signal", "rgba(15, 118, 110, 0.14)", tx, ty, xMax);
  shadeTail(ctx, res.pdf, res.observerB.criterion, "noise", "rgba(185, 28, 28, 0.12)", tx, ty, xMax);
  strokePdfCurve(ctx, res.pdf, "noise", "#64748b", 2, tx, ty);
  strokePdfCurve(ctx, res.pdf, "signal", "#1d4ed8", 2.4, tx, ty);

  const leftPeak = tx(-0.5 * res.dPrime);
  const rightPeak = tx(0.5 * res.dPrime);
  const bracketY = pad.t + 10;
  ctx.strokeStyle = "#1b1f27";
  ctx.lineWidth = 1.2;
  ctx.beginPath();
  ctx.moveTo(leftPeak, bracketY);
  ctx.lineTo(rightPeak, bracketY);
  ctx.moveTo(leftPeak, bracketY - 3);
  ctx.lineTo(leftPeak, bracketY + 3);
  ctx.moveTo(rightPeak, bracketY - 3);
  ctx.lineTo(rightPeak, bracketY + 3);
  ctx.stroke();
  ctx.fillStyle = "#1b1f27";
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText(`d′ = ${res.dPrime.toFixed(2)}`, 0.5 * (leftPeak + rightPeak), bracketY - 3);

  drawCriterionLine(ctx, res.observerA.criterion, "#0f766e", "Cautious A", "right", tx, ty, pad);
  drawCriterionLine(ctx, res.observerB.criterion, "#b91c1c", "Bold B", "left", tx, ty, pad);

  ctx.fillStyle = "#5b6170";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "center";
  for (let x = -4; x <= 4; x += 2) {
    ctx.fillText(String(x), tx(x), h - 12);
  }
  ctx.fillText("Internal evidence (z)", pad.l + pw / 2, h - 1);
}

/** Draws the iso-sensitivity ROC curve with cautious and bold observer operating points. */
export function drawSdtRoc(res) {
  const { ctx, w, h } = setupCanvas(byId("sdt-roc-canvas"));
  const pad = { l: 46, r: 22, t: 16, b: 34 };
  const size = Math.min(w - pad.l - pad.r, h - pad.t - pad.b);
  const ox = pad.l + Math.max(0, (w - pad.l - pad.r - size) * 0.5);
  const oy = pad.t;
  const tx = (fa) => ox + fa * size;
  const ty = (hit) => oy + (1 - hit) * size;

  ctx.strokeStyle = "#e5e7eb";
  ctx.lineWidth = 1;
  for (let g = 0; g <= 4; g++) {
    const v = g * 0.25;
    ctx.beginPath();
    ctx.moveTo(tx(v), oy);
    ctx.lineTo(tx(v), oy + size);
    ctx.moveTo(ox, ty(v));
    ctx.lineTo(ox + size, ty(v));
    ctx.stroke();
  }

  ctx.save();
  ctx.strokeStyle = "#94a3b8";
  ctx.setLineDash([4, 4]);
  ctx.beginPath();
  ctx.moveTo(tx(0), ty(0));
  ctx.lineTo(tx(1), ty(1));
  ctx.stroke();
  ctx.restore();

  ctx.fillStyle = "rgba(29, 78, 216, 0.08)";
  ctx.beginPath();
  ctx.moveTo(tx(0), ty(0));
  for (const pt of res.roc) ctx.lineTo(tx(pt.fa), ty(pt.hit));
  ctx.lineTo(tx(1), ty(0));
  ctx.closePath();
  ctx.fill();

  ctx.strokeStyle = "#1d4ed8";
  ctx.lineWidth = 2.5;
  ctx.beginPath();
  res.roc.forEach((pt, i) => {
    if (i === 0) ctx.moveTo(tx(pt.fa), ty(pt.hit));
    else ctx.lineTo(tx(pt.fa), ty(pt.hit));
  });
  ctx.stroke();

  const drawObs = (obs, color, label, dx, dy) => {
    const x = tx(obs.falseAlarmRate);
    const y = ty(obs.hitRate);
    ctx.fillStyle = color;
    ctx.beginPath();
    ctx.arc(x, y, 6, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = "#ffffff";
    ctx.lineWidth = 2;
    ctx.stroke();
    ctx.fillStyle = color;
    ctx.font = "600 11px system-ui, sans-serif";
    ctx.textAlign = dx >= 0 ? "left" : "right";
    ctx.fillText(label, x + dx, y + dy);
  };
  drawObs(res.observerA, "#0f766e", `Cautious (${(res.observerA.hitRate * 100).toFixed(0)}%, ${(res.observerA.falseAlarmRate * 100).toFixed(0)}%)`, 10, 4);
  drawObs(res.observerB, "#b91c1c", `Bold (${(res.observerB.hitRate * 100).toFixed(0)}%, ${(res.observerB.falseAlarmRate * 100).toFixed(0)}%)`, 10, 14);

  ctx.fillStyle = "#5b6170";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText("False-alarm rate", ox + size / 2, h - 6);
  ctx.save();
  ctx.translate(14, oy + size / 2);
  ctx.rotate(-Math.PI / 2);
  ctx.fillText("Hit rate", 0, 0);
  ctx.restore();
}

/** Syncs SDT sliders/readouts and renders both SDT canvases from WASM output. */
export function renderDetectionView(api, state) {
  byId("sdt-dprime").value = String(state.dPrime);
  byId("sdt-dprime-val").textContent = state.dPrime.toFixed(2);
  byId("sdt-crit-a").value = String(state.criterionA);
  byId("sdt-crit-a-val").textContent = (state.criterionA >= 0 ? "+" : "−") + Math.abs(state.criterionA).toFixed(2);
  byId("sdt-crit-b").value = String(state.criterionB);
  byId("sdt-crit-b-val").textContent = (state.criterionB >= 0 ? "+" : "−") + Math.abs(state.criterionB).toFixed(2);

  const res = api.sdtEval(state.dPrime, state.criterionA, state.criterionB, 81);
  byId("sdt-a-rates").textContent = `${(res.observerA.hitRate * 100).toFixed(1)}% / ${(res.observerA.falseAlarmRate * 100).toFixed(1)}%`;
  byId("sdt-b-rates").textContent = `${(res.observerB.hitRate * 100).toFixed(1)}% / ${(res.observerB.falseAlarmRate * 100).toFixed(1)}%`;
  byId("sdt-auc").textContent = `${(res.auc * 100).toFixed(1)}%`;
  byId("sdt-betas").textContent = `${res.observerA.beta.toFixed(2)} / ${res.observerB.beta.toFixed(2)}`;

  drawSdtDistributions(res);
  drawSdtRoc(res);
}
