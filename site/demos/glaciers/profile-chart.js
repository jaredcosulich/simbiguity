// profile-chart.js — 2D canvas chart showing either the longitudinal glacier
// thalweg profile (+ ELA + yearly retreat markers) or the mid-valley V-to-U
// cross-section in carving mode.

/** Renders the scenario-appropriate glaciological profile onto `canvas`. */
export function drawProfileChart(canvas, readouts) {
  if (!canvas || !readouts) return;
  const ctx = canvas.getContext?.("2d");
  if (!ctx) return;

  const w = canvas.width;
  const h = canvas.height;
  const padL = 38;
  const padR = 12;
  const padT = 14;
  const padB = 24;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;

  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#fbfdff";
  ctx.fillRect(0, 0, w, h);

  if (readouts.scene === "carve" && readouts.crossSection) {
    drawCrossSection(ctx, readouts, padL, padT, plotW, plotH, w, h);
  } else if (readouts.longitudinal) {
    drawLongitudinal(ctx, readouts, padL, padT, plotW, plotH, w, h);
  }
}

function drawGridAndAxes(ctx, padL, padT, plotW, plotH, minY, maxY, xLeftLabel, xRightLabel) {
  ctx.strokeStyle = "#e3eaf2";
  ctx.lineWidth = 1;
  ctx.font = "10px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#5c6878";

  const ticks = 4;
  for (let i = 0; i <= ticks; i++) {
    const f = i / ticks;
    const y = padT + plotH * (1 - f);
    const val = minY + (maxY - minY) * f;
    ctx.beginPath();
    ctx.moveTo(padL, y);
    ctx.lineTo(padL + plotW, y);
    ctx.stroke();
    ctx.textAlign = "right";
    ctx.textBaseline = "middle";
    ctx.fillText(`${Math.round(val)}`, padL - 5, y);
  }

  ctx.strokeStyle = "#b8c4d4";
  ctx.beginPath();
  ctx.moveTo(padL, padT);
  ctx.lineTo(padL, padT + plotH);
  ctx.lineTo(padL + plotW, padT + plotH);
  ctx.stroke();

  ctx.textAlign = "left";
  ctx.textBaseline = "top";
  ctx.fillText(xLeftLabel, padL, padT + plotH + 5);
  ctx.textAlign = "right";
  ctx.fillText(xRightLabel, padL + plotW, padT + plotH + 5);
}

