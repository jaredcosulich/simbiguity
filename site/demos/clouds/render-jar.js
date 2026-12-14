import { drawGridBox, setupCanvas } from "./draw-utils.js";

export function drawJarVessel(canvas, data, state) {
  const { ctx, w, h } = setupCanvas(canvas);
  const s = data.summary;

  // Soft studio backdrop
  ctx.fillStyle = "#f8fafc";
  ctx.fillRect(0, 0, w, h);

  // Jar geometry (left-centre), vapour pressure gauge on right
  const jx = w * 0.36;
  const jw = Math.min(185, w * 0.44);
  const jTop = 44;
  const jBot = h - 34;
  const jh = jBot - jTop;
  const waterH = 52;

  // Headspace humidity tint
  const humAlpha = 0.06 + 0.24 * s.relativeHumidity;
  ctx.fillStyle = `rgba(14, 165, 233, ${humAlpha.toFixed(2)})`;
  ctx.fillRect(jx - jw / 2 + 4, jTop + 14, jw - 8, jh - waterH - 14);

  // Liquid water pool at bottom (warmer water = warmer tint)
  const warmFrac = Math.min(1, Math.max(0, (state.jarWaterTempC - 5) / 40));
  const poolGrad = ctx.createLinearGradient(0, jBot - waterH, 0, jBot);
  poolGrad.addColorStop(0, warmFrac > 0.55 ? "#38bdf8" : "#0ea5e9");
  poolGrad.addColorStop(1, warmFrac > 0.55 ? "#0284c7" : "#0369a1");
  ctx.fillStyle = poolGrad;
  ctx.fillRect(jx - jw / 2 + 4, jBot - waterH, jw - 8, waterH - 4);

  // Warmth glow under jar if water is warm
  if (state.jarWaterTempC > state.jarLidTempC + 2) {
    ctx.fillStyle = "rgba(234, 88, 12, 0.22)";
    ctx.fillRect(jx - jw * 0.42, jBot + 3, jw * 0.84, 7);
    ctx.fillStyle = "#c2410c";
    ctx.font = "600 10px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(`Warm base (${state.jarWaterTempC.toFixed(0)} °C)`, jx, jBot + 22);
  } else {
    ctx.fillStyle = "#5b6170";
    ctx.font = "10px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(`Water ${state.jarWaterTempC.toFixed(0)} °C`, jx, jBot + 20);
  }

  // Rising Magnus evaporation arrows
  const evapStrength = Math.min(1, Math.max(0, s.evaporationRateGPerH / 0.15));
  if (evapStrength > 0.02) {
    ctx.strokeStyle = `rgba(234, 88, 12, ${(0.35 + 0.6 * evapStrength).toFixed(2)})`;
    ctx.fillStyle = ctx.strokeStyle;
    ctx.lineWidth = 1.6;
    for (const dx of [-38, 0, 38]) {
      const ax = jx + dx;
      const y0 = jBot - waterH - 6;
      const y1 = y0 - 26 - 24 * evapStrength;
      ctx.beginPath();
      ctx.moveTo(ax, y0);
      ctx.lineTo(ax, y1);
      ctx.stroke();
      ctx.beginPath();
      ctx.moveTo(ax, y1 - 5);
      ctx.lineTo(ax - 3.5, y1 + 2);
      ctx.lineTo(ax + 3.5, y1 + 2);
      ctx.closePath();
      ctx.fill();
    }
  }

  // Glass jar walls
  ctx.strokeStyle = "#475569";
  ctx.lineWidth = 3;
  ctx.strokeRect(jx - jw / 2, jTop + 12, jw, jh - 12);

  // Metal / cool lid
  const coldFrac = Math.min(1, Math.max(0, (25 - state.jarLidTempC) / 20));
  ctx.fillStyle = coldFrac > 0.35 ? "#7dd3fc" : "#94a3b8";
  ctx.fillRect(jx - jw / 2 - 6, jTop, jw + 12, 16);
  ctx.strokeStyle = "#334155";
  ctx.lineWidth = 1.5;
  ctx.strokeRect(jx - jw / 2 - 6, jTop, jw + 12, 16);
  ctx.fillStyle = "#0f172a";
  ctx.font = "600 10.5px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText(`Lid ${state.jarLidTempC.toFixed(0)} °C`, jx, jTop - 8);

  // Condensation mist & droplets hanging from the underside of the cold lid!
  if (s.lidMisting || s.lidCondensateG > 1e-4) {
    const mg = s.lidCondensateG * 1000;
    const dropR = Math.min(4.8, 1.6 + Math.sqrt(mg) * 0.24);
    ctx.fillStyle = "rgba(186, 230, 253, 0.72)";
    ctx.fillRect(jx - jw / 2 + 4, jTop + 15, jw - 8, 9);
    ctx.fillStyle = "#0284c7";
    const count = Math.max(5, Math.min(13, Math.round(5 + mg / 15)));
    for (let i = 0; i < count; i++) {
      const dx = -jw * 0.4 + (i / (count - 1)) * jw * 0.8;
      const dy = (i % 2 === 0 ? 1 : 0.65) * (dropR + 1.5);
      ctx.beginPath();
      ctx.arc(jx + dx, jTop + 21 + dy, dropR, 0, Math.PI * 2);
      ctx.fill();
    }
  }

  // Headspace RH badge inside jar (positioned clearly above evaporation arrows)
  ctx.fillStyle = "#0f172a";
  ctx.font = "700 14px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText(`RH ${(s.relativeHumidity * 100).toFixed(1)}%`, jx, jTop + jh * 0.33);
  ctx.fillStyle = "#334155";
  ctx.font = "11px system-ui, sans-serif";
  ctx.fillText(`e = ${s.vapourPressureHpa.toFixed(1)} hPa`, jx, jTop + jh * 0.33 + 16);

  // Right-side vapour pressure bar comparison: e_s(water), e (air), e_s(lid)
  const gx = Math.round(w * 0.68);
  const gw = Math.max(88, w - gx - 18);
  const gTop = 52;
  const gH = jBot - gTop;
  const pMax = Math.max(50, s.esWaterHpa, s.saturationPressureHpa, s.esLidHpa) * 1.1;

  ctx.fillStyle = "#475569";
  ctx.font = "600 10.5px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText("Vapour pressure (hPa)", gx, gTop - 12);

  const bars = [
    { label: "e_s(water)", val: s.esWaterHpa, color: "#ea580c" },
    { label: "e (jar air)", val: s.vapourPressureHpa, color: "#0284c7" },
    { label: "e_s(lid)", val: s.esLidHpa, color: "#0f766e" },
  ];
  const barW = Math.min(34, (gw - 16) / 3);
  bars.forEach((b, i) => {
    const bx = gx + i * (barW + 10);
    const bh = Math.max(2, (b.val / pMax) * (gH - 28));
    const by = gTop + gH - 22 - bh;
    ctx.fillStyle = b.color;
    ctx.fillRect(bx, by, barW, bh);
    ctx.fillStyle = "#1e293b";
    ctx.font = "600 9.5px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(b.val.toFixed(1), bx + barW / 2, by - 4);
    ctx.fillStyle = "#5b6170";
    ctx.font = "9px system-ui, sans-serif";
    ctx.fillText(b.label, bx + barW / 2, gTop + gH - 6);
  });
}

