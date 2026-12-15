// Canvas 2D renderer for Scene 1: Olami-Feder-Christensen fault stress field & Gutenberg-Richter plot.

/** Layout for the OFC heatmap on the left and Gutenberg–Richter log plot on the right. */
export function ofcLayout(w, h) {
  const pad = 16;
  const gridSize = Math.min(h - pad * 2 - 18, Math.floor(w * 0.46) - pad);
  return {
    gridX: pad,
    gridY: pad + 18,
    gridSize,
    plotX: pad + gridSize + 52,
    plotY: pad + 20,
    plotW: w - (pad + gridSize + 52) - 18,
    plotH: h - pad * 2 - 44,
  };
}

/** Maps normalised patch shear stress and rupture flash intensity to an RGB fill string. */
export function stressColor(norm, flash) {
  const t = Math.max(0, Math.min(1, norm));
  let r, g, b;
  if (t < 0.5) {
    const u = t * 2;
    r = Math.round(16 + u * 24);
    g = Math.round(32 + u * 86);
    b = Math.round(62 + u * 72);
  } else if (t < 0.85) {
    const u = (t - 0.5) / 0.35;
    r = Math.round(40 + u * 200);
    g = Math.round(118 + u * 44);
    b = Math.round(134 - u * 110);
  } else {
    const u = (t - 0.85) / 0.15;
    r = Math.round(240 + u * 15);
    g = Math.round(162 - u * 84);
    b = Math.round(24 - u * 10);
  }
  if (flash > 0.02) {
    const f = Math.min(1, flash);
    r = Math.round(r + (254 - r) * f);
    g = Math.round(g + (246 - g) * f);
    b = Math.round(b + (170 - b) * f);
  }
  return `rgb(${r},${g},${b})`;
}

function drawOfcHeatmap(ctx, layout, snap) {
  const gw = snap.gridWidth;
  const gh = snap.gridHeight;
  const r = snap.readouts;

  ctx.fillStyle = "#94a3b8";
  ctx.font = "600 12px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText(
    `OFC Fault Stress Field (${gw}×${gh}, α = ${r.alpha.toFixed(2)})`,
    layout.gridX,
    layout.gridY - 5,
  );

  if (gw <= 0 || gh <= 0) return;

  const cellW = layout.gridSize / gw;
  const cellH = layout.gridSize / gh;
  for (let y = 0; y < gh; y++) {
    for (let x = 0; x < gw; x++) {
      const idx = y * gw + x;
      ctx.fillStyle = stressColor(snap.stress[idx], snap.rupture[idx]);
      ctx.fillRect(
        layout.gridX + x * cellW,
        layout.gridY + y * cellH,
        Math.ceil(cellW),
        Math.ceil(cellH),
      );
    }
  }
  ctx.strokeStyle = "#334155";
  ctx.lineWidth = 1.5;
  ctx.strokeRect(layout.gridX, layout.gridY, layout.gridSize, layout.gridSize);

  if (r.lastRuptureCells > 0) {
    const ex = layout.gridX + r.lastEpicentreX * cellW;
    const ey = layout.gridY + r.lastEpicentreY * cellH;
    ctx.strokeStyle = "#ffffff";
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.arc(ex, ey, Math.min(18, 4 + Math.sqrt(r.lastRuptureCells) * 1.4), 0, Math.PI * 2);
    ctx.stroke();
  }
}

