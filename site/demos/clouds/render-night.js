import { drawGridBox, setupCanvas } from "./draw-utils.js";
import { formatClockHour, sampleNightAtHour } from "./readouts.js";

function drawNightSky(ctx, w, groundY, state) {
  // Night sky gradient (brightens slightly near dawn, greyer when overcast)
  const dawnFrac = Math.max(0, (state.inspectHour - 8) / 2);
  const sky = ctx.createLinearGradient(0, 0, 0, groundY);
  if (state.cloudCover > 0.5) {
    sky.addColorStop(0, "#334155");
    sky.addColorStop(1, "#64748b");
  } else {
    sky.addColorStop(0, dawnFrac > 0.2 ? "#1e3a5f" : "#0b132b");
    sky.addColorStop(1, dawnFrac > 0.2 ? "#475569" : "#1c2541");
  }
  ctx.fillStyle = sky;
  ctx.fillRect(0, 0, w, groundY);

  // Stars on clear/partly clear nights
  if (state.cloudCover < 0.7) {
    const starAlpha = (1 - state.cloudCover) * (1 - 0.55 * dawnFrac);
    ctx.fillStyle = `rgba(248, 250, 252, ${starAlpha.toFixed(2)})`;
    for (let i = 0; i < 34; i++) {
      const sx = ((i * 97 + 23) % (w - 20)) + 10;
      const sy = ((i * 53 + 11) % (groundY * 0.55)) + 12;
      const r = i % 5 === 0 ? 1.7 : 1.0;
      ctx.beginPath();
      ctx.arc(sx, sy, r, 0, Math.PI * 2);
      ctx.fill();
    }
  }

  // Overcast blanket layer if cloudy
  if (state.cloudCover > 0.1) {
    ctx.fillStyle = `rgba(148, 163, 184, ${(0.18 + 0.55 * state.cloudCover).toFixed(2)})`;
    ctx.fillRect(0, 0, w, 58);
    ctx.fillStyle = "rgba(241, 245, 249, 0.85)";
    ctx.font = "600 10.5px system-ui, sans-serif";
    ctx.textAlign = "right";
    ctx.fillText(`Cloud blanket (${Math.round(state.cloudCover * 100)}%)`, w - 12, 22);
  }

  // Upward longwave radiative cooling arrows (net outgoing IR)
  const netLw = state.netLongwave * (1 - 0.75 * state.cloudCover);
  if (netLw > 8) {
    const nArrows = Math.max(2, Math.min(5, Math.round(netLw / 20)));
    ctx.strokeStyle = "rgba(248, 113, 113, 0.55)";
    ctx.fillStyle = "rgba(248, 113, 113, 0.55)";
    ctx.lineWidth = 1.4;
    for (let i = 0; i < nArrows; i++) {
      const ax = (w * (i + 1)) / (nArrows + 1);
      ctx.beginPath();
      ctx.moveTo(ax, groundY - 26);
      ctx.lineTo(ax, groundY - 68);
      ctx.stroke();
      ctx.beginPath();
      ctx.moveTo(ax, groundY - 74);
      ctx.lineTo(ax - 4, groundY - 66);
      ctx.lineTo(ax + 4, groundY - 66);
      ctx.closePath();
      ctx.fill();
    }
    ctx.fillStyle = "rgba(252, 165, 165, 0.85)";
    ctx.font = "10px system-ui, sans-serif";
    ctx.textAlign = "left";
    ctx.fillText(`Net IR loss: ${Math.round(netLw)} W/m²`, 12, 48);
  }
}

