// nakaya-diagram.js — Nakaya–Libbrecht morphology diagram coordinate mapping,
// 2D canvas rendering, and pointer-drag fall-path interaction.

const TEMP_MIN = -30;
const TEMP_MAX = 0;
const SUP_MIN = 0.02;
const SUP_MAX = 0.34;

const PAD = Object.freeze({ left: 46, right: 16, top: 18, bottom: 34 });

const MORPHOLOGY_BANDS = Object.freeze([
  { t0: 0, t1: -4, s0: SUP_MIN, s1: SUP_MAX, fill: "rgba(59, 130, 246, 0.14)", label: "Plates", lx: -2, ly: 0.20 },
  { t0: -4, t1: -10, s0: SUP_MIN, s1: 0.09, fill: "rgba(100, 116, 139, 0.14)", label: "Columns", lx: -7, ly: 0.055 },
  { t0: -4, t1: -10, s0: 0.09, s1: SUP_MAX, fill: "rgba(14, 165, 233, 0.16)", label: "Needles", lx: -7, ly: 0.22 },
  { t0: -10, t1: -22, s0: SUP_MIN, s1: 0.10, fill: "rgba(59, 130, 246, 0.13)", label: "Plates", lx: -16, ly: 0.055 },
  { t0: -10, t1: -22, s0: 0.10, s1: SUP_MAX, fill: "rgba(37, 99, 235, 0.22)", label: "Dendrites", lx: -16, ly: 0.30 },
  { t0: -22, t1: -30, s0: SUP_MIN, s1: 0.16, fill: "rgba(100, 116, 139, 0.15)", label: "Columns", lx: -26, ly: 0.09 },
  { t0: -22, t1: -30, s0: 0.16, s1: SUP_MAX, fill: "rgba(99, 102, 241, 0.14)", label: "Plates", lx: -26, ly: 0.25 },
]);

/** Maps `(tempC, supersat)` to Nakaya canvas pixel coordinates. */
export function nakayaToPixel(tempC, supersat, w, h) {
  const plotW = w - PAD.left - PAD.right;
  const plotH = h - PAD.top - PAD.bottom;
  // 0 °C on the left, −30 °C on the right (classic Nakaya–Libbrecht orientation)
  const tx = (TEMP_MAX - tempC) / (TEMP_MAX - TEMP_MIN);
  const sy = (supersat - SUP_MIN) / (SUP_MAX - SUP_MIN);
  return [
    PAD.left + Math.max(0, Math.min(1, tx)) * plotW,
    PAD.top + (1 - Math.max(0, Math.min(1, sy))) * plotH,
  ];
}

/** Maps a Nakaya canvas pixel position back to `{ tempC, supersat }`. */
export function pixelToNakaya(px, py, w, h) {
  const plotW = w - PAD.left - PAD.right;
  const plotH = h - PAD.top - PAD.bottom;
  const tx = Math.max(0, Math.min(1, (px - PAD.left) / plotW));
  const sy = Math.max(0, Math.min(1, 1 - (py - PAD.top) / plotH));
  const tempC = Math.round((TEMP_MAX - tx * (TEMP_MAX - TEMP_MIN)) * 2) / 2;
  const supersat = Math.round((SUP_MIN + sy * (SUP_MAX - SUP_MIN)) * 100) / 100;
  return { tempC, supersat };
}

function drawMorphologyBands(ctx, w, h) {
  const xOf = (t) => nakayaToPixel(t, SUP_MIN, w, h)[0];
  const yOf = (s) => nakayaToPixel(0, s, w, h)[1];
  for (const b of MORPHOLOGY_BANDS) {
    const x0 = xOf(b.t0);
    const x1 = xOf(b.t1);
    const yTop = yOf(b.s1);
    const yBot = yOf(b.s0);
    ctx.fillStyle = b.fill;
    ctx.fillRect(x0, yTop, x1 - x0, yBot - yTop);

    ctx.fillStyle = "#1e3a5f";
    ctx.font = "600 11px system-ui, -apple-system, sans-serif";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(b.label, xOf(b.lx), yOf(b.ly));
  }
}

function drawAxesAndSaturation(ctx, w, h) {
  const plotW = w - PAD.left - PAD.right;
  const plotH = h - PAD.top - PAD.bottom;
  const xOf = (t) => nakayaToPixel(t, SUP_MIN, w, h)[0];
  const yOf = (s) => nakayaToPixel(0, s, w, h)[1];

  // Water-saturation curve σ_w(T) ≈ 0.0103 * |T|
  ctx.save();
  ctx.strokeStyle = "#64748b";
  ctx.setLineDash([4, 4]);
  ctx.lineWidth = 1.25;
  ctx.beginPath();
  for (let t = 0; t >= -30; t -= 1) {
    const sw = Math.min(SUP_MAX, Math.max(SUP_MIN, 0.0103 * (-t)));
    const [px, py] = nakayaToPixel(t, sw, w, h);
    if (t === 0) ctx.moveTo(px, py);
    else ctx.lineTo(px, py);
  }
  ctx.stroke();
  ctx.restore();

  ctx.strokeStyle = "#94a3b8";
  ctx.lineWidth = 1;
  ctx.strokeRect(PAD.left, PAD.top, plotW, plotH);

  ctx.fillStyle = "#334155";
  ctx.font = "11px system-ui, -apple-system, sans-serif";
  ctx.textAlign = "center";
  ctx.textBaseline = "top";
  for (const t of [0, -5, -10, -15, -20, -25, -30]) {
    const x = xOf(t);
    ctx.beginPath();
    ctx.moveTo(x, PAD.top + plotH);
    ctx.lineTo(x, PAD.top + plotH + 4);
    ctx.stroke();
    ctx.fillText(`${t}°`, x, PAD.top + plotH + 6);
  }
  ctx.fillText("Temperature (°C)", PAD.left + plotW / 2, h - 13);

  ctx.textAlign = "right";
  ctx.textBaseline = "middle";
  for (const s of [0.05, 0.15, 0.25, 0.32]) {
    const y = yOf(s);
    ctx.beginPath();
    ctx.moveTo(PAD.left - 4, y);
    ctx.lineTo(PAD.left, y);
    ctx.stroke();
    ctx.fillText(s.toFixed(2), PAD.left - 7, y);
  }
  ctx.save();
  ctx.translate(12, PAD.top + plotH / 2);
  ctx.rotate(-Math.PI / 2);
  ctx.textAlign = "center";
  ctx.fillText("Supersaturation σ", 0, 0);
  ctx.restore();
}

