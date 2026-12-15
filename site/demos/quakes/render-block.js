// Canvas 2D renderer for Scene 0: single spring-block stick-slip and 12-block Burridge-Knopoff chain.

/** Draws a sawtooth coil spring between `(x1, y1)` and `(x2, y2)`. */
export function drawSpring(ctx, x1, y1, x2, y2, coils, amp, color, lineWidth = 2) {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const len = Math.hypot(dx, dy);
  if (len < 2) return;
  const ux = dx / len;
  const uy = dy / len;
  const nx = -uy;
  const ny = ux;
  const lead = Math.min(10, len * 0.14);
  const body = Math.max(2, len - 2 * lead);

  ctx.save();
  ctx.strokeStyle = color;
  ctx.lineWidth = lineWidth;
  ctx.lineJoin = "round";
  ctx.beginPath();
  ctx.moveTo(x1, y1);
  ctx.lineTo(x1 + ux * lead, y1 + uy * lead);
  for (let i = 0; i < coils; i++) {
    const t = (i + 0.5) / coils;
    const sign = i % 2 === 0 ? 1 : -1;
    const d = lead + t * body;
    ctx.lineTo(x1 + ux * d + nx * amp * sign, y1 + uy * d + ny * amp * sign);
  }
  ctx.lineTo(x2 - ux * lead, y2 - uy * lead);
  ctx.lineTo(x2, y2);
  ctx.stroke();
  ctx.restore();
}

function drawFaultTrack(ctx, w, mechTop, mechH, trackY, plateY, count, driverPos) {
  ctx.fillStyle = "#111927";
  ctx.fillRect(12, mechTop, w - 24, mechH);
  ctx.strokeStyle = "#243247";
  ctx.lineWidth = 1;
  ctx.strokeRect(12, mechTop, w - 24, mechH);

  ctx.fillStyle = "#1e293b";
  ctx.fillRect(14, trackY, w - 28, 22);
  ctx.strokeStyle = "#475569";
  ctx.beginPath();
  ctx.moveTo(14, trackY);
  ctx.lineTo(w - 14, trackY);
  ctx.stroke();

  const pxPerMeter = count === 1 ? 150 : 62;
  const worldToX = (pos) => w * 0.52 + (pos - driverPos) * pxPerMeter;
  ctx.strokeStyle = "#334155";
  ctx.lineWidth = 1;
  const tickStep = 0.25;
  const firstTick = Math.floor((driverPos - w / (2 * pxPerMeter)) / tickStep) * tickStep;
  for (let xw = firstTick; xw < driverPos + w / (2 * pxPerMeter) + tickStep; xw += tickStep) {
    const px = worldToX(xw);
    if (px < 18 || px > w - 18) continue;
    ctx.beginPath();
    ctx.moveTo(px, trackY);
    ctx.lineTo(px - 6, trackY + 12);
    ctx.stroke();
  }

  ctx.fillStyle = "#0ea5e9";
  ctx.fillRect(28, plateY - 8, w - 56, 16);
  ctx.fillStyle = "#e0f2fe";
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText(
    count === 1
      ? "TECTONIC LOADER PLATE  (drag horizontally to pull spring)"
      : `BURRIDGE–KNOPOFF LOADER PLATE  (${count} coupled blocks — drag to pull)`,
    w / 2,
    plateY + 4,
  );
  return worldToX;
}

