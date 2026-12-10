// Interactive neural stimulus track + HRF / Balloon BOLD timeline plotter.
// Split out of charts.js so each drawing stage stays compact and readable.

import { drawPolyline, PALETTE, prepCanvas } from "./charts.js";

function drawStimulusTrack(ctx, layout, state, durationS, xOf) {
  const { pad, plotW, trackH, plotTop, plotH, h } = layout;

  ctx.fillStyle = PALETTE.trackBg;
  ctx.fillRect(pad.left, pad.top, plotW, trackH);
  ctx.strokeStyle = PALETTE.grid;
  ctx.strokeRect(pad.left, pad.top, plotW, trackH);

  ctx.fillStyle = PALETTE.muted;
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "right";
  ctx.fillText("Neural", pad.left - 8, pad.top + 19);
  ctx.fillText("input", pad.left - 8, pad.top + 32);

  // Vertical time ticks across track + plot
  ctx.strokeStyle = PALETTE.grid;
  ctx.lineWidth = 1;
  for (let t = 0; t <= durationS; t += 5) {
    const x = xOf(t);
    ctx.beginPath();
    ctx.moveTo(x, pad.top);
    ctx.lineTo(x, pad.top + trackH);
    ctx.moveTo(x, plotTop);
    ctx.lineTo(x, plotTop + plotH);
    ctx.stroke();

    ctx.fillStyle = PALETTE.muted;
    ctx.font = "11px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(`${t} s`, x, h - 8);
  }

  if (state.mode === "block") {
    const x0 = xOf(state.blockStart);
    const x1 = xOf(Math.min(durationS, state.blockStart + state.blockDuration));
    ctx.fillStyle = "rgba(27, 31, 39, 0.16)";
    ctx.fillRect(x0, pad.top + 8, x1 - x0, trackH - 16);
    ctx.strokeStyle = PALETTE.stimulus;
    ctx.lineWidth = 2;
    ctx.strokeRect(x0, pad.top + 8, x1 - x0, trackH - 16);
    ctx.fillStyle = PALETTE.stimulus;
    ctx.font = "600 11px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(
      `Sustained block (${state.blockStart.toFixed(0)}–${(state.blockStart + state.blockDuration).toFixed(0)} s)`,
      (x0 + x1) * 0.5,
      pad.top + 26,
    );
    return;
  }

  for (const ev of state.events) {
    const x = xOf(ev);
    ctx.strokeStyle = PALETTE.stimulus;
    ctx.lineWidth = 2.5;
    ctx.beginPath();
    ctx.moveTo(x, pad.top + trackH - 6);
    ctx.lineTo(x, pad.top + 10);
    ctx.stroke();

    ctx.fillStyle = PALETTE.stimulus;
    ctx.beginPath();
    ctx.arc(x, pad.top + 10, 4, 0, Math.PI * 2);
    ctx.fill();

    ctx.font = "600 10px system-ui, sans-serif";
    ctx.textAlign = "left";
    ctx.fillText(`${ev.toFixed(1)}s`, x + 7, pad.top + 22);
  }
  if (state.events.length === 0) {
    ctx.fillStyle = PALETTE.muted;
    ctx.font = "italic 12px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(
      "Click anywhere on this track to place a neural event",
      pad.left + plotW * 0.5,
      pad.top + 26,
    );
  }
}

