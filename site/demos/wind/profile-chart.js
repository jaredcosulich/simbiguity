// profile-chart.js — 2D canvas vertical wind-profile component plotting
// horizontal speed u(z) against height above ground z (crest/center,
// downwind/lee/forest, and analytic neutral log-law reference).

/** Computes chart axes, scales, and polyline coordinates for a profile payload. */
export function computeProfileLayout(readouts, width, height) {
  const pad = { left: 44, right: 16, top: 24, bottom: 30 };
  const plotW = Math.max(40, width - pad.left - pad.right);
  const plotH = Math.max(40, height - pad.top - pad.bottom);

  const zs = Array.isArray(readouts?.profile_z) ? readouts.profile_z : [];
  const center = Array.isArray(readouts?.profile_center) ? readouts.profile_center : [];
  const downwind = Array.isArray(readouts?.profile_downwind) ? readouts.profile_downwind : [];
  const logLaw = Array.isArray(readouts?.profile_log_law) ? readouts.profile_log_law : [];

  const maxZ = zs.length > 0 ? Math.max(...zs, 10) : 120;
  const maxU = Math.max(
    4,
    ...center,
    ...downwind,
    ...logLaw,
  ) * 1.12;

  const xOf = (u) => pad.left + (Math.max(0, u) / maxU) * plotW;
  const yOf = (z) => pad.top + plotH - (Math.max(0, z) / maxZ) * plotH;

  const toPoints = (speeds) =>
    zs.slice(0, speeds.length).map((z, i) => ({ x: xOf(speeds[i]), y: yOf(z) }));

  return {
    pad,
    plotW,
    plotH,
    maxZ,
    maxU,
    xOf,
    yOf,
    series: {
      logLaw: toPoints(logLaw),
      center: toPoints(center),
      downwind: toPoints(downwind),
    },
  };
}

/** Renders the vertical wind-profile chart onto a 2D canvas element. */
export function drawProfileChart(canvas, readouts) {
  if (!canvas || !readouts) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const width = canvas.width || 300;
  const height = canvas.height || 185;
  const layout = computeProfileLayout(readouts, width, height);
  const { pad, plotW, plotH, maxZ, maxU, xOf, yOf, series } = layout;

  ctx.clearRect(0, 0, width, height);
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, width, height);

  // Subtle horizontal & vertical gridlines.
  ctx.strokeStyle = "#e6ecf3";
  ctx.lineWidth = 1;
  ctx.font = "11px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#5a6475";

  for (const zTick of [0, 30, 60, 90, 120]) {
    if (zTick > maxZ + 1) continue;
    const y = yOf(zTick);
    ctx.beginPath();
    ctx.moveTo(pad.left, y);
    ctx.lineTo(pad.left + plotW, y);
    ctx.stroke();
    ctx.textAlign = "right";
    ctx.textBaseline = "middle";
    ctx.fillText(`${zTick} m`, pad.left - 6, y);
  }

  const uStep = maxU > 20 ? 5 : maxU > 10 ? 4 : 2;
  for (let u = 0; u <= maxU + 0.01; u += uStep) {
    const x = xOf(u);
    ctx.beginPath();
    ctx.moveTo(x, pad.top);
    ctx.lineTo(x, pad.top + plotH);
    ctx.stroke();
    ctx.textAlign = "center";
    ctx.textBaseline = "top";
    ctx.fillText(`${Math.round(u)}`, x, pad.top + plotH + 5);
  }

  // Axis frame & bottom label.
  ctx.strokeStyle = "#bcc7d6";
  ctx.strokeRect(pad.left, pad.top, plotW, plotH);
  ctx.textAlign = "center";
  ctx.textBaseline = "bottom";
  ctx.fillStyle = "#3c4657";
  ctx.fillText("Wind speed u(z) (m/s)", pad.left + plotW / 2, height - 2);

  const strokeSeries = (pts, color, dash) => {
    if (pts.length < 2) return;
    ctx.save();
    ctx.strokeStyle = color;
    ctx.lineWidth = 2;
    ctx.setLineDash(dash);
    ctx.beginPath();
    ctx.moveTo(pts[0].x, pts[0].y);
    for (let i = 1; i < pts.length; i++) {
      ctx.lineTo(pts[i].x, pts[i].y);
    }
    ctx.stroke();
    ctx.restore();
  };

  strokeSeries(series.logLaw, "#7a869a", [4, 4]);
  strokeSeries(series.downwind, "#2a9d8f", []);
  strokeSeries(series.center, "#d97706", []);

  // Compact top legend.
  const centerLabel = readouts.scene === "ridge" ? "Crest" : "Center";
  const downLabel = readouts.scene === "forest" ? "Forest" : readouts.scene === "ridge" ? "Lee" : "Downwind";
  const legend = [
    { label: centerLabel, color: "#d97706" },
    { label: downLabel, color: "#2a9d8f" },
    { label: "Log-law", color: "#7a869a" },
  ];
  let lx = pad.left;
  ctx.textAlign = "left";
  ctx.textBaseline = "middle";
  for (const item of legend) {
    ctx.fillStyle = item.color;
    ctx.fillRect(lx, 7, 10, 4);
    ctx.fillStyle = "#2b3545";
    ctx.fillText(item.label, lx + 14, 10);
    lx += 74;
  }
}
