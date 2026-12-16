import { MAX_DEPTH, MIN_DEPTH } from "./state.js";

export function computeDepthChartBounds(profile, width, height) {
  const padL = 48;
  const padR = 20;
  const padT = 18;
  const padB = 28;
  const plotW = Math.max(1, width - padL - padR);
  const plotH = Math.max(1, height - padT - padB);
  const minD = MIN_DEPTH;
  const maxD = MAX_DEPTH;

  let maxPeak = 2.0;
  for (const pt of profile) {
    if (Number.isFinite(pt.peakRatio) && pt.peakRatio > maxPeak) {
      maxPeak = pt.peakRatio;
    }
  }
  maxPeak = Math.ceil(maxPeak * 1.15 * 2) / 2;

  return {
    padL,
    padR,
    padT,
    padB,
    plotW,
    plotH,
    minD,
    maxD,
    maxPeak,
    xOf: (d) => padL + ((d - minD) / (maxD - minD)) * plotW,
    yOf: (p) => padT + (1 - Math.min(p, maxPeak) / maxPeak) * plotH,
  };
}

export function drawDepthProfile(canvas, profile, currentDepth, lensFocalDepth = 0) {
  if (!canvas) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#fafaf8";
  ctx.fillRect(0, 0, w, h);

  const { padL, padT, plotW, plotH, minD, maxD, maxPeak, xOf, yOf } = computeDepthChartBounds(
    profile,
    w,
    h,
  );

  // Vertical grid lines
  ctx.strokeStyle = "#e5e3dc";
  ctx.lineWidth = 1;
  for (const d of [0.5, 1.0, 1.5, 2.0, 2.5]) {
    const x = xOf(d);
    ctx.beginPath();
    ctx.moveTo(x, padT);
    ctx.lineTo(x, padT + plotH);
    ctx.stroke();
  }

  // Flat-surface 1.0x reference line
  const yBase = yOf(1.0);
  ctx.strokeStyle = "#cbd5e1";
  ctx.setLineDash([4, 4]);
  ctx.beginPath();
  ctx.moveTo(padL, yBase);
  ctx.lineTo(padL + plotW, yBase);
  ctx.stroke();
  ctx.setLineDash([]);

  // Axes
  ctx.strokeStyle = "#94a3b8";
  ctx.beginPath();
  ctx.moveTo(padL, padT);
  ctx.lineTo(padL, padT + plotH);
  ctx.lineTo(padL + plotW, padT + plotH);
  ctx.stroke();

  // Theoretical water-lens focal depth line
  if (lensFocalDepth > minD && lensFocalDepth < maxD) {
    const fx = xOf(lensFocalDepth);
    ctx.strokeStyle = "#d97706";
    ctx.lineWidth = 1.5;
    ctx.setLineDash([5, 3]);
    ctx.beginPath();
    ctx.moveTo(fx, padT);
    ctx.lineTo(fx, padT + plotH);
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.fillStyle = "#b45309";
    ctx.font = "600 11px system-ui, sans-serif";
    ctx.fillText(`f = ${lensFocalDepth.toFixed(2)} m`, Math.min(fx + 5, w - 76), padT + 12);
  }

  // Peak irradiance ratio curve
  if (profile.length > 1) {
    ctx.fillStyle = "rgba(2, 132, 199, 0.14)";
    ctx.beginPath();
    ctx.moveTo(xOf(profile[0].depth), padT + plotH);
    for (const pt of profile) {
      ctx.lineTo(xOf(pt.depth), yOf(pt.peakRatio));
    }
    ctx.lineTo(xOf(profile[profile.length - 1].depth), padT + plotH);
    ctx.closePath();
    ctx.fill();

    ctx.strokeStyle = "#0284c7";
    ctx.lineWidth = 2.2;
    ctx.beginPath();
    profile.forEach((pt, idx) => {
      const x = xOf(pt.depth);
      const y = yOf(pt.peakRatio);
      if (idx === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.stroke();
  }

  // Current depth marker
  const curX = xOf(currentDepth);
  ctx.strokeStyle = "#0f172a";
  ctx.lineWidth = 1.6;
  ctx.beginPath();
  ctx.moveTo(curX, padT);
  ctx.lineTo(curX, padT + plotH);
  ctx.stroke();

  // Axis labels
  ctx.fillStyle = "#5b6170";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "center";
  for (const d of [0.25, 0.5, 1.0, 1.5, 2.0, 2.5]) {
    ctx.fillText(`${d.toFixed(2).replace(/\.00$/, "")} m`, xOf(d), h - 8);
  }
  ctx.textAlign = "right";
  ctx.fillText(`${maxPeak.toFixed(1)}×`, padL - 6, padT + 8);
  if (yBase < padT + plotH - 14) {
    ctx.fillText("1.0×", padL - 6, yBase + 4);
  }
  ctx.fillText("0", padL - 6, padT + plotH + 3);
  ctx.textAlign = "left";
}