function drawResponseCurves(ctx, layout, { state, dtS, hrfSeries, balloonBoldPct, deconvSeries, xOf }) {
  const { pad, plotW, plotTop, plotH } = layout;

  // Normalise canonical HRF to peak-comparable % BOLD scale (~2.2% for a unit event)
  const hrfScale = state.mode === "block" ? 2.4 : 11.5;
  const hrfPct = hrfSeries.map((v) => v * hrfScale);

  let yMax = 2.5;
  let yMin = -0.6;
  for (const v of hrfPct) {
    if (v > yMax) yMax = v;
    if (v < yMin) yMin = v;
  }
  for (const v of balloonBoldPct) {
    if (v > yMax) yMax = v;
    if (v < yMin) yMin = v;
  }
  yMax = Math.ceil(yMax * 1.15 * 2) / 2;
  yMin = Math.floor(Math.min(yMin * 1.25, -0.5) * 2) / 2;

  const yOf = (val) => plotTop + ((yMax - val) / (yMax - yMin)) * plotH;

  // Horizontal zero baseline + ticks
  const zeroY = yOf(0);
  ctx.strokeStyle = PALETTE.axis;
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(pad.left, zeroY);
  ctx.lineTo(pad.left + plotW, zeroY);
  ctx.stroke();

  ctx.fillStyle = PALETTE.muted;
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "right";
  for (const tick of [yMax, yMax * 0.5, 0, yMin]) {
    const ty = yOf(tick);
    ctx.fillText(`${tick >= 0 ? "+" : ""}${tick.toFixed(1)}%`, pad.left - 8, ty + 4);
  }

  const n = hrfPct.length;
  const xs = new Array(n);
  const hrfYs = new Array(n);
  const boldYs = new Array(n);
  for (let i = 0; i < n; i++) {
    xs[i] = xOf(i * dtS);
    hrfYs[i] = yOf(hrfPct[i]);
    boldYs[i] = yOf(balloonBoldPct[i] ?? 0);
  }

  // Shaded area under canonical HRF
  if (n > 1) {
    ctx.save();
    ctx.fillStyle = PALETTE.hrfFill;
    ctx.beginPath();
    ctx.moveTo(xs[0], zeroY);
    for (let i = 0; i < n; i++) ctx.lineTo(xs[i], hrfYs[i]);
    ctx.lineTo(xs[n - 1], zeroY);
    ctx.closePath();
    ctx.fill();
    ctx.restore();
  }

  // Optional deconvolved neural estimate
  if (state.showDeconvolution && deconvSeries && deconvSeries.length > 1) {
    let maxD = 1e-6;
    for (const v of deconvSeries) maxD = Math.max(maxD, Math.abs(v));
    const dYs = deconvSeries.map((v) => yOf((v / maxD) * yMax * 0.72));
    drawPolyline(ctx, xs.slice(0, dYs.length), dYs, PALETTE.deconv, 1.75, [5, 4]);
  }

  drawPolyline(ctx, xs, boldYs, PALETTE.balloonBold, 2, [6, 3]);
  drawPolyline(ctx, xs, hrfYs, PALETTE.hrf, 2.5);

  return { hrfScale, yOf };
}

function drawPeakAnnotations(ctx, layout, { state, peakInfo, hrfScale, xOf, yOf }) {
  if (!peakInfo || peakInfo.peakVal <= 1e-4) return;
  const { w, plotTop, plotH } = layout;

  const px = xOf(peakInfo.peakTime);
  const py = yOf(peakInfo.peakVal * hrfScale);
  ctx.fillStyle = PALETTE.hrf;
  ctx.beginPath();
  ctx.arc(px, py, 4, 0, Math.PI * 2);
  ctx.fill();
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = px > w - 130 ? "right" : "left";
  const onsetRef = state.mode === "block" ? state.blockStart : (state.events[0] ?? 0);
  const lag = peakInfo.peakTime - onsetRef;
  ctx.fillText(
    `Peak ${peakInfo.peakTime.toFixed(1)}s (+${lag.toFixed(1)}s)`,
    px + (px > w - 130 ? -8 : 8),
    Math.max(plotTop + 14, py - 6),
  );

  if (peakInfo.troughVal < -1e-4) {
    const tx = xOf(peakInfo.troughTime);
    const ty = yOf(peakInfo.troughVal * hrfScale);
    ctx.fillStyle = PALETTE.hrf;
    ctx.beginPath();
    ctx.arc(tx, ty, 3.5, 0, Math.PI * 2);
    ctx.fill();
    ctx.font = "11px system-ui, sans-serif";
    ctx.textAlign = tx > w - 140 ? "right" : "left";
    ctx.fillText(
      `Undershoot ${peakInfo.troughTime.toFixed(1)}s`,
      tx + (tx > w - 140 ? -8 : 8),
      Math.min(plotTop + plotH - 4, ty + 14),
    );
  }
}

/**
 * Draws the interactive stimulus track + HRF & Balloon BOLD response beneath it.
 * Returns the plot x-mapping `{ padLeft, plotWidth, durationS }` so click events
 * map cleanly back to seconds.
 */
export function drawTimelineChart(canvas, {
  state,
  durationS,
  dtS,
  hrfSeries,
  balloonBoldPct,
  deconvSeries,
  peakInfo,
}) {
  const { ctx, w, h } = prepCanvas(canvas);
  const pad = { left: 54, right: 20, top: 12, bottom: 28 };
  const trackH = 44;
  const gap = 14;
  const plotTop = pad.top + trackH + gap;
  const plotW = w - pad.left - pad.right;
  const plotH = h - plotTop - pad.bottom;
  const layout = { pad, trackH, plotTop, plotW, plotH, w, h };

  const xOf = (t) => pad.left + (t / durationS) * plotW;

  drawStimulusTrack(ctx, layout, state, durationS, xOf);
  const { hrfScale, yOf } = drawResponseCurves(ctx, layout, {
    state,
    dtS,
    hrfSeries,
    balloonBoldPct,
    deconvSeries,
    xOf,
  });
  drawPeakAnnotations(ctx, layout, { state, peakInfo, hrfScale, xOf, yOf });

  ctx.strokeStyle = "#d5d3cb";
  ctx.lineWidth = 1;
  ctx.strokeRect(pad.left, plotTop, plotW, plotH);

  return { padLeft: pad.left, plotWidth: plotW, durationS, trackTop: pad.top, trackHeight: trackH };
}
