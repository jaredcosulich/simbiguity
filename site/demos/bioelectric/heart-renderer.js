/**
 * Cardiac electrophysiology visualizers: Einthoven's triangle with rotating
 * heart dipole vector, and six-lead frontal ECG strip (P-QRS-T).
 */

import { drawArrow } from "./draw-utils.js";

export function swapLabels(swap) {
  if (swap === "ra-la") {
    return { ra: "LA* (swapped)", la: "RA* (swapped)", ll: "LL", swapped: ["ra", "la"] };
  }
  if (swap === "ra-ll") {
    return { ra: "LL* (swapped)", la: "LA", ll: "RA* (swapped)", swapped: ["ra", "ll"] };
  }
  if (swap === "la-ll") {
    return { ra: "RA", la: "LL* (swapped)", ll: "LA* (swapped)", swapped: ["la", "ll"] };
  }
  return { ra: "RA (Right Arm)", la: "LA (Left Arm)", ll: "LL (Left Leg)", swapped: [] };
}

export function drawEinthovenTriangle(canvas, axisDeg, swap, peak) {
  const ctx = canvas.getContext("2d");
  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);

  const cx = w / 2;
  const cy = h / 2 + 4;
  const R = Math.min(w, h) * 0.36;

  // Torso circle
  ctx.beginPath();
  ctx.arc(cx, cy, R * 1.15, 0, Math.PI * 2);
  ctx.fillStyle = "#fff9f5";
  ctx.fill();
  ctx.strokeStyle = "#dee2e6";
  ctx.lineWidth = 1.5;
  ctx.stroke();

  // Subtle hexaxial compass lines every 30 deg
  ctx.save();
  ctx.strokeStyle = "#e9ecef";
  ctx.lineWidth = 1;
  for (let deg = 0; deg < 180; deg += 30) {
    const rad = (deg * Math.PI) / 180;
    ctx.beginPath();
    ctx.moveTo(cx - Math.cos(rad) * R * 1.12, cy - Math.sin(rad) * R * 1.12);
    ctx.lineTo(cx + Math.cos(rad) * R * 1.12, cy + Math.sin(rad) * R * 1.12);
    ctx.stroke();
  }
  ctx.restore();

  // Vertices: RA (-150°), LA (-30°), LL (+90°) in screen coords (+X right, +Y down)
  const ra = { x: cx - R * (Math.sqrt(3) / 2), y: cy - R * 0.5 };
  const la = { x: cx + R * (Math.sqrt(3) / 2), y: cy - R * 0.5 };
  const ll = { x: cx, y: cy + R };

  const edges = [
    { a: ra, b: la, label: `Lead I (${peak.leadI.toFixed(2)} mV)`, val: peak.leadI, offX: 0, offY: -14 },
    { a: ra, b: ll, label: `Lead II (${peak.leadII.toFixed(2)} mV)`, val: peak.leadII, offX: -48, offY: 14 },
    { a: la, b: ll, label: `Lead III (${peak.leadIII.toFixed(2)} mV)`, val: peak.leadIII, offX: 52, offY: 14 },
  ];
  for (const e of edges) {
    ctx.beginPath();
    ctx.moveTo(e.a.x, e.a.y);
    ctx.lineTo(e.b.x, e.b.y);
    ctx.strokeStyle = e.val >= 0 ? "#1971c2" : "#e03131";
    ctx.lineWidth = 2.6;
    ctx.stroke();

    const mx = (e.a.x + e.b.x) / 2 + e.offX;
    const my = (e.a.y + e.b.y) / 2 + e.offY;
    ctx.fillStyle = "#212529";
    ctx.font = "600 11px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(e.label, mx, my);
  }

  // Heart dipole vector from center
  const rad = (axisDeg * Math.PI) / 180;
  drawArrow(ctx, cx, cy, cx + Math.cos(rad) * R * 0.62, cy + Math.sin(rad) * R * 0.62, "#c92a2a", "#fff");
  ctx.beginPath();
  ctx.arc(cx, cy, 5, 0, Math.PI * 2);
  ctx.fillStyle = "#c92a2a";
  ctx.fill();

  const labels = swapLabels(swap);
  const nodes = [
    { key: "ra", pt: ra, text: labels.ra, dy: -16 },
    { key: "la", pt: la, text: labels.la, dy: -16 },
    { key: "ll", pt: ll, text: labels.ll, dy: 20 },
  ];
  for (const n of nodes) {
    const isSwapped = labels.swapped.includes(n.key);
    ctx.beginPath();
    ctx.arc(n.pt.x, n.pt.y, 7, 0, Math.PI * 2);
    ctx.fillStyle = isSwapped ? "#e03131" : "#212529";
    ctx.fill();
    ctx.strokeStyle = "#fff";
    ctx.lineWidth = 2;
    ctx.stroke();

    ctx.fillStyle = isSwapped ? "#c92a2a" : "#212529";
    ctx.font = "700 11px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(n.text, n.pt.x, n.pt.y + n.dy);
  }
}

export function drawEcgStrip(canvas, traces, peak) {
  const ctx = canvas.getContext("2d");
  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);

  // Classic warm ECG graph paper background
  ctx.fillStyle = "#fff5f5";
  ctx.fillRect(0, 0, w, h);
  ctx.strokeStyle = "rgba(224, 49, 49, 0.11)";
  ctx.lineWidth = 1;
  for (let x = 0; x < w; x += 16) {
    ctx.beginPath();
    ctx.moveTo(x, 0);
    ctx.lineTo(x, h);
    ctx.stroke();
  }
  for (let y = 0; y < h; y += 16) {
    ctx.beginPath();
    ctx.moveTo(0, y);
    ctx.lineTo(w, y);
    ctx.stroke();
  }

  const rows = [
    { name: "Lead I", data: traces.leadI, val: peak.leadI },
    { name: "Lead II", data: traces.leadII, val: peak.leadII },
    { name: "Lead III", data: traces.leadIII, val: peak.leadIII },
    { name: "aVR", data: traces.aVR, val: peak.aVR },
    { name: "aVL", data: traces.aVL, val: peak.aVL },
    { name: "aVF", data: traces.aVF, val: peak.aVF },
  ];

  let maxVal = 0.01;
  for (const r of rows) {
    for (let i = 0; i < r.data.length; i++) {
      const a = Math.abs(r.data[i]);
      if (a > maxVal) maxVal = a;
    }
  }

  const padLeft = 72;
  const padRight = 14;
  const plotW = w - padLeft - padRight;
  const rowH = h / rows.length;

  rows.forEach((row, idx) => {
    const cy = rowH * (idx + 0.54);
    ctx.strokeStyle = "rgba(0,0,0,0.12)";
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(padLeft, cy);
    ctx.lineTo(w - padRight, cy);
    ctx.stroke();

    ctx.fillStyle = "#212529";
    ctx.font = "700 12px system-ui, sans-serif";
    ctx.textAlign = "left";
    ctx.fillText(row.name, 10, cy + 4);

    ctx.strokeStyle = idx < 3 ? "#111" : "#1971c2";
    ctx.lineWidth = 1.9;
    ctx.beginPath();
    const n = row.data.length;
    const totalPts = n * 2;
    for (let i = 0; i < totalPts; i++) {
      const x = padLeft + (i / (totalPts - 1)) * plotW;
      const v = row.data[i % n];
      const y = cy - (v / maxVal) * (rowH * 0.38);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
  });
}