function drawLongitudinal(ctx, r, padL, padT, plotW, plotH, w) {
  const bed = r.longitudinal.bed || [];
  const surf = r.longitudinal.surf || [];
  const n = bed.length;
  if (n < 2) return;

  const minY = 1600;
  const maxY = 3600;
  const toX = (i) => padL + (i / (n - 1)) * plotW;
  const toY = (elev) => padT + plotH * (1 - (elev - minY) / (maxY - minY));

  drawGridAndAxes(ctx, padL, padT, plotW, plotH, minY, maxY, "0 km (cirque)", "8 km (valley)");

  // Ice fill between bed and surface.
  ctx.beginPath();
  for (let i = 0; i < n; i++) {
    const x = toX(i);
    const y = toY(surf[i]);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  for (let i = n - 1; i >= 0; i--) {
    ctx.lineTo(toX(i), toY(bed[i]));
  }
  ctx.closePath();
  ctx.fillStyle = "rgba(88, 174, 232, 0.45)";
  ctx.fill();

  // Bedrock fill underneath.
  ctx.beginPath();
  ctx.moveTo(toX(0), padT + plotH);
  for (let i = 0; i < n; i++) ctx.lineTo(toX(i), toY(bed[i]));
  ctx.lineTo(toX(n - 1), padT + plotH);
  ctx.closePath();
  ctx.fillStyle = "rgba(116, 124, 134, 0.22)";
  ctx.fill();

  // Ice surface stroke.
  ctx.beginPath();
  for (let i = 0; i < n; i++) {
    const x = toX(i);
    const y = toY(surf[i]);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.strokeStyle = "#1976b8";
  ctx.lineWidth = 2;
  ctx.stroke();

  // Bedrock stroke.
  ctx.beginPath();
  for (let i = 0; i < n; i++) {
    const x = toX(i);
    const y = toY(bed[i]);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.strokeStyle = "#5c616a";
  ctx.lineWidth = 1.6;
  ctx.stroke();

  // Effective ELA dashed amber line.
  const elaY = toY(r.effectiveElaM);
  if (elaY >= padT && elaY <= padT + plotH) {
    ctx.save();
    ctx.setLineDash([4, 3]);
    ctx.strokeStyle = "#d9820b";
    ctx.lineWidth = 1.4;
    ctx.beginPath();
    ctx.moveTo(padL, elaY);
    ctx.lineTo(padL + plotW, elaY);
    ctx.stroke();
    ctx.restore();
    ctx.fillStyle = "#b86b04";
    ctx.font = "bold 9.5px system-ui, -apple-system, sans-serif";
    ctx.textAlign = "right";
    ctx.textBaseline = "bottom";
    ctx.fillText(`ELA ${Math.round(r.effectiveElaM)} m`, w - 14, elaY - 2);
  }

  // Retreat terminus history dots with year labels.
  const hist = Array.isArray(r.terminusHistory) ? r.terminusHistory : [];
  if (r.scene === "retreat" && hist.length > 0) {
    const spanM = 8000;
    hist.forEach((rec, idx) => {
      const fx = Math.max(0, Math.min(1, rec.xM / spanM));
      const x = padL + fx * plotW;
      const y = toY(rec.bedElevM);
      ctx.fillStyle = idx === 0 ? "#a8441e" : "#d9820b";
      ctx.beginPath();
      ctx.arc(x, y, 3.2, 0, Math.PI * 2);
      ctx.fill();
      if (idx === 0 || idx === hist.length - 1 || idx % 2 === 0) {
        ctx.fillStyle = "#6c3614";
        ctx.font = "9px system-ui, -apple-system, sans-serif";
        ctx.textAlign = "center";
        ctx.textBaseline = "top";
        ctx.fillText(`Y${Math.round(rec.year)}`, x, Math.min(padT + plotH - 10, y + 4));
      }
    });
  }
}

function drawCrossSection(ctx, r, padL, padT, plotW, plotH, w) {
  const orig = r.crossSection.orig || [];
  const bed = r.crossSection.bed || [];
  const surf = r.crossSection.surf || [];
  const n = bed.length;
  if (n < 2) return;

  // Focus on the central 60% of the valley width so the V -> U shape reads unmistakably.
  const start = Math.floor(n * 0.16);
  const end = Math.ceil(n * 0.84);
  const count = end - start;
  let minY = Infinity;
  let maxY = -Infinity;
  for (let i = start; i < end; i++) {
    minY = Math.min(minY, bed[i], orig[i]);
    maxY = Math.max(maxY, surf[i], orig[i]);
  }
  minY = Math.floor((minY - 80) / 100) * 100;
  maxY = Math.ceil((maxY + 80) / 100) * 100;

  const toX = (i) => padL + ((i - start) / (count - 1)) * plotW;
  const toY = (elev) => padT + plotH * (1 - (elev - minY) / (maxY - minY));

  drawGridAndAxes(ctx, padL, padT, plotW, plotH, minY, maxY, "West ridge", "East ridge");

  // Highlight rock carved away (between dashed V-bed and carved U-bed).
  ctx.beginPath();
  for (let i = start; i < end; i++) {
    const x = toX(i);
    const y = toY(orig[i]);
    if (i === start) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  for (let i = end - 1; i >= start; i--) {
    ctx.lineTo(toX(i), toY(bed[i]));
  }
  ctx.closePath();
  ctx.fillStyle = "rgba(217, 130, 11, 0.24)";
  ctx.fill();

  // Glacier ice fill inside the carved U-trough (unless hidden).
  if (!r.hideIce) {
    ctx.beginPath();
    for (let i = start; i < end; i++) {
      const x = toX(i);
      const y = toY(surf[i]);
      if (i === start) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    for (let i = end - 1; i >= start; i--) {
      ctx.lineTo(toX(i), toY(bed[i]));
    }
    ctx.closePath();
    ctx.fillStyle = "rgba(88, 174, 232, 0.45)";
    ctx.fill();
  }

  // Original V-valley profile (dashed).
  ctx.save();
  ctx.setLineDash([4, 3]);
  ctx.beginPath();
  for (let i = start; i < end; i++) {
    const x = toX(i);
    const y = toY(orig[i]);
    if (i === start) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.strokeStyle = "#b85c14";
  ctx.lineWidth = 1.6;
  ctx.stroke();
  ctx.restore();

  // Carved U-shaped valley bed (solid dark granite).
  ctx.beginPath();
  for (let i = start; i < end; i++) {
    const x = toX(i);
    const y = toY(bed[i]);
    if (i === start) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.strokeStyle = "#2b3644";
  ctx.lineWidth = 2.2;
  ctx.stroke();

  // Legend.
  ctx.font = "9.5px system-ui, -apple-system, sans-serif";
  ctx.textAlign = "right";
  ctx.textBaseline = "top";
  ctx.fillStyle = "#b85c14";
  ctx.fillText("-- original V-valley", w - 14, padT + 2);
  ctx.fillStyle = "#2b3644";
  ctx.fillText("— carved U-trough", w - 14, padT + 14);
}
