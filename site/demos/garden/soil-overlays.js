// soil-overlays.js — 2D canvas overlay painters for the cut-away soil panel:
// surface turf & collars, depth/width axes, root segment trees, and status badges.

/** Draws the top grass turf strip and trunk-collar markers at y = 0. */
export function drawTurfAndCollars(ctx, plot, readouts, soilToCanvas) {
  const turfH = Math.max(5, Math.round(7 * plot.dpr));
  const wilted = readouts ? readouts.wiltingFraction || 0 : 0;
  const gr = Math.round(66 + 86 * wilted);
  const gg = Math.round(122 - 12 * wilted);
  const gb = Math.round(52 - 12 * wilted);
  ctx.fillStyle = `rgb(${gr}, ${gg}, ${gb})`;
  ctx.fillRect(plot.x, plot.y - turfH, plot.w, turfH);

  const competing = readouts && readouts.competingPlants === 2;
  const collars = competing ? [-0.34, 0.34] : [0.0];
  for (let idx = 0; idx < collars.length; idx++) {
    const [tx, ty] = soilToCanvas(collars[idx], 0, plot);
    ctx.fillStyle = idx === 0 ? "#5a3d24" : "#6d4029";
    const w = 10 * plot.dpr;
    const h = 11 * plot.dpr;
    ctx.fillRect(tx - w * 0.5, ty - turfH - h * 0.6, w, h);
  }
}

/** Draws dashed center axis, horizontal depth gridlines, and metric axis ticks. */
export function drawSoilAxes(ctx, plot, soilToCanvas) {
  ctx.save();
  ctx.strokeStyle = "rgba(255, 255, 255, 0.22)";
  ctx.lineWidth = Math.max(1, plot.dpr);
  ctx.setLineDash([4 * plot.dpr, 4 * plot.dpr]);
  const [cx0] = soilToCanvas(0, 0, plot);
  ctx.beginPath();
  ctx.moveTo(cx0, plot.y);
  ctx.lineTo(cx0, plot.y + plot.h);
  ctx.stroke();

  ctx.setLineDash([]);
  ctx.strokeStyle = "rgba(255, 255, 255, 0.14)";
  ctx.fillStyle = "#525866";
  ctx.font = `${Math.round(11 * plot.dpr)}px system-ui, -apple-system, sans-serif`;
  ctx.textAlign = "right";
  ctx.textBaseline = "middle";
  for (const depth of [0.0, 0.3, 0.6, 0.9, 1.2, 1.5]) {
    const [, py] = soilToCanvas(0, -depth, plot);
    if (depth > 0 && depth < 1.5) {
      ctx.beginPath();
      ctx.moveTo(plot.x, py);
      ctx.lineTo(plot.x + plot.w, py);
      ctx.stroke();
    }
    ctx.fillText(depth === 0 ? "0 m" : `−${depth.toFixed(1)}`, plot.x - 6 * plot.dpr, py);
  }
  ctx.restore();

  ctx.save();
  ctx.fillStyle = "#525866";
  ctx.font = `${Math.round(11 * plot.dpr)}px system-ui, -apple-system, sans-serif`;
  ctx.textAlign = "center";
  ctx.textBaseline = "top";
  for (const xm of [-1.0, -0.5, 0.0, 0.5, 1.0]) {
    const [px] = soilToCanvas(xm, 0, plot);
    const label = xm === 0 ? "0 m" : `${xm > 0 ? "+" : "−"}${Math.abs(xm).toFixed(1)} m`;
    ctx.fillText(label, px, plot.y + plot.h + 5 * plot.dpr);
  }
  ctx.restore();
}

/** Draws root segments with dark casing outlines, order-shaded cores, and active tip dots. */
export function drawRootSegments(ctx, plot, segments, soilToCanvas) {
  if (!segments || segments.length < 8) return;
  ctx.save();
  ctx.beginPath();
  ctx.rect(plot.x, plot.y, plot.w, plot.h);
  ctx.clip();
  ctx.lineCap = "round";

  const count = Math.floor(segments.length / 8);
  ctx.strokeStyle = "rgba(38, 24, 12, 0.68)";
  for (let i = 0; i < count; i++) {
    const o = i * 8;
    const [x0, y0] = soilToCanvas(segments[o], segments[o + 1], plot);
    const [x1, y1] = soilToCanvas(segments[o + 2], segments[o + 3], plot);
    const rAvg = (segments[o + 4] + segments[o + 5]) * 0.5;
    const pxW = Math.max(1.4 * plot.dpr, Math.min(8 * plot.dpr, rAvg * 560 * plot.dpr));
    ctx.lineWidth = pxW + 1.6 * plot.dpr;
    ctx.beginPath();
    ctx.moveTo(x0, y0);
    ctx.lineTo(x1, y1);
    ctx.stroke();
  }

  const tips = [];
  for (let i = 0; i < count; i++) {
    const o = i * 8;
    const [x0, y0] = soilToCanvas(segments[o], segments[o + 1], plot);
    const [x1, y1] = soilToCanvas(segments[o + 2], segments[o + 3], plot);
    const rAvg = (segments[o + 4] + segments[o + 5]) * 0.5;
    const order = Math.round(segments[o + 6]);
    const flags = Math.round(segments[o + 7]);
    const plantIdx = flags & 1;
    const pxW = Math.max(1.2 * plot.dpr, Math.min(7.5 * plot.dpr, rAvg * 520 * plot.dpr));
    ctx.strokeStyle = plantIdx === 0
      ? (order === 0 ? "#f7e5be" : order === 1 ? "#ebd094" : "#d9b775")
      : (order === 0 ? "#f7cbb2" : order === 1 ? "#eaa988" : "#d98d68");
    ctx.lineWidth = pxW;
    ctx.beginPath();
    ctx.moveTo(x0, y0);
    ctx.lineTo(x1, y1);
    ctx.stroke();
    if ((flags & 2) !== 0) tips.push([x1, y1, plantIdx]);
  }

  for (const [tx, ty, plantIdx] of tips) {
    ctx.fillStyle = plantIdx === 0 ? "#fffbe8" : "#ffe6d6";
    ctx.beginPath();
    ctx.arc(tx, ty, 2.3 * plot.dpr, 0, Math.PI * 2);
    ctx.fill();
  }
  ctx.restore();
}