function drawFallPath(ctx, layers, w, h) {
  if (layers.length === 0) return;
  const pts = layers.map((l) => nakayaToPixel(l.tempC, l.supersat, w, h));
  if (pts.length > 1) {
    ctx.strokeStyle = "#dc2626";
    ctx.lineWidth = 2.5;
    ctx.beginPath();
    ctx.moveTo(pts[0][0], pts[0][1]);
    for (let i = 1; i < pts.length; i++) ctx.lineTo(pts[i][0], pts[i][1]);
    ctx.stroke();

    const [xA, yA] = pts[pts.length - 2];
    const [xB, yB] = pts[pts.length - 1];
    const ang = Math.atan2(yB - yA, xB - xA);
    const ax = xB - Math.cos(ang) * 10;
    const ay = yB - Math.sin(ang) * 10;
    ctx.fillStyle = "#dc2626";
    ctx.beginPath();
    ctx.moveTo(ax + Math.cos(ang) * 5, ay + Math.sin(ang) * 5);
    ctx.lineTo(ax + Math.cos(ang + 2.4) * 7, ay + Math.sin(ang + 2.4) * 7);
    ctx.lineTo(ax + Math.cos(ang - 2.4) * 7, ay + Math.sin(ang - 2.4) * 7);
    ctx.closePath();
    ctx.fill();
  }

  pts.forEach(([px, py], i) => {
    ctx.beginPath();
    ctx.arc(px, py, 8, 0, Math.PI * 2);
    ctx.fillStyle = i === 0 ? "#0f766e" : "#dc2626";
    ctx.fill();
    ctx.lineWidth = 2;
    ctx.strokeStyle = "#ffffff";
    ctx.stroke();

    ctx.fillStyle = "#ffffff";
    ctx.font = "700 10px system-ui, -apple-system, sans-serif";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(String(i + 1), px, py + 0.5);
  });
}

/** Draws the Nakaya–Libbrecht morphology bands and active crystal fall path. */
export function drawNakayaDiagram(canvas, layers) {
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#f8fbff";
  ctx.fillRect(0, 0, w, h);
  drawMorphologyBands(ctx, w, h);
  drawAxesAndSaturation(ctx, w, h);
  drawFallPath(ctx, layers, w, h);
}

/** Binds pointer drag interactions on the Nakaya diagram canvas to update cloud layers. */
export function bindNakayaDrag(canvas, getLayers, onLayersChange, onCustomPath) {
  let draggingIdx = -1;
  let dragStartPoint = null;
  let draggedNewPath = false;

  const canvasCoords = (e) => {
    const rect = canvas.getBoundingClientRect();
    return [
      ((e.clientX - rect.left) / rect.width) * canvas.width,
      ((e.clientY - rect.top) / rect.height) * canvas.height,
    ];
  };

  canvas.addEventListener("pointerdown", (e) => {
    if (canvas.setPointerCapture) canvas.setPointerCapture(e.pointerId);
    const [px, py] = canvasCoords(e);
    const layers = getLayers();
    draggingIdx = -1;
    for (let i = 0; i < layers.length; i++) {
      const [wx, wy] = nakayaToPixel(
        layers[i].tempC,
        layers[i].supersat,
        canvas.width,
        canvas.height,
      );
      if (Math.hypot(px - wx, py - wy) <= 16) {
        draggingIdx = i;
        break;
      }
    }
    if (draggingIdx === -1) {
      dragStartPoint = pixelToNakaya(px, py, canvas.width, canvas.height);
      draggedNewPath = false;
      onLayersChange([{ ...dragStartPoint, steps: 65 }]);
    }
  });

  canvas.addEventListener("pointermove", (e) => {
    if (draggingIdx === -1 && !dragStartPoint) return;
    const [px, py] = canvasCoords(e);
    const pt = pixelToNakaya(px, py, canvas.width, canvas.height);
    if (draggingIdx >= 0) {
      const next = getLayers().map((l) => ({ ...l }));
      next[draggingIdx] = { ...next[draggingIdx], ...pt };
      onLayersChange(next);
    } else if (dragStartPoint) {
      const dist = Math.hypot(
        pt.tempC - dragStartPoint.tempC,
        (pt.supersat - dragStartPoint.supersat) * 40,
      );
      if (dist > 1.5) {
        draggedNewPath = true;
        onLayersChange([
          { ...dragStartPoint, steps: 22 },
          { ...pt, steps: 70 },
        ]);
      }
    }
  });

  const endDrag = () => {
    if (dragStartPoint && draggedNewPath) onCustomPath();
    draggingIdx = -1;
    dragStartPoint = null;
    draggedNewPath = false;
  };
  canvas.addEventListener("pointerup", endDrag);
  canvas.addEventListener("pointercancel", endDrag);
}
