// profile-chart.js — 2D canvas chart plotting the Holland (1980) radial
// wind profile V(r) (m/s, left axis, blue) and sea-level pressure p(r)
// (hPa, right axis, amber), with R_max and Emanuel Potential Intensity markers.

function drawGridAndAxes(ctx, geom, maxV, minP, maxP) {
  const { padL, padT, plotW, plotH } = geom;
  ctx.strokeStyle = "#e3eaf2";
  ctx.lineWidth = 1;
  ctx.font = "10px system-ui, -apple-system, sans-serif";
  const ticks = 4;
  for (let i = 0; i <= ticks; i++) {
    const f = i / ticks;
    const y = padT + plotH * (1 - f);
    ctx.beginPath();
    ctx.moveTo(padL, y);
    ctx.lineTo(padL + plotW, y);
    ctx.stroke();

    ctx.fillStyle = "#18649b";
    ctx.textAlign = "right";
    ctx.textBaseline = "middle";
    ctx.fillText(`${Math.round(maxV * f)}`, padL - 5, y);

    ctx.fillStyle = "#b85c00";
    ctx.textAlign = "left";
    ctx.fillText(`${Math.round(minP + (maxP - minP) * f)}`, padL + plotW + 5, y);
  }
}

function drawReferenceMarkers(ctx, geom, readouts, toX, toYV) {
  const { padL, padT, plotW, plotH } = geom;
  const rmaxX = toX(readouts.rmaxKm || 42);
  ctx.save();
  ctx.setLineDash([3, 3]);
  ctx.strokeStyle = "#7c8ea2";
  ctx.beginPath();
  ctx.moveTo(rmaxX, padT);
  ctx.lineTo(rmaxX, padT + plotH);
  ctx.stroke();
  ctx.restore();

  if (readouts.potentialIntensityMs > 1) {
    const piY = toYV(readouts.potentialIntensityMs);
    ctx.save();
    ctx.setLineDash([4, 3]);
    ctx.strokeStyle = "#198754";
    ctx.lineWidth = 1.25;
    ctx.beginPath();
    ctx.moveTo(padL, piY);
    ctx.lineTo(padL + plotW, piY);
    ctx.stroke();
    ctx.restore();
    ctx.fillStyle = "#198754";
    ctx.textAlign = "right";
    ctx.textBaseline = "bottom";
    ctx.fillText(`PI ${readouts.potentialIntensityMs.toFixed(0)} m/s`, padL + plotW - 2, piY - 2);
  }
  return rmaxX;
}

function drawCurves(ctx, geom, pts, toX, toYV, toYP) {
  const { padT, plotH } = geom;
  ctx.beginPath();
  ctx.moveTo(toX(pts[0].rKm), padT + plotH);
  for (const pt of pts) ctx.lineTo(toX(pt.rKm), toYV(pt.vMs));
  ctx.lineTo(toX(pts[pts.length - 1].rKm), padT + plotH);
  ctx.closePath();
  ctx.fillStyle = "rgba(24, 100, 155, 0.14)";
  ctx.fill();

  ctx.beginPath();
  pts.forEach((pt, i) => {
    const x = toX(pt.rKm);
    const y = toYV(pt.vMs);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  });
  ctx.strokeStyle = "#18649b";
  ctx.lineWidth = 2;
  ctx.stroke();

  ctx.beginPath();
  pts.forEach((pt, i) => {
    const x = toX(pt.rKm);
    const y = toYP(pt.pHpa);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  });
  ctx.strokeStyle = "#d97706";
  ctx.lineWidth = 1.85;
  ctx.stroke();
}

function drawBorderAndLabels(ctx, geom, readouts, rmaxX, maxR) {
  const { padL, padT, plotW, plotH } = geom;
  ctx.strokeStyle = "#b8c4d4";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(padL, padT);
  ctx.lineTo(padL, padT + plotH);
  ctx.lineTo(padL + plotW, padT + plotH);
  ctx.stroke();

  ctx.fillStyle = "#5c6878";
  ctx.textBaseline = "top";
  ctx.textAlign = "left";
  ctx.fillText("0", padL, padT + plotH + 5);
  ctx.textAlign = "center";
  ctx.fillText(`R_m ${(readouts.rmaxKm || 42).toFixed(0)} km`, Math.max(padL + 46, rmaxX), padT + plotH + 5);
  ctx.textAlign = "right";
  ctx.fillText(`${Math.round(maxR)} km`, padL + plotW, padT + plotH + 5);

  ctx.textAlign = "left";
  ctx.fillStyle = "#18649b";
  ctx.fillText("V(r) m/s", padL + 3, 2);
  ctx.textAlign = "right";
  ctx.fillStyle = "#b85c00";
  ctx.fillText("p(r) hPa", padL + plotW - 3, 2);
}

/** Renders radial wind V(r) and pressure p(r) profiles onto `canvas`. */
export function drawProfileChart(canvas, readouts) {
  if (!canvas || !readouts || !Array.isArray(readouts.radialProfile)) return;
  const ctx = canvas.getContext?.("2d");
  if (!ctx) return;

  const pts = readouts.radialProfile;
  if (pts.length < 2) return;

  const w = canvas.width;
  const h = canvas.height;
  const geom = { padL: 34, padR: 38, padT: 16, padB: 24, plotW: w - 72, plotH: h - 40 };

  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#fbfdff";
  ctx.fillRect(0, 0, w, h);

  const maxR = pts[pts.length - 1].rKm || 240;
  const maxV = Math.max(80, Math.ceil(Math.max(readouts.vmaxMs || 0, readouts.potentialIntensityMs || 0) / 10) * 10 + 10);
  const minP = 900;
  const maxP = 1015;

  const toX = (rKm) => geom.padL + (rKm / maxR) * geom.plotW;
  const toYV = (vMs) => geom.padT + geom.plotH * (1 - Math.max(0, Math.min(maxV, vMs)) / maxV);
  const toYP = (pHpa) => geom.padT + geom.plotH * (1 - (Math.max(minP, Math.min(maxP, pHpa)) - minP) / (maxP - minP));

  // Calm eye shading (0 .. 0.5 R_max).
  const eyeKm = 0.5 * (readouts.rmaxKm || 42);
  ctx.fillStyle = "rgba(219, 237, 250, 0.55)";
  ctx.fillRect(geom.padL, geom.padT, toX(eyeKm) - geom.padL, geom.plotH);

  drawGridAndAxes(ctx, geom, maxV, minP, maxP);
  const rmaxX = drawReferenceMarkers(ctx, geom, readouts, toX, toYV);
  drawCurves(ctx, geom, pts, toX, toYV, toYP);
  drawBorderAndLabels(ctx, geom, readouts, rmaxX, maxR);
}