function drawSingleBlockApparatus(ctx, w, trackY, plateY, r, blocks, worldToX) {
  const pos = blocks[0];
  const vel = blocks[1];
  const force = blocks[2];
  const fs = blocks[3];
  const slipping = blocks[4] > 0.5;

  const blockW = 78;
  const blockH = 46;
  const by = trackY - blockH;
  const restSpringPx = 116;
  const bx = Math.max(76, Math.min(w - 220, worldToX(pos) - 40));
  const dx = Math.max(
    bx + blockW * 0.5 + 36,
    Math.min(w - 50, worldToX(r.driverPos) - 40 + restSpringPx),
  );

  ctx.strokeStyle = "#38bdf8";
  ctx.lineWidth = 3;
  ctx.beginPath();
  ctx.moveTo(dx, plateY + 8);
  ctx.lineTo(dx, by + blockH * 0.5);
  ctx.stroke();
  ctx.fillStyle = "#38bdf8";
  ctx.beginPath();
  ctx.arc(dx, by + blockH * 0.5, 5, 0, Math.PI * 2);
  ctx.fill();

  const loadFrac = Math.max(0, Math.min(1, force / Math.max(fs, 1e-6)));
  const springCol = slipping ? "#ef4444" : loadFrac > 0.78 ? "#f59e0b" : "#cbd5e1";
  drawSpring(ctx, bx + blockW * 0.5, by + blockH * 0.5, dx, by + blockH * 0.5, 11, 10, springCol, 2.5);

  ctx.fillStyle = slipping ? "#ef4444" : "#64748b";
  ctx.strokeStyle = slipping ? "#fecaca" : "#e2e8f0";
  ctx.lineWidth = 2;
  ctx.fillRect(bx - blockW * 0.5, by, blockW, blockH);
  ctx.strokeRect(bx - blockW * 0.5, by, blockW, blockH);

  ctx.fillStyle = slipping ? "#fef08a" : "#f59e0b";
  ctx.fillRect(bx - blockW * 0.5 + 4, by + blockH - 9, (blockW - 8) * loadFrac, 5);

  ctx.fillStyle = "#ffffff";
  ctx.font = "700 12px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText(slipping ? "SLIP!" : "STUCK", bx, by + 20);
  ctx.font = "11px system-ui, sans-serif";
  ctx.fillStyle = "#e2e8f0";
  ctx.fillText(`F=${force.toFixed(2)} N`, bx, by + 33);

  if (vel > 0.05) {
    const arrowLen = Math.min(90, vel * 24);
    ctx.strokeStyle = "#fde047";
    ctx.lineWidth = 3;
    ctx.beginPath();
    ctx.moveTo(bx + blockW * 0.5 + 6, by + 12);
    ctx.lineTo(bx + blockW * 0.5 + 6 + arrowLen, by + 12);
    ctx.stroke();
  }
}

function drawChainApparatus(ctx, w, trackY, plateY, r, blocks, count) {
  const margin = 46;
  const span = w - margin * 2;
  const spacing = span / Math.max(1, count - 1);
  const blockW = Math.min(34, spacing * 0.62);
  const blockH = 38;
  const by = trackY - blockH;

  let meanPos = 0;
  for (let i = 0; i < count; i++) meanPos += blocks[i * 5];
  meanPos /= count;

  const screenX = [];
  for (let i = 0; i < count; i++) {
    screenX.push(margin + i * spacing + (blocks[i * 5] - meanPos) * 18);
  }

  for (let i = 0; i + 1 < count; i++) {
    const slipPair = blocks[i * 5 + 4] > 0.5 || blocks[(i + 1) * 5 + 4] > 0.5;
    drawSpring(
      ctx,
      screenX[i] + blockW * 0.5,
      by + blockH * 0.5,
      screenX[i + 1] - blockW * 0.5,
      by + blockH * 0.5,
      6,
      5,
      slipPair ? "#f97316" : "#64748b",
      1.6,
    );
  }

  for (let i = 0; i < count; i++) {
    const force = blocks[i * 5 + 2];
    const fs = blocks[i * 5 + 3];
    const slipping = blocks[i * 5 + 4] > 0.5;
    const frac = Math.max(0, Math.min(1, force / Math.max(fs, 1e-6)));
    const anchorX = Math.max(28, Math.min(w - 28, margin + i * spacing + (r.driverPos - meanPos) * 18));

    drawSpring(
      ctx,
      anchorX,
      plateY + 8,
      screenX[i],
      by,
      7,
      4,
      slipping ? "#ef4444" : frac > 0.8 ? "#f59e0b" : "#38bdf8",
      1.6,
    );

    ctx.fillStyle = slipping ? "#ef4444" : frac > 0.85 ? "#d97706" : "#475569";
    ctx.strokeStyle = slipping ? "#fef08a" : "#cbd5e1";
    ctx.lineWidth = 1.5;
    ctx.fillRect(screenX[i] - blockW * 0.5, by, blockW, blockH);
    ctx.strokeRect(screenX[i] - blockW * 0.5, by, blockW, blockH);

    ctx.fillStyle = "#fde047";
    ctx.fillRect(screenX[i] - blockW * 0.5 + 3, by + blockH - 7, (blockW - 6) * frac, 4);
  }
}

