// rheology-chart.js — 2D canvas plot of Giordano et al. (2008) log10(μ) vs T
// for basalt and andesite with live core and front temperature markers.

const T_MIN = 1050;
const T_MAX = 1470;
const LOG_MIN = 1.5;
const LOG_MAX = 9.0;

function makeScales(w, h) {
  const padL = 38;
  const padR = 12;
  const padT = 16;
  const padB = 26;
  const pw = w - padL - padR;
  const ph = h - padT - padB;
  const xOf = (t) => padL + ((Math.max(T_MIN, Math.min(T_MAX, t)) - T_MIN) / (T_MAX - T_MIN)) * pw;
  const yOf = (lm) =>
    padT + (1 - (Math.max(LOG_MIN, Math.min(LOG_MAX, lm)) - LOG_MIN) / (LOG_MAX - LOG_MIN)) * ph;
  return { padL, padR, padT, padB, pw, ph, xOf, yOf };
}

function drawChartGrid(ctx, w, h, s) {
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, w, h);

  ctx.strokeStyle = "#ece7de";
  ctx.lineWidth = 1;
  ctx.font = "10px system-ui, sans-serif";
  ctx.fillStyle = "#6c7280";
  ctx.textAlign = "right";
  ctx.textBaseline = "middle";
  for (let dec = 2; dec <= 8; dec += 2) {
    const y = s.yOf(dec);
    ctx.beginPath();
    ctx.moveTo(s.padL, y);
    ctx.lineTo(w - s.padR, y);
    ctx.stroke();
    ctx.fillText(`10^${dec}`, s.padL - 5, y);
  }

  ctx.textAlign = "center";
  ctx.textBaseline = "top";
  for (const t of [1100, 1200, 1300, 1400]) {
    const x = s.xOf(t);
    ctx.beginPath();
    ctx.moveTo(x, s.padT);
    ctx.lineTo(x, h - s.padB);
    ctx.stroke();
    ctx.fillText(`${t}K`, x, h - s.padB + 4);
  }

  ctx.strokeStyle = "#c7bfb2";
  ctx.strokeRect(s.padL, s.padT, s.pw, s.ph);
}

function drawViscosityCurve(ctx, temps, vals, s, color, dashed) {
  ctx.save();
  ctx.strokeStyle = color;
  ctx.lineWidth = 2;
  if (dashed) ctx.setLineDash([4, 3]);
  ctx.beginPath();
  for (let i = 0; i < temps.length; i++) {
    const x = s.xOf(temps[i]);
    const y = s.yOf(vals[i]);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.stroke();
  ctx.restore();
}

function drawTempMarker(ctx, s, tempK, mu, fill, label, above) {
  if (!Number.isFinite(tempK) || tempK < T_MIN || !Number.isFinite(mu) || mu <= 0) return;
  const x = s.xOf(tempK);
  const y = s.yOf(Math.log10(mu));
  ctx.fillStyle = fill;
  ctx.beginPath();
  ctx.arc(x, y, 4.2, 0, Math.PI * 2);
  ctx.fill();
  ctx.strokeStyle = "#ffffff";
  ctx.lineWidth = 1.4;
  ctx.stroke();
  ctx.fillStyle = "#1a1d24";
  ctx.font = "bold 9.5px system-ui, sans-serif";
  ctx.textAlign = x > s.padL + s.pw * 0.72 ? "right" : "left";
  ctx.textBaseline = above ? "bottom" : "top";
  const dx = x > s.padL + s.pw * 0.72 ? -6 : 6;
  const dy = above ? -5 : 6;
  ctx.fillText(label, x + dx, y + dy);
}

export function drawRheologyChart(canvas, r) {
  if (!canvas || !r || !Array.isArray(r.curve_t)) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const w = canvas.width;
  const h = canvas.height;
  const s = makeScales(w, h);

  drawChartGrid(ctx, w, h, s);
  drawViscosityCurve(ctx, r.curve_t, r.curve_log_mu_andesite, s, "#6c5b7b", r.lava !== "andesite" && !r.is_compare);
  drawViscosityCurve(ctx, r.curve_t, r.curve_log_mu_basalt, s, "#d94e1f", r.lava === "andesite" && !r.is_compare);
  drawTempMarker(ctx, s, r.core_temp_k, r.mu_core_pa_s, "#f59e0b", "Core", false);
  drawTempMarker(ctx, s, r.front_temp_k, r.mu_front_pa_s, "#991b1b", "Front", true);

  ctx.font = "10px system-ui, sans-serif";
  ctx.textAlign = "right";
  ctx.textBaseline = "top";
  ctx.fillStyle = "#d94e1f";
  ctx.fillText("Basalt", w - s.padR - 4, s.padT + 4);
  ctx.fillStyle = "#6c5b7b";
  ctx.fillText("Andesite", w - s.padR - 4, s.padT + 16);
}