function drawMeadowAndFog(ctx, w, h, groundY, pt) {
  // Distant tree silhouette + warm meadow lantern (obscured by fog!)
  const drawTree = (tx, scale) => {
    ctx.fillStyle = "#1e293b";
    ctx.fillRect(tx - 3 * scale, groundY - 24 * scale, 6 * scale, 24 * scale);
    ctx.beginPath();
    ctx.arc(tx, groundY - 38 * scale, 18 * scale, 0, Math.PI * 2);
    ctx.fill();
  };
  drawTree(w * 0.76, 1.05);
  drawTree(w * 0.86, 0.75);

  const lx = w * 0.62;
  ctx.fillStyle = "#334155";
  ctx.fillRect(lx - 1.5, groundY - 34, 3, 34);
  const glow = ctx.createRadialGradient(lx, groundY - 36, 2, lx, groundY - 36, 28);
  glow.addColorStop(0, "rgba(253, 224, 71, 0.95)");
  glow.addColorStop(1, "rgba(253, 224, 71, 0)");
  ctx.fillStyle = glow;
  ctx.beginPath();
  ctx.arc(lx, groundY - 36, 28, 0, Math.PI * 2);
  ctx.fill();

  // Radiation fog blanket proportional to fog LWC / optical depth
  const fogDensity = Math.min(0.88, pt.fogLwcGPerM3 * 2.4);
  if (fogDensity > 0.02) {
    const fogGrad = ctx.createLinearGradient(0, groundY - 125, 0, groundY);
    fogGrad.addColorStop(0, "rgba(226, 232, 240, 0)");
    fogGrad.addColorStop(0.35, `rgba(226, 232, 240, ${(fogDensity * 0.65).toFixed(2)})`);
    fogGrad.addColorStop(1, `rgba(241, 245, 249, ${fogDensity.toFixed(2)})`);
    ctx.fillStyle = fogGrad;
    ctx.fillRect(0, groundY - 125, w, 125);
  }

  // Soil & grass meadow strip
  ctx.fillStyle = "#1c1917";
  ctx.fillRect(0, groundY + 12, w, h - groundY - 12);
  ctx.fillStyle = pt.frostMm > 0.005 ? "#3f6212" : "#15803d";
  ctx.fillRect(0, groundY, w, 14);

  // Grass blades
  ctx.strokeStyle = pt.frostMm > 0.005 ? "#84cc16" : "#22c55e";
  ctx.lineWidth = 1.6;
  for (let x = 8; x < w; x += 11) {
    const lean = ((x * 13) % 7) - 3;
    ctx.beginPath();
    ctx.moveTo(x, groundY + 3);
    ctx.lineTo(x + lean, groundY - 14 - (x % 5));
    ctx.stroke();
  }

  // Dew droplets (blue) or hoar frost crystals (white) on grass tips
  if (pt.dewMm > 0.001) {
    const r = Math.min(3.6, 1.3 + pt.dewMm * 14);
    ctx.fillStyle = "#38bdf8";
    for (let x = 10; x < w - 6; x += 18) {
      const lean = ((x * 13) % 7) - 3;
      ctx.beginPath();
      ctx.arc(x + lean, groundY - 13 - (x % 5), r, 0, Math.PI * 2);
      ctx.fill();
    }
  }
  if (pt.frostMm > 0.001) {
    const r = Math.min(3.8, 1.4 + pt.frostMm * 16);
    ctx.fillStyle = "#f0f9ff";
    for (let x = 8; x < w - 6; x += 14) {
      const lean = ((x * 13) % 7) - 3;
      ctx.beginPath();
      ctx.arc(x + lean, groundY - 14 - (x % 5), r, 0, Math.PI * 2);
      ctx.fill();
    }
  }
}

function drawNightStatusBadge(ctx, pt, state) {
  const status =
    pt.fogLwcGPerM3 > 0.03
      ? `Radiation fog (vis ${Math.round(pt.visibilityM)} m)`
      : pt.frostMm > 0.001
        ? `Hoar frost (${pt.frostMm.toFixed(3)} mm)`
        : pt.dewMm > 0.001
          ? `Dew on grass (${pt.dewMm.toFixed(3)} mm)`
          : "Clear & dry (T_surf ≥ T_d)";
  ctx.fillStyle = "rgba(15, 23, 42, 0.72)";
  ctx.fillRect(10, 10, 232, 26);
  ctx.fillStyle = "#f8fafc";
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText(`${formatClockHour(state.inspectHour)} — ${status}`, 18, 27);
}

export function drawNightScene(canvas, data, state) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pt = sampleNightAtHour(data.series, state.inspectHour) || data.summary;
  const groundY = h - 54;
  drawNightSky(ctx, w, groundY, state);
  drawMeadowAndFog(ctx, w, h, groundY, pt);
  drawNightStatusBadge(ctx, pt, state);
}

