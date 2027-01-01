// charts.js — 2D canvas diagnostic charts for the six solar-system presets.

function drawDashedHorizontal(ctx, x0, x1, y, color, dash) {
  ctx.strokeStyle = color;
  ctx.setLineDash(dash);
  ctx.beginPath();
  ctx.moveTo(x0, y);
  ctx.lineTo(x1, y);
  ctx.stroke();
  ctx.setLineDash([]);
}

function strokeSeries(ctx, series, xMin, xSpan, padL, pw, yOf, color, lineWidth) {
  ctx.strokeStyle = color;
  ctx.lineWidth = lineWidth;
  ctx.beginPath();
  series.forEach((pt, idx) => {
    const x = padL + ((pt[0] - xMin) / xSpan) * pw;
    const y = yOf(pt);
    if (idx === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  });
  ctx.stroke();
}

export function drawChart(canvas, ro) {
  if (!canvas || !ro) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#070c18";
  ctx.fillRect(0, 0, w, h);

  if (ro.preset === "resonance") {
    drawResonanceChart(ctx, w, h, ro);
  } else if (ro.preset === "showdown") {
    drawShowdownChart(ctx, w, h, ro);
  } else if (ro.preset === "hohmann") {
    drawHohmannChart(ctx, w, h, ro);
  } else if (ro.preset === "trojans") {
    drawTrojansChart(ctx, w, h, ro);
  } else if (ro.preset === "kozai") {
    drawKozaiChart(ctx, w, h, ro);
  } else {
    drawKeplerChart(ctx, w, h, ro);
  }
}

export function drawResonanceChart(ctx, w, h, ro) {
  const padL = 36, padR = 12, padT = 16, padB = 24;
  const pw = w - padL - padR;
  const ph = h - padT - padB;
  ctx.strokeStyle = "#1e293b";
  ctx.lineWidth = 1;
  for (const deg of [0, 90, 180, 270, 360]) {
    const y = padT + ph * (1 - deg / 360);
    ctx.beginPath();
    ctx.moveTo(padL, y);
    ctx.lineTo(w - padR, y);
    ctx.stroke();
    ctx.fillStyle = deg === 180 ? "#f59e0b" : "#94a3b8";
    ctx.font = "10px system-ui, sans-serif";
    ctx.fillText(`${deg}°`, 4, y + 3);
  }
  drawDashedHorizontal(ctx, padL, w - padR, padT + ph * 0.5, "rgba(245, 158, 11, 0.45)", [4, 3]);

  const series = ro.resonanceSeries || [];
  if (series.length >= 2) {
    const xMin = series[0][0];
    const xMax = Math.max(xMin + 1, series[series.length - 1][0]);
    strokeSeries(ctx, series, xMin, xMax - xMin, padL, pw, ([, phi]) => padT + ph * (1 - phi / 360), "#e879f9", 1.8);
    ctx.fillStyle = "#94a3b8";
    ctx.font = "10px system-ui, sans-serif";
    ctx.fillText(`${Math.round(xMin)} yr`, padL, h - 6);
    ctx.fillText(`${Math.round(xMax)} yr`, w - padR - 46, h - 6);
  }
}

export function drawShowdownChart(ctx, w, h, ro) {
  const padL = 42, padR = 12, padT = 18, padB = 26;
  const pw = w - padL - padR;
  const ph = h - padT - padB;
  const minExp = -12, maxExp = -1;
  ctx.strokeStyle = "#1e293b";
  ctx.lineWidth = 1;
  for (const exp of [-12, -9, -6, -3]) {
    const y = padT + ph * (1 - (exp - minExp) / (maxExp - minExp));
    ctx.beginPath();
    ctx.moveTo(padL, y);
    ctx.lineTo(w - padR, y);
    ctx.stroke();
    ctx.fillStyle = "#94a3b8";
    ctx.font = "10px system-ui, sans-serif";
    ctx.fillText(`1e${exp}`, 4, y + 3);
  }
  const series = ro.showdownSeries || [];
  if (series.length >= 2) {
    const xMin = series[0][0];
    const xMax = Math.max(xMin + 1, series[series.length - 1][0]);
    const curves = [
      { idx: 3, color: "#f97316", label: "RK4" },
      { idx: 2, color: "#38bdf8", label: "Leapfrog" },
      { idx: 1, color: "#4ade80", label: "Yoshida4" },
    ];
    for (const c of curves) {
      strokeSeries(
        ctx,
        series,
        xMin,
        xMax - xMin,
        padL,
        pw,
        (pt) => {
          const exp = Math.max(minExp, Math.min(maxExp, Math.log10(Math.max(1e-12, pt[c.idx]))));
          return padT + ph * (1 - (exp - minExp) / (maxExp - minExp));
        },
        c.color,
        1.8,
      );
    }
    ctx.font = "10px system-ui, sans-serif";
    curves.forEach((c, idx) => {
      ctx.fillStyle = c.color;
      ctx.fillText(c.label, padL + idx * 78, 12);
    });
    ctx.fillStyle = "#94a3b8";
    ctx.fillText(`${Math.round(xMax)} yr`, w - padR - 36, h - 7);
  }
}

export function drawKeplerChart(ctx, w, h, ro) {
  const padL = 16, padR = 16, padT = 26;
  const maxV = 65;
  const bars = [
    { label: "Perihelion (fast)", val: ro.mercuryPeriKmS, color: "#f59e0b" },
    { label: "Current speed", val: ro.mercurySpeedKmS, color: "#38bdf8" },
    { label: "Aphelion (slow)", val: ro.mercuryAphKmS, color: "#818cf8" },
  ];
  ctx.font = "11px system-ui, sans-serif";
  bars.forEach((b, i) => {
    const y = padT + i * 48;
    ctx.fillStyle = "#cbd5e1";
    ctx.fillText(`${b.label}: ${b.val.toFixed(2)} km/s`, padL, y);
    const bw = Math.max(4, (b.val / maxV) * (w - padL - padR));
    ctx.fillStyle = "#1e293b";
    ctx.fillRect(padL, y + 6, w - padL - padR, 14);
    ctx.fillStyle = b.color;
    ctx.fillRect(padL, y + 6, bw, 14);
  });
  ctx.fillStyle = "#94a3b8";
  ctx.font = "10px system-ui, sans-serif";
  ctx.fillText(`12-wedge equal-area spread: ${ro.equalAreaSpread.toExponential(2)}`, padL, h - 12);
}

export function drawHohmannChart(ctx, w, h, ro) {
  const pad = 16;
  const prog = ro.hohmannTimeDays > 0
    ? Math.max(0, Math.min(1, 1 - ro.hohmannRemainingDays / ro.hohmannTimeDays))
    : 0;
  ctx.fillStyle = "#cbd5e1";
  ctx.font = "11px system-ui, sans-serif";
  ctx.fillText(
    `Transit progress: ${(prog * 100).toFixed(0)}% (${(ro.hohmannTimeDays - ro.hohmannRemainingDays).toFixed(0)} / ${ro.hohmannTimeDays.toFixed(0)} d)`,
    pad,
    28,
  );
  ctx.fillStyle = "#1e293b";
  ctx.fillRect(pad, 38, w - 2 * pad, 16);
  ctx.fillStyle = "#22d3ee";
  ctx.fillRect(pad, 38, (w - 2 * pad) * prog, 16);

  const dvMax = Math.max(6.5, ro.hohmannTotalKmS * 1.1);
  const w1 = (ro.hohmannDv1KmS / dvMax) * (w - 2 * pad);
  const w2 = (ro.hohmannDv2KmS / dvMax) * (w - 2 * pad);
  ctx.fillStyle = "#cbd5e1";
  ctx.fillText(
    `Δv₁ ${ro.hohmannDv1KmS.toFixed(2)} + Δv₂ ${ro.hohmannDv2KmS.toFixed(2)} = ${ro.hohmannTotalKmS.toFixed(2)} km/s`,
    pad,
    86,
  );
  ctx.fillStyle = "#38bdf8";
  ctx.fillRect(pad, 96, w1, 18);
  ctx.fillStyle = "#f97316";
  ctx.fillRect(pad + w1 + 2, 96, w2, 18);

  ctx.fillStyle = "#94a3b8";
  ctx.font = "10px system-ui, sans-serif";
  ctx.fillText(
    `Heliocentric r = ${ro.craftRadiusAu.toFixed(3)} AU · v = ${ro.craftSpeedKmS.toFixed(2)} km/s`,
    pad,
    146,
  );
  ctx.fillStyle = "#38bdf8";
  ctx.fillText(ro.craftStatus, pad, 168);
}

export function drawTrojansChart(ctx, w, h, ro) {
  const pad = 16;
  const fracBound = ro.trojansTotal > 0 ? ro.trojansBound / ro.trojansTotal : 0;
  const fracEsc = ro.l1Total > 0 ? ro.l1Escaped / ro.l1Total : 0;
  ctx.font = "11px system-ui, sans-serif";

  ctx.fillStyle = "#4ade80";
  ctx.fillText(
    `L4 / L5 Trojans bound: ${ro.trojansBound}/${ro.trojansTotal} (${(fracBound * 100).toFixed(0)}%)`,
    pad,
    34,
  );
  ctx.fillStyle = "#1e293b";
  ctx.fillRect(pad, 44, w - 2 * pad, 18);
  ctx.fillStyle = "#22c55e";
  ctx.fillRect(pad, 44, (w - 2 * pad) * fracBound, 18);

  ctx.fillStyle = "#fb923c";
  ctx.fillText(
    `L1 collinear swarm escaped: ${ro.l1Escaped}/${ro.l1Total} (${(fracEsc * 100).toFixed(0)}%)`,
    pad,
    96,
  );
  ctx.fillStyle = "#1e293b";
  ctx.fillRect(pad, 106, w - 2 * pad, 18);
  ctx.fillStyle = "#f97316";
  ctx.fillRect(pad, 106, (w - 2 * pad) * fracEsc, 18);

  ctx.fillStyle = "#94a3b8";
  ctx.font = "10px system-ui, sans-serif";
  ctx.fillText(`Routh stability: μ_J = ${ro.jupiterMu.toExponential(2)} < 0.03852 (stable)`, pad, 158);
  ctx.fillText(`Sun–Earth L1: ${(ro.sunEarthL1Km / 1e6).toFixed(4)} million km`, pad, 176);
}

export function drawKozaiChart(ctx, w, h, ro) {
  const padL = 34, padR = 32, padT = 20, padB = 24;
  const pw = w - padL - padR;
  const ph = h - padT - padB;

  ctx.strokeStyle = "#1e293b";
  ctx.lineWidth = 1;
  ctx.font = "10px system-ui, sans-serif";
  for (const eTick of [0, 0.25, 0.5, 0.75, 1.0]) {
    const y = padT + ph * (1 - eTick);
    ctx.beginPath();
    ctx.moveTo(padL, y);
    ctx.lineTo(w - padR, y);
    ctx.stroke();
    ctx.fillStyle = "#38bdf8";
    ctx.fillText(eTick.toFixed(2), 4, y + 3);
    ctx.fillStyle = "#c084fc";
    ctx.fillText(`${Math.round(eTick * 90)}°`, w - padR + 4, y + 3);
  }

  const predE = Number.isFinite(ro.kozaiPredictedEMax) ? ro.kozaiPredictedEMax : 0;
  if (predE > 0.001) {
    const yPred = padT + ph * (1 - Math.min(1, predE));
    drawDashedHorizontal(ctx, padL, w - padR, yPred, "rgba(245, 158, 11, 0.75)", [4, 3]);
    ctx.fillStyle = "#f59e0b";
    ctx.fillText(`e_max ${predE.toFixed(3)}`, padL + 4, Math.max(padT + 9, yPred - 3));
  }

  drawDashedHorizontal(ctx, padL, w - padR, padT + ph * (1 - 39.2315 / 90), "rgba(192, 132, 252, 0.45)", [2, 3]);

  const series = ro.kozaiSeries || [];
  if (series.length >= 2) {
    const xMin = series[0][0];
    const xMax = Math.max(xMin + 1, series[series.length - 1][0]);
    strokeSeries(ctx, series, xMin, xMax - xMin, padL, pw, ([, e]) => padT + ph * (1 - Math.max(0, Math.min(1, e))), "#38bdf8", 1.8);
    strokeSeries(ctx, series, xMin, xMax - xMin, padL, pw, ([, , i]) => padT + ph * (1 - Math.max(0, Math.min(90, i)) / 90), "#c084fc", 1.5);
    ctx.fillStyle = "#94a3b8";
    ctx.fillText(`${Math.round(xMin)} yr`, padL, h - 6);
    ctx.fillText(`${Math.round(xMax)} yr`, w - padR - 42, h - 6);
  }

  ctx.fillStyle = "#38bdf8";
  ctx.fillText("e(t)", padL, 12);
  ctx.fillStyle = "#c084fc";
  ctx.fillText("i(t)", padL + 36, 12);
  ctx.fillStyle = "#f59e0b";
  ctx.fillText("e_max", padL + 72, 12);
}
