// profile-chart.js — 2D canvas chart plotting the vertical water-column
// temperature profile (with the 4 °C maximum-density line and freezing point)
// plus salinity overlay in polar sea mode.

/** Renders the vertical temperature (and polar salinity) profile onto `canvas`. */
export function drawProfileChart(canvas, readouts) {
  if (!canvas || !readouts || !Array.isArray(readouts.profile) || readouts.profile.length < 2) {
    return;
  }
  const ctx = canvas.getContext?.("2d");
  if (!ctx) return;

  const w = canvas.width;
  const h = canvas.height;
  const padL = 38;
  const padR = 14;
  const padT = 18;
  const padB = 26;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;

  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#fbfdff";
  ctx.fillRect(0, 0, w, h);

  const prof = readouts.profile;
  const maxDepth = Math.max(1, readouts.depthM || prof[prof.length - 1][0]);
  const isPolar = readouts.isPolar || readouts.salinityPsu >= 10;
  const minT = isPolar ? -3.0 : -1.0;
  const maxT = isPolar ? 3.0 : 8.0;

  const toX = (t) => padL + ((t - minT) / (maxT - minT)) * plotW;
  const toY = (z) => padT + (z / maxDepth) * plotH;

  // Grid lines and axes.
  ctx.strokeStyle = "#e3eaf2";
  ctx.lineWidth = 1;
  ctx.font = "10px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#5c6878";

  const depthTicks = 4;
  for (let i = 0; i <= depthTicks; i++) {
    const z = (i / depthTicks) * maxDepth;
    const y = toY(z);
    ctx.beginPath();
    ctx.moveTo(padL, y);
    ctx.lineTo(padL + plotW, y);
    ctx.stroke();
    ctx.textAlign = "right";
    ctx.textBaseline = "middle";
    ctx.fillText(`${z.toFixed(0)} m`, padL - 5, y);
  }

  const tempTicks = isPolar ? [-2, -1, 0, 1, 2] : [0, 2, 4, 6, 8];
  for (const t of tempTicks) {
    const x = toX(t);
    ctx.beginPath();
    ctx.moveTo(x, padT);
    ctx.lineTo(x, padT + plotH);
    ctx.stroke();
    ctx.textAlign = "center";
    ctx.textBaseline = "top";
    ctx.fillText(`${t}°`, x, padT + plotH + 5);
  }

  // Reference vertical lines: freezing point T_f and 3.98 °C density maximum.
  ctx.save();
  ctx.setLineDash([4, 3]);
  const xTf = toX(readouts.freezingPointC);
  ctx.strokeStyle = "#0ea5e9";
  ctx.beginPath();
  ctx.moveTo(xTf, padT);
  ctx.lineTo(xTf, padT + plotH);
  ctx.stroke();

  if (!isPolar) {
    const x4 = toX(3.983);
    ctx.strokeStyle = "#d97706";
    ctx.beginPath();
    ctx.moveTo(x4, padT);
    ctx.lineTo(x4, padT + plotH);
    ctx.stroke();
    ctx.fillStyle = "#b45309";
    ctx.textAlign = "center";
    ctx.textBaseline = "bottom";
    ctx.fillText("3.98 °C max ρ", x4, padT - 3);
  } else {
    ctx.fillStyle = "#0369a1";
    ctx.textAlign = "left";
    ctx.textBaseline = "bottom";
    ctx.fillText(`T_f ${readouts.freezingPointC.toFixed(2)} °C`, xTf + 3, padT - 3);
  }
  ctx.restore();

  // Ice cover band at top of plot.
  if (readouts.totalIceCm > 0.3) {
    const bandH = Math.min(14, Math.max(3, (readouts.totalIceCm / 50) * 14));
    ctx.fillStyle = "rgba(125, 211, 252, 0.55)";
    ctx.fillRect(padL, padT, plotW, bandH);
  }

  // Shaded area and bold temperature curve.
  ctx.beginPath();
  ctx.moveTo(toX(prof[0][1]), toY(0));
  for (const [z, temp] of prof) {
    ctx.lineTo(toX(temp), toY(z));
  }
  ctx.strokeStyle = "#18649b";
  ctx.lineWidth = 2.4;
  ctx.stroke();

  // In polar mode, also overlay a dashed salinity curve (34..37 psu mapped across plot).
  if (isPolar) {
    const sMin = 33.5;
    const sMax = 37.5;
    const sToX = (s) => padL + ((s - sMin) / (sMax - sMin)) * plotW;
    ctx.save();
    ctx.setLineDash([5, 3]);
    ctx.beginPath();
    for (let i = 0; i < prof.length; i++) {
      const [z, , sal] = prof[i];
      const x = sToX(Math.max(sMin, Math.min(sMax, sal)));
      const y = toY(z);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.strokeStyle = "#7c3aed";
    ctx.lineWidth = 1.8;
    ctx.stroke();
    ctx.restore();
  }

  // Axis frame.
  ctx.strokeStyle = "#b8c4d4";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(padL, padT);
  ctx.lineTo(padL, padT + plotH);
  ctx.lineTo(padL + plotW, padT + plotH);
  ctx.stroke();
}