export function drawNightChart(canvas, data, state) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 46, r: 44, t: 18, b: 34 };
  const { pw, ph } = drawGridBox(ctx, pad, w, h, "#fcfcfa");
  const series = data.series;
  if (!series || series.length < 2) return;

  let tMin = Infinity;
  let tMax = -Infinity;
  let maxLwc = 0.25;
  for (const pt of series) {
    tMin = Math.min(tMin, pt.surfaceTempC, pt.airTempC, pt.dewPointC);
    tMax = Math.max(tMax, pt.surfaceTempC, pt.airTempC, pt.dewPointC);
    maxLwc = Math.max(maxLwc, pt.fogLwcGPerM3);
  }
  tMin = Math.floor(tMin - 2);
  tMax = Math.ceil(tMax + 2);
  const hMax = series[series.length - 1].hour || 10;

  const xOf = (hr) => pad.l + (hr / hMax) * pw;
  const yOfT = (t) => pad.t + ph * (1 - (t - tMin) / Math.max(1, tMax - tMin));
  const yOfLwc = (lwc) => pad.t + ph * (1 - Math.min(1, lwc / (maxLwc * 1.15)));

  // Horizontal grid lines
  ctx.font = "10px system-ui, sans-serif";
  const stepT = tMax - tMin > 16 ? 4 : 2;
  for (let t = Math.ceil(tMin / stepT) * stepT; t <= tMax; t += stepT) {
    const y = yOfT(t);
    ctx.beginPath();
    ctx.moveTo(pad.l, y);
    ctx.lineTo(pad.l + pw, y);
    ctx.strokeStyle = t === 0 ? "rgba(2,132,199,0.45)" : "#eceae2";
    ctx.lineWidth = t === 0 ? 1.3 : 0.8;
    ctx.stroke();
    ctx.fillStyle = "#5b6170";
    ctx.textAlign = "right";
    ctx.fillText(`${t}°C`, pad.l - 6, y + 3.5);
  }

  // Fog LWC filled area (right axis)
  ctx.beginPath();
  ctx.moveTo(xOf(series[0].hour), pad.t + ph);
  series.forEach((pt) => ctx.lineTo(xOf(pt.hour), yOfLwc(pt.fogLwcGPerM3)));
  ctx.lineTo(xOf(series[series.length - 1].hour), pad.t + ph);
  ctx.closePath();
  ctx.fillStyle = "rgba(100, 116, 139, 0.22)";
  ctx.fill();

  // Shade dew/frost region where surface T < dew point
  for (let i = 0; i < series.length - 1; i++) {
    const a = series[i];
    const b = series[i + 1];
    if (a.surfaceTempC < a.dewPointC || b.surfaceTempC < b.dewPointC) {
      ctx.beginPath();
      ctx.moveTo(xOf(a.hour), yOfT(a.dewPointC));
      ctx.lineTo(xOf(b.hour), yOfT(b.dewPointC));
      ctx.lineTo(xOf(b.hour), yOfT(Math.min(b.surfaceTempC, b.dewPointC)));
      ctx.lineTo(xOf(a.hour), yOfT(Math.min(a.surfaceTempC, a.dewPointC)));
      ctx.closePath();
      ctx.fillStyle = a.surfaceTempC < 0 ? "rgba(56, 189, 248, 0.28)" : "rgba(22, 163, 74, 0.16)";
      ctx.fill();
    }
  }

  const strokeCurve = (fn, color, width, dash = []) => {
    ctx.beginPath();
    series.forEach((pt, i) => {
      const x = xOf(pt.hour);
      const y = yOfT(fn(pt));
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.strokeStyle = color;
    ctx.lineWidth = width;
    ctx.setLineDash(dash);
    ctx.stroke();
    ctx.setLineDash([]);
  };

  strokeCurve((p) => p.dewPointC, "#0f766e", 1.9, [5, 4]);
  strokeCurve((p) => p.airTempC, "#1e3a8a", 2.2);
  strokeCurve((p) => p.surfaceTempC, "#16a34a", 2.3);

  // Midnight marker (4 h after 20:00)
  if (hMax >= 4) {
    const mx = xOf(4);
    ctx.beginPath();
    ctx.moveTo(mx, pad.t);
    ctx.lineTo(mx, pad.t + ph);
    ctx.strokeStyle = "rgba(100,116,139,0.5)";
    ctx.setLineDash([3, 3]);
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.fillStyle = "#475569";
    ctx.font = "600 9.5px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText("Midnight", mx, pad.t + 11);
  }

  // Inspected-hour cursor
  const ix = xOf(state.inspectHour);
  ctx.beginPath();
  ctx.moveTo(ix, pad.t);
  ctx.lineTo(ix, pad.t + ph);
  ctx.strokeStyle = "#0284c7";
  ctx.lineWidth = 1.6;
  ctx.stroke();

  // X-axis clock ticks
  ctx.fillStyle = "#5b6170";
  ctx.font = "10px system-ui, sans-serif";
  ctx.textAlign = "center";
  for (let hr = 0; hr <= hMax; hr += 2) {
    const clock = (20 + hr) % 24;
    ctx.fillText(`${String(clock).padStart(2, "0")}:00`, xOf(hr), h - 13);
  }

  // Right axis label for fog LWC
  ctx.textAlign = "left";
  ctx.fillStyle = "#64748b";
  ctx.fillText(`${(maxLwc * 1.15).toFixed(2)}`, pad.l + pw + 5, pad.t + 8);
  ctx.fillText("g/m³", pad.l + pw + 5, pad.t + 20);
  ctx.fillText("0", pad.l + pw + 5, pad.t + ph + 3);
}