/** Draws top status pills (uptake/wilting + centroid shift) and the bottom-right moisture legend. */
export function drawSoilBadges(ctx, plot, readouts) {
  if (!readouts) return;
  const competing = readouts.competingPlants === 2;
  const fontPx = Math.round(11.5 * plot.dpr);
  ctx.font = `600 ${fontPx}px system-ui, -apple-system, sans-serif`;

  const pct = Math.round((readouts.uptakeFraction ?? 1) * 100);
  const psi = (readouts.soilPotentialMpa ?? -0.02).toFixed(2);
  const pillText = pct === 0
    ? `Uptake 0% · Wilted (ψ ${psi} MPa)`
    : pct < 85
      ? `Uptake ${pct}% · Stressed (ψ ${psi} MPa)`
      : `Uptake ${pct}% · Turgid (ψ ${psi} MPa)`;
  const padX = 8 * plot.dpr;
  const pillH = 20 * plot.dpr;
  const pillW = ctx.measureText(pillText).width + padX * 2;
  const pillX = plot.x + plot.w - pillW - 8 * plot.dpr;
  const pillY = plot.y + 7 * plot.dpr;
  ctx.fillStyle = pct === 0
    ? "rgba(155, 48, 22, 0.88)"
    : pct < 85
      ? "rgba(168, 102, 20, 0.88)"
      : "rgba(30, 88, 56, 0.86)";
  ctx.beginPath();
  ctx.roundRect(pillX, pillY, pillW, pillH, 5 * plot.dpr);
  ctx.fill();
  ctx.fillStyle = "#ffffff";
  ctx.textAlign = "left";
  ctx.textBaseline = "middle";
  ctx.fillText(pillText, pillX + padX, pillY + pillH * 0.5);

  const shift = readouts.rootCentroidShiftCm ?? 0;
  const arrow = Math.abs(shift) < 4.0 ? "balanced" : shift > 0 ? "toward water →" : "← toward water";
  const leftText = competing
    ? `2 competing roots · ${Math.round(readouts.rootDays ?? 0)} d`
    : `Taproot ${(readouts.taprootLengthM ?? 0).toFixed(2)} m · centroid ${shift >= 0 ? "+" : ""}${shift.toFixed(1)} cm (${arrow})`;
  const lw = ctx.measureText(leftText).width + padX * 2;
  const lx = plot.x + 8 * plot.dpr;
  ctx.fillStyle = "rgba(24, 28, 36, 0.72)";
  ctx.beginPath();
  ctx.roundRect(lx, pillY, lw, pillH, 5 * plot.dpr);
  ctx.fill();
  ctx.fillStyle = "#f9f6ee";
  ctx.fillText(leftText, lx + padX, pillY + pillH * 0.5);

  drawMoistureLegend(ctx, plot);
}

function drawMoistureLegend(ctx, plot) {
  const legW = 92 * plot.dpr;
  const legH = 7 * plot.dpr;
  const legX = plot.x + plot.w - legW - 10 * plot.dpr;
  const legY = plot.y + plot.h - 22 * plot.dpr;
  const grad = ctx.createLinearGradient(legX, 0, legX + legW, 0);
  grad.addColorStop(0, "rgb(202, 166, 122)");
  grad.addColorStop(0.45, "rgb(134, 98, 66)");
  grad.addColorStop(1, "rgb(44, 84, 118)");
  ctx.fillStyle = "rgba(24, 28, 36, 0.65)";
  ctx.beginPath();
  ctx.roundRect(
    legX - 6 * plot.dpr,
    legY - 4 * plot.dpr,
    legW + 12 * plot.dpr,
    legH + 19 * plot.dpr,
    4 * plot.dpr,
  );
  ctx.fill();
  ctx.fillStyle = grad;
  ctx.fillRect(legX, legY, legW, legH);
  ctx.fillStyle = "#f4f1ea";
  ctx.font = `${Math.round(9.5 * plot.dpr)}px system-ui, -apple-system, sans-serif`;
  ctx.textBaseline = "top";
  ctx.textAlign = "left";
  ctx.fillText("Dry (−1.5 MPa)", legX, legY + legH + 2 * plot.dpr);
  ctx.textAlign = "right";
  ctx.fillText("Wet", legX + legW, legY + legH + 2 * plot.dpr);
}
