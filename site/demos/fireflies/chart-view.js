// Order parameter r(t), lit fraction, and torch frequency chart for the Fireflies demo.

/** Renders the order parameter, collective flash fraction, and optional torch frequency plot. */
export function drawChart(canvas, snap, state) {
  const ctx = canvas.getContext("2d");
  const w = canvas.width;
  const h = canvas.height;
  ctx.fillStyle = "#fafaf7";
  ctx.fillRect(0, 0, w, h);

  const pad = { l: 42, r: 16, t: 24, b: 28 };
  const plotW = w - pad.l - pad.r;
  const plotH = h - pad.t - pad.b;

  // Grid lines
  ctx.strokeStyle = "#e6e4dc";
  ctx.lineWidth = 1;
  ctx.font = "11px ui-monospace, monospace";
  ctx.fillStyle = "#5b6170";
  for (let i = 0; i <= 4; i++) {
    const val = i * 0.25;
    const y = pad.t + plotH * (1 - val);
    ctx.beginPath();
    ctx.moveTo(pad.l, y);
    ctx.lineTo(pad.l + plotW, y);
    ctx.stroke();
    ctx.fillText(val.toFixed(2), 6, y + 3.5);
  }

  const hist = snap.history;
  if (hist.length >= 2) {
    const t0 = hist[0].t;
    const t1 = Math.max(t0 + 1e-3, hist[hist.length - 1].t);
    const xOf = (t) => pad.l + ((t - t0) / (t1 - t0)) * plotW;
    const yOf = (v) => pad.t + plotH * (1 - Math.max(0, Math.min(1, v)));

    // Collective flash fraction area
    ctx.fillStyle = "rgba(132, 204, 22, 0.24)";
    ctx.beginPath();
    ctx.moveTo(xOf(hist[0].t), pad.t + plotH);
    for (const pt of hist) ctx.lineTo(xOf(pt.t), yOf(pt.flashFraction));
    ctx.lineTo(xOf(hist[hist.length - 1].t), pad.t + plotH);
    ctx.closePath();
    ctx.fill();

    // Order parameter r(t) line
    ctx.strokeStyle = "#1d4ed8";
    ctx.lineWidth = 2.2;
    ctx.beginPath();
    hist.forEach((pt, i) => {
      const x = xOf(pt.t);
      const y = yOf(pt.r);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.stroke();

    // Normalized frequency overlay when torch leader is enabled
    if (state.torch) {
      const yFreq = (f) => yOf((f - 0.6) / 0.8);
      const targetHz = 1.0 / state.torchPeriod;
      ctx.save();
      ctx.strokeStyle = "#d97706";
      ctx.setLineDash([4, 4]);
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.moveTo(pad.l, yFreq(targetHz));
      ctx.lineTo(pad.l + plotW, yFreq(targetHz));
      ctx.stroke();
      ctx.restore();

      ctx.strokeStyle = "#b45309";
      ctx.lineWidth = 1.8;
      ctx.beginPath();
      hist.forEach((pt, i) => {
        const x = xOf(pt.t);
        const y = yFreq(pt.meanFreqHz);
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      });
      ctx.stroke();
    }

    ctx.fillStyle = "#5b6170";
    ctx.fillText(`${t0.toFixed(0)}s`, pad.l, h - 8);
    ctx.textAlign = "right";
    ctx.fillText(`${t1.toFixed(1)}s`, pad.l + plotW, h - 8);
    ctx.textAlign = "left";
  }

  // Legend
  ctx.font = "11px system-ui, sans-serif";
  ctx.fillStyle = "#1d4ed8";
  ctx.fillText("— Order r(t)", pad.l, 15);
  ctx.fillStyle = "#4d7c0f";
  ctx.fillText("■ Lit fraction", pad.l + 86, 15);
  if (state.torch) {
    ctx.fillStyle = "#b45309";
    ctx.fillText("— Mean Hz / -- Torch", pad.l + 178, 15);
  }
}
