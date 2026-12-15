// profile-chart.js — 2D canvas altitude-vs-spectral-emission profile chart
// plotting 557.7 nm O (green), 630.0 nm O (crimson), and 427.8 nm N2+ (violet).

/**
 * Draws the live thermospheric altitude vs spectral emission rate chart.
 * @param {HTMLCanvasElement} canvas
 * @param {object} r Readout JSON from `AuroraScene.readouts()`.
 */
export function drawProfileChart(canvas, r) {
  if (!canvas || !r || !Array.isArray(r.profile) || r.profile.length < 2) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const W = canvas.width;
  const H = canvas.height;
  ctx.clearRect(0, 0, W, H);

  // Dark nocturnal instrument background.
  ctx.fillStyle = "#0b1322";
  ctx.fillRect(0, 0, W, H);

  const padL = 40;
  const padR = 12;
  const padT = 14;
  const padB = 26;
  const plotW = W - padL - padR;
  const plotH = H - padT - padB;

  const altMin = 85;
  const altMax = 355;
  const yOf = (alt) => padT + plotH * (1 - (alt - altMin) / (altMax - altMin));

  let maxVal = 0.05;
  for (const [, g, red, v] of r.profile) {
    if (g > maxVal) maxVal = g;
    if (red > maxVal) maxVal = red;
    if (v > maxVal) maxVal = v;
  }
  const xOf = (val) => padL + plotW * Math.min(1, val / (maxVal * 1.08));

  // Horizontal altitude grid lines + quenching boundary around 180 km.
  ctx.strokeStyle = "rgba(148, 178, 214, 0.16)";
  ctx.lineWidth = 1;
  ctx.font = "10px system-ui, sans-serif";
  ctx.fillStyle = "#92a9c6";
  ctx.textAlign = "right";
  ctx.textBaseline = "middle";
  for (const alt of [100, 150, 200, 250, 300, 350]) {
    const y = yOf(alt);
    ctx.beginPath();
    ctx.moveTo(padL, y);
    ctx.lineTo(W - padR, y);
    ctx.stroke();
    ctx.fillText(`${alt}`, padL - 5, y);
  }

  // Dashed collisional quenching reference line at 180 km.
  const yQuench = yOf(180);
  ctx.save();
  ctx.setLineDash([3, 3]);
  ctx.strokeStyle = "rgba(255, 110, 110, 0.42)";
  ctx.beginPath();
  ctx.moveTo(padL, yQuench);
  ctx.lineTo(W - padR, yQuench);
  ctx.stroke();
  ctx.restore();
  ctx.fillStyle = "rgba(255, 155, 155, 0.78)";
  ctx.textAlign = "right";
  ctx.fillText("O(¹D) quenched ↓", W - padR - 2, yQuench + 9);

  // Plot each spectral line curve.
  const series = [
    { idx: 3, color: "#9c6bff", fill: "rgba(156, 107, 255, 0.16)", label: "427.8 nm" },
    { idx: 1, color: "#4af270", fill: "rgba(74, 242, 112, 0.18)", label: "557.7 nm" },
    { idx: 2, color: "#ff4f5e", fill: "rgba(255, 79, 94, 0.18)", label: "630.0 nm" },
  ];

  for (const s of series) {
    ctx.beginPath();
    ctx.moveTo(padL, yOf(r.profile[0][0]));
    for (const row of r.profile) {
      ctx.lineTo(xOf(row[s.idx]), yOf(row[0]));
    }
    ctx.lineTo(padL, yOf(r.profile[r.profile.length - 1][0]));
    ctx.closePath();
    ctx.fillStyle = s.fill;
    ctx.fill();

    ctx.beginPath();
    r.profile.forEach((row, i) => {
      const px = xOf(row[s.idx]);
      const py = yOf(row[0]);
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    });
    ctx.strokeStyle = s.color;
    ctx.lineWidth = 2;
    ctx.stroke();
  }

  // Axis labels & legend.
  ctx.fillStyle = "#9ab0cc";
  ctx.textAlign = "left";
  ctx.textBaseline = "bottom";
  ctx.fillText("km", 4, padT + 10);

  const legendY = H - 6;
  const legendItems = [
    ["#4af270", "557.7 O"],
    ["#ff4f5e", "630.0 O"],
    ["#9c6bff", "427.8 N₂⁺"],
  ];
  let lx = padL;
  ctx.font = "10px system-ui, sans-serif";
  for (const [col, txt] of legendItems) {
    ctx.fillStyle = col;
    ctx.fillRect(lx, legendY - 7, 8, 3);
    ctx.fillStyle = "#c8d7eb";
    ctx.fillText(txt, lx + 11, legendY);
    lx += 74;
  }
}