export function drawGutenbergRichterPlot(ctx, layout, snap) {
  const r = snap.readouts;
  const { plotX, plotY, plotW, plotH } = layout;

  ctx.fillStyle = "#111927";
  ctx.fillRect(plotX, plotY, plotW, plotH);
  ctx.strokeStyle = "#2b3b52";
  ctx.lineWidth = 1;
  ctx.strokeRect(plotX, plotY, plotW, plotH);

  ctx.fillStyle = "#e2e8f0";
  ctx.font = "600 12px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText("Gutenberg–Richter: log₁₀ N(≥ Mw) vs Mw", plotX, plotY - 6);

  const minMw = 3.9;
  const maxMw = 6.7;
  const minLogN = 0;
  const maxLogN = 4.6;
  const xOfM = (m) => plotX + ((m - minMw) / (maxMw - minMw)) * plotW;
  const yOfLogN = (ln) => plotY + plotH * (1 - (ln - minLogN) / (maxLogN - minLogN));

  ctx.strokeStyle = "#1e293b";
  ctx.lineWidth = 1;
  ctx.font = "11px system-ui, sans-serif";
  ctx.fillStyle = "#94a3b8";

  for (let logN = 0; logN <= 4; logN++) {
    const py = yOfLogN(logN);
    ctx.beginPath();
    ctx.moveTo(plotX, py);
    ctx.lineTo(plotX + plotW, py);
    ctx.stroke();
    ctx.textAlign = "right";
    ctx.fillText(`10^${logN}`, plotX - 6, py + 4);
  }
  for (let m = 4.0; m <= 6.51; m += 0.5) {
    const px = xOfM(m);
    ctx.beginPath();
    ctx.moveTo(px, plotY);
    ctx.lineTo(px, plotY + plotH);
    ctx.stroke();
    ctx.textAlign = "center";
    ctx.fillText(m.toFixed(1), px, plotY + plotH + 15);
  }

  ctx.fillStyle = "#cbd5e1";
  ctx.textAlign = "center";
  ctx.fillText("Moment Magnitude (Mw)", plotX + plotW / 2, plotY + plotH + 31);

  if (r.fitR2 > 0 && r.fitB > 0) {
    const m1 = 4.12;
    const m2 = Math.min(maxMw, (r.fitIntercept - minLogN) / r.fitB);
    ctx.strokeStyle = "#38bdf8";
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(xOfM(m1), Math.max(plotY, Math.min(plotY + plotH, yOfLogN(r.fitIntercept - r.fitB * m1))));
    ctx.lineTo(xOfM(m2), Math.max(plotY, Math.min(plotY + plotH, yOfLogN(r.fitIntercept - r.fitB * m2))));
    ctx.stroke();
  }

  ctx.fillStyle = "#fbbf24";
  for (let i = 0; i < snap.histBins; i++) {
    const mw = snap.histogram[i * 3];
    const cum = snap.histogram[i * 3 + 2];
    if (cum <= 0 || mw < minMw || mw > maxMw) continue;
    const py = Math.max(plotY + 3, Math.min(plotY + plotH - 3, yOfLogN(Math.log10(cum))));
    ctx.beginPath();
    ctx.arc(xOfM(mw), py, 3.6, 0, Math.PI * 2);
    ctx.fill();
  }

  ctx.fillStyle = "rgba(15, 23, 42, 0.85)";
  ctx.fillRect(plotX + plotW - 154, plotY + 10, 144, 54);
  ctx.strokeStyle = "#334155";
  ctx.strokeRect(plotX + plotW - 154, plotY + 10, 144, 54);
  ctx.textAlign = "left";
  ctx.fillStyle = "#38bdf8";
  ctx.font = "600 12px system-ui, sans-serif";
  ctx.fillText(`Aki b = ${r.akiB.toFixed(2)} ± ${r.akiBError.toFixed(2)}`, plotX + plotW - 146, plotY + 29);
  ctx.fillStyle = "#fbbf24";
  ctx.font = "11px system-ui, sans-serif";
  ctx.fillText(`Fit R² = ${r.fitR2.toFixed(3)}`, plotX + plotW - 146, plotY + 46);
  ctx.fillStyle = "#94a3b8";
  ctx.fillText(`N = ${r.catalogSize.toLocaleString()} quakes`, plotX + plotW - 146, plotY + 60);
}

/** Renders the OFC fault stress heatmap alongside its cumulative Gutenberg–Richter plot. */
export function renderOfcScene(ctx, w, h, snap) {
  const layout = ofcLayout(w, h);
  drawOfcHeatmap(ctx, layout, snap);
  drawGutenbergRichterPlot(ctx, layout, snap);
}
