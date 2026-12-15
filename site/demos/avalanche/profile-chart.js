// profile-chart.js — renders the 2D longitudinal mountain chute profile,
// dense granular flow depth, and suspended powder-cloud envelope in the sidebar.

/** Draws the centerline terrain, dense flow, and powder plume profile onto `canvas`. */
export function drawProfileChart(canvas, readouts) {
  if (!canvas || !readouts || !Array.isArray(readouts.profile) || readouts.profile.length < 2) {
    return;
  }
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const w = canvas.width;
  const h = canvas.height;
  const padL = 34;
  const padR = 10;
  const padT = 16;
  const padB = 24;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;

  const prof = readouts.profile;
  const minX = prof[0][0];
  const maxX = prof[prof.length - 1][0];
  let minY = Infinity;
  let maxY = -Infinity;
  for (const row of prof) {
    const bed = row[1];
    const top = bed + row[2] * 3.0 + row[3];
    if (bed < minY) minY = bed;
    if (top > maxY) maxY = top;
  }
  minY = Math.floor((minY - 10) / 20) * 20;
  maxY = Math.ceil((maxY + 20) / 20) * 20;
  const spanX = Math.max(1, maxX - minX);
  const spanY = Math.max(20, maxY - minY);

  const sx = (x) => padL + ((x - minX) / spanX) * plotW;
  const sy = (y) => padT + (1 - (y - minY) / spanY) * plotH;

  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#f4f8fc";
  ctx.fillRect(0, 0, w, h);

  // Subtle horizontal elevation gridlines.
  ctx.strokeStyle = "#dce6f0";
  ctx.lineWidth = 1;
  ctx.fillStyle = "#5c6c7d";
  ctx.font = "10px system-ui, sans-serif";
  ctx.textAlign = "right";
  for (let i = 0; i <= 3; i++) {
    const elev = minY + (spanY * i) / 3;
    const py = sy(elev);
    ctx.beginPath();
    ctx.moveTo(padL, py);
    ctx.lineTo(w - padR, py);
    ctx.stroke();
    ctx.fillText(`${Math.round(elev)}m`, padL - 4, py + 3);
  }

  // Powder cloud envelope (light sky-white backlit haze above dense core).
  ctx.beginPath();
  for (let i = 0; i < prof.length; i++) {
    const px = sx(prof[i][0]);
    const py = sy(prof[i][1] + prof[i][2] * 3.0 + prof[i][3]);
    if (i === 0) ctx.moveTo(px, py);
    else ctx.lineTo(px, py);
  }
  for (let i = prof.length - 1; i >= 0; i--) {
    ctx.lineTo(sx(prof[i][0]), sy(prof[i][1] + prof[i][2] * 3.0));
  }
  ctx.closePath();
  ctx.fillStyle = "rgba(130, 184, 232, 0.42)";
  ctx.fill();

  // Dense granular flow lobe (amplified 3x vertically for chart readability).
  ctx.beginPath();
  for (let i = 0; i < prof.length; i++) {
    const px = sx(prof[i][0]);
    const py = sy(prof[i][1] + prof[i][2] * 3.0);
    if (i === 0) ctx.moveTo(px, py);
    else ctx.lineTo(px, py);
  }
  for (let i = prof.length - 1; i >= 0; i--) {
    ctx.lineTo(sx(prof[i][0]), sy(prof[i][1]));
  }
  ctx.closePath();
  ctx.fillStyle = readouts.preset === "rock" ? "#6d5846" : "#1c6ea4";
  ctx.fill();

  // Mountain bedrock silhouette.
  ctx.beginPath();
  ctx.moveTo(sx(prof[0][0]), padT + plotH);
  for (const row of prof) {
    ctx.lineTo(sx(row[0]), sy(row[1]));
  }
  ctx.lineTo(sx(prof[prof.length - 1][0]), padT + plotH);
  ctx.closePath();
  ctx.fillStyle = "#8a99a8";
  ctx.fill();
  ctx.strokeStyle = "#4b5a69";
  ctx.lineWidth = 1.4;
  ctx.stroke();

  // Bottom axis label & legend.
  ctx.fillStyle = "#505d6e";
  ctx.textAlign = "left";
  ctx.fillText("0 m (Crown)", padL, h - 6);
  ctx.textAlign = "right";
  ctx.fillText(`${Math.round(maxX)} m (Valley)`, w - padR, h - 6);
  ctx.textAlign = "center";
  ctx.fillStyle = "#1c6ea4";
  ctx.fillText("Dense core + powder plume", padL + plotW * 0.5, 11);
}