function drawForceHistoryPlot(ctx, w, h, mechTop, mechH, snap, count) {
  const r = snap.readouts;
  const plotX = 54;
  const plotY = mechTop + mechH + 22;
  const plotW = w - plotX - 18;
  const plotH = h - plotY - 26;

  ctx.fillStyle = "#111927";
  ctx.fillRect(plotX, plotY, plotW, plotH);
  ctx.strokeStyle = "#243247";
  ctx.strokeRect(plotX, plotY, plotW, plotH);

  const fsRef = r.staticFriction || 2.4;
  const fdRef = r.dynamicFriction || 1.0;
  const fMin = Math.min(-0.8, 2 * fdRef - fsRef - 0.5);
  const fMax = fsRef * 1.22;
  const yOfForce = (f) => plotY + plotH * (1 - (f - fMin) / (fMax - fMin));

  const yFs = yOfForce(fsRef);
  const yRes = yOfForce(2 * fdRef - fsRef);
  ctx.save();
  ctx.setLineDash([5, 4]);
  ctx.lineWidth = 1.2;
  ctx.strokeStyle = "#ef4444";
  ctx.beginPath();
  ctx.moveTo(plotX, yFs);
  ctx.lineTo(plotX + plotW, yFs);
  ctx.stroke();
  ctx.strokeStyle = "#38bdf8";
  ctx.beginPath();
  ctx.moveTo(plotX, yRes);
  ctx.lineTo(plotX + plotW, yRes);
  ctx.stroke();
  ctx.restore();

  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "right";
  ctx.fillStyle = "#fca5a5";
  ctx.fillText(`Fs ${fsRef.toFixed(1)}`, plotX - 5, yFs + 4);
  ctx.fillStyle = "#7dd3fc";
  ctx.fillText("2Fd−Fs", plotX - 5, yRes + 4);

  const histLen = snap.historyLen;
  const hist = snap.history;
  if (histLen > 1) {
    ctx.fillStyle = "rgba(239, 68, 68, 0.45)";
    for (let i = 0; i < histLen; i++) {
      const vel = hist[i * 4 + 2];
      if (vel > 0.02) {
        const px = plotX + (i / (histLen - 1)) * plotW;
        const bh = Math.min(plotH * 0.65, vel * 24);
        ctx.fillRect(px - 1, plotY + plotH - bh, 2.5, bh);
      }
    }
    ctx.strokeStyle = "#fbbf24";
    ctx.lineWidth = 2;
    ctx.beginPath();
    for (let i = 0; i < histLen; i++) {
      const px = plotX + (i / (histLen - 1)) * plotW;
      const py = Math.max(plotY, Math.min(plotY + plotH, yOfForce(hist[i * 4 + 1])));
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.stroke();
  }

  ctx.fillStyle = "#94a3b8";
  ctx.textAlign = "left";
  ctx.fillText(
    count === 1
      ? "Spring force F(t) sawtooth & slip velocity spikes (red)"
      : "Peak chain spring force F_max(t) & rupture velocity spikes (red)",
    plotX + 8,
    plotY + 15,
  );
  ctx.textAlign = "right";
  ctx.fillText(`t = ${r.timeS.toFixed(1)} s`, plotX + plotW - 8, plotY + plotH + 15);
}

/** Renders the spring-block stick-slip scene (single block or Burridge-Knopoff chain). */
export function renderBlockScene(ctx, w, h, snap) {
  const r = snap.readouts;
  const count = snap.blocksCount;
  const mechTop = 14;
  const mechH = Math.floor(h * 0.5);
  const trackY = mechTop + mechH - 26;
  const plateY = mechTop + 36;

  const worldToX = drawFaultTrack(ctx, w, mechTop, mechH, trackY, plateY, count, r.driverPos);
  if (count === 1 && snap.blocks.length >= 5) {
    drawSingleBlockApparatus(ctx, w, trackY, plateY, r, snap.blocks, worldToX);
  } else if (count > 1) {
    drawChainApparatus(ctx, w, trackY, plateY, r, snap.blocks, count);
  }
  drawForceHistoryPlot(ctx, w, h, mechTop, mechH, snap, count);
}