export function drawJarChart(canvas, data) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 46, r: 46, t: 18, b: 34 };
  const { pw, ph } = drawGridBox(ctx, pad, w, h, "#fcfcfa");
  const series = data.series;
  if (!series || series.length < 2) return;

  const s = data.summary;
  const tMax = series[series.length - 1].minutes || 45;
  const maxE = Math.max(30, s.esWaterHpa, s.saturationPressureHpa, s.esLidHpa) * 1.1;
  const maxMg = Math.max(20, ...series.map((p) => p.lidCondensateG * 1000)) * 1.15;

  const xOf = (m) => pad.l + (m / tMax) * pw;
  const yOfRh = (rh) => pad.t + ph * (1 - rh);
  const yOfE = (e) => pad.t + ph * (1 - e / maxE);
  const yOfMg = (mg) => pad.t + ph * (1 - mg / maxMg);

  // Horizontal grid (0..100% RH)
  ctx.font = "10px system-ui, sans-serif";
  for (let pct = 0; pct <= 100; pct += 25) {
    const y = yOfRh(pct / 100);
    ctx.beginPath();
    ctx.moveTo(pad.l, y);
    ctx.lineTo(pad.l + pw, y);
    ctx.strokeStyle = "#eceae2";
    ctx.lineWidth = 0.8;
    ctx.stroke();
    ctx.fillStyle = "#0284c7";
    ctx.textAlign = "right";
    ctx.fillText(`${pct}%`, pad.l - 6, y + 3.5);
  }

  // Lid mist shaded area
  ctx.beginPath();
  ctx.moveTo(xOf(series[0].minutes), pad.t + ph);
  series.forEach((p) => ctx.lineTo(xOf(p.minutes), yOfMg(p.lidCondensateG * 1000)));
  ctx.lineTo(xOf(series[series.length - 1].minutes), pad.t + ph);
  ctx.closePath();
  ctx.fillStyle = "rgba(15, 118, 110, 0.16)";
  ctx.fill();

  // Dashed threshold line for e_s(lid) on vapour-pressure scale
  const yLid = yOfE(s.esLidHpa);
  ctx.beginPath();
  ctx.moveTo(pad.l, yLid);
  ctx.lineTo(pad.l + pw, yLid);
  ctx.strokeStyle = "rgba(15, 118, 110, 0.55)";
  ctx.lineWidth = 1.2;
  ctx.setLineDash([4, 4]);
  ctx.stroke();
  ctx.setLineDash([]);
  ctx.fillStyle = "#0f766e";
  ctx.font = "600 9.5px system-ui, sans-serif";
  ctx.textAlign = "right";
  ctx.fillText(`e_s(lid) ${s.esLidHpa.toFixed(1)} hPa`, pad.l + pw - 6, Math.max(pad.t + 11, yLid - 4));

  // Vapour pressure curve (orange)
  ctx.beginPath();
  series.forEach((p, i) => {
    const x = xOf(p.minutes);
    const y = yOfE(p.vapourPressureHpa);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  });
  ctx.strokeStyle = "#ea580c";
  ctx.lineWidth = 2.0;
  ctx.stroke();

  // Relative humidity curve (sky blue)
  ctx.beginPath();
  series.forEach((p, i) => {
    const x = xOf(p.minutes);
    const y = yOfRh(p.relativeHumidity);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  });
  ctx.strokeStyle = "#0284c7";
  ctx.lineWidth = 2.5;
  ctx.stroke();

  // Lid condensate outline (teal)
  ctx.beginPath();
  series.forEach((p, i) => {
    const x = xOf(p.minutes);
    const y = yOfMg(p.lidCondensateG * 1000);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  });
  ctx.strokeStyle = "#0f766e";
  ctx.lineWidth = 1.8;
  ctx.stroke();

  // X-axis minutes
  ctx.fillStyle = "#5b6170";
  ctx.font = "10px system-ui, sans-serif";
  ctx.textAlign = "center";
  for (let m = 0; m <= tMax; m += 15) {
    ctx.fillText(`${m} min`, xOf(m), h - 13);
  }

  // Right axis: vapour pressure max
  ctx.textAlign = "left";
  ctx.fillStyle = "#ea580c";
  ctx.fillText(`${Math.round(maxE)}`, pad.l + pw + 5, pad.t + 8);
  ctx.fillText("hPa", pad.l + pw + 5, pad.t + 20);
  ctx.fillStyle = "#0f766e";
  ctx.fillText(`${Math.round(maxMg)} mg`, pad.l + pw + 5, pad.t + ph - 6);
}
