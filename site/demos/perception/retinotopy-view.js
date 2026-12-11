// View 4: V1 cortical retinotopy sheet, forward/inverse lesions & visual-field scotoma.

import { cortexToCanvas, setupCanvas } from "./canvas.js";
import { GRID_RADIUS_DEG, GRID_STEP_DEG, corticalDistanceMm, v1BoundaryV } from "./state.js";

const byId = (id) => document.getElementById(id);

function drawLesionCircle(ctx, u, v, r, w, h, scale, fill, stroke, label, labelDy = 4) {
  const c = cortexToCanvas(u, v, w, h);
  ctx.save();
  ctx.fillStyle = fill;
  ctx.strokeStyle = stroke;
  ctx.lineWidth = 2.2;
  ctx.beginPath();
  ctx.arc(c.x, c.y, r * scale, 0, Math.PI * 2);
  ctx.fill();
  ctx.stroke();
  ctx.fillStyle = stroke;
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText(label, c.x, c.y + labelDy);
  ctx.restore();
}

/** Draws the flattened V1 cortical sheet, iso-eccentricity ticks and lesion overlays. */
export function drawCortexSheet(state, isCompare, inverseCandidates) {
  const { ctx, w, h } = setupCanvas(byId("cortex-canvas"));
  const { scale, pad, pw, ph } = cortexToCanvas(0, 0, w, h);

  ctx.fillStyle = "#f1f5f9";
  ctx.beginPath();
  for (let u = 0; u <= 62; u += 1) {
    const pt = cortexToCanvas(u, v1BoundaryV(u), w, h);
    if (u === 0) ctx.moveTo(pt.x, pt.y);
    else ctx.lineTo(pt.x, pt.y);
  }
  for (let u = 62; u >= 0; u -= 1) {
    const pt = cortexToCanvas(u, -v1BoundaryV(u), w, h);
    ctx.lineTo(pt.x, pt.y);
  }
  ctx.closePath();
  ctx.fill();

  ctx.save();
  ctx.strokeStyle = "#64748b";
  ctx.lineWidth = 1.6;
  ctx.setLineDash([5, 4]);
  ctx.stroke();
  ctx.restore();

  const h0 = cortexToCanvas(0, 0, w, h);
  const h1 = cortexToCanvas(62, 0, w, h);
  ctx.strokeStyle = "#94a3b8";
  ctx.lineWidth = 1.2;
  ctx.beginPath();
  ctx.moveTo(h0.x, h0.y);
  ctx.lineTo(h1.x, h1.y);
  ctx.stroke();

  for (const ecc of [1, 2, 5, 10, 20]) {
    const u = corticalDistanceMm(ecc);
    const pt = cortexToCanvas(u, 0, w, h);
    ctx.strokeStyle = "#cbd5e1";
    ctx.beginPath();
    ctx.moveTo(pt.x, cortexToCanvas(u, v1BoundaryV(u), w, h).y);
    ctx.lineTo(pt.x, cortexToCanvas(u, -v1BoundaryV(u), w, h).y);
    ctx.stroke();
    ctx.fillStyle = "#475569";
    ctx.font = "10.5px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(`${ecc}°`, pt.x, pt.y - 4);
  }

  ctx.fillStyle = "#1b1f27";
  ctx.font = "600 10.5px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText("Occipital pole (fovea)", h0.x - 4, cortexToCanvas(0, -31, w, h).y);
  ctx.fillStyle = "#64748b";
  ctx.font = "10.5px system-ui, sans-serif";
  ctx.fillText("Dorsal (lower field)", pad.l + pw - 110, pad.t + 14);
  ctx.fillText("Ventral (upper field)", pad.l + pw - 112, pad.t + ph - 6);

  if (isCompare) {
    drawLesionCircle(
      ctx, state.lesion2U, state.lesion2V, state.lesion2Radius, w, h, scale,
      "rgba(29, 78, 216, 0.22)", "#1d4ed8", "Lesion B", 20,
    );
  } else if (state.lesionMode === "draw" && inverseCandidates.length >= 2) {
    const c2 = inverseCandidates[1];
    drawLesionCircle(
      ctx, c2.uMm, c2.vMm, c2.radiusMm, w, h, scale,
      "rgba(29, 78, 216, 0.22)", "#1d4ed8", "Alt B", 20,
    );
  }

  drawLesionCircle(
    ctx, state.lesionU, state.lesionV, state.lesionRadius, w, h, scale,
    "rgba(185, 28, 28, 0.30)", "#b91c1c", "Lesion A", isCompare ? -4 : 4,
  );

  ctx.fillStyle = "#5b6170";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText("Distance from occipital pole u (mm)", pad.l + pw / 2, h - 6);
}

/** Draws the visual-field polar grid, scotoma mask(s), blind spot and drawn points. */
export function drawVisualField(state, forwardRes, compareRes, drawnBlindPoints) {
  const { ctx, w, h } = setupCanvas(byId("visual-canvas"));
  const cx = w * 0.5;
  const cy = h * 0.5;
  const radiusPx = Math.min(w, h) * 0.43;
  const degToPx = radiusPx / GRID_RADIUS_DEG;
  const tx = (xDeg) => cx + xDeg * degToPx;
  const ty = (yDeg) => cy - yDeg * degToPx;

  ctx.fillStyle = "#fbfaf7";
  ctx.beginPath();
  ctx.arc(cx, cy, radiusPx, 0, Math.PI * 2);
  ctx.fill();

  ctx.strokeStyle = "#e2e8f0";
  ctx.lineWidth = 1;
  for (const deg of [2, 5, 10, 15]) {
    ctx.beginPath();
    ctx.arc(cx, cy, deg * degToPx, 0, Math.PI * 2);
    ctx.stroke();
    ctx.fillStyle = "#64748b";
    ctx.font = "10px system-ui, sans-serif";
    ctx.textAlign = "left";
    ctx.fillText(`${deg}°`, cx + deg * degToPx + 2, cy - 3);
  }

  ctx.strokeStyle = "#cbd5e1";
  ctx.beginPath();
  ctx.moveTo(cx - radiusPx, cy);
  ctx.lineTo(cx + radiusPx, cy);
  ctx.moveTo(cx, cy - radiusPx);
  ctx.lineTo(cx, cy + radiusPx);
  ctx.stroke();

  const cellPx = Math.max(3, GRID_STEP_DEG * degToPx + 1.0);
  if (compareRes) {
    for (const pt of compareRes.points) {
      const hasA = (pt.mask & 1) !== 0;
      const hasB = (pt.mask & 2) !== 0;
      const hasBs = (pt.mask & 4) !== 0;
      if (hasA && hasB) ctx.fillStyle = "rgba(109, 40, 217, 0.72)";
      else if (hasA) ctx.fillStyle = "rgba(185, 28, 28, 0.65)";
      else if (hasB) ctx.fillStyle = "rgba(29, 78, 216, 0.55)";
      else if (hasBs) ctx.fillStyle = "rgba(15, 118, 110, 0.45)";
      ctx.fillRect(tx(pt.x) - cellPx / 2, ty(pt.y) - cellPx / 2, cellPx, cellPx);
    }
  } else {
    for (const pt of forwardRes.points) {
      if (pt.flag === 1) ctx.fillStyle = "rgba(185, 28, 28, 0.68)";
      else if (pt.flag === 2) ctx.fillStyle = "rgba(15, 118, 110, 0.45)";
      else ctx.fillStyle = "rgba(109, 40, 217, 0.72)";
      ctx.fillRect(tx(pt.x) - cellPx / 2, ty(pt.y) - cellPx / 2, cellPx, cellPx);
    }
  }

  if (state.lesionMode === "draw" && drawnBlindPoints.length > 0) {
    ctx.fillStyle = "rgba(15, 23, 42, 0.55)";
    for (const p of drawnBlindPoints) {
      ctx.beginPath();
      ctx.arc(tx(p.x), ty(p.y), 4, 0, Math.PI * 2);
      ctx.fill();
    }
  }

  ctx.strokeStyle = "#1b1f27";
  ctx.lineWidth = 1.6;
  ctx.beginPath();
  ctx.moveTo(cx - 5, cy);
  ctx.lineTo(cx + 5, cy);
  ctx.moveTo(cx, cy - 5);
  ctx.lineTo(cx, cy + 5);
  ctx.stroke();

  ctx.fillStyle = "#5b6170";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText("Upper field", cx, cy - radiusPx - 5);
  ctx.fillText("Lower field", cx, cy + radiusPx + 13);
  ctx.textAlign = "right";
  ctx.fillText("Left", cx - radiusPx - 6, cy + 4);
  ctx.textAlign = "left";
  ctx.fillText("Right", cx + radiusPx + 6, cy + 4);
}

/** Evaluates forward/compare retinotopy via WASM and renders both canvases and readouts. */
export function renderRetinotopyView(api, state, interaction) {
  byId("ret-radius").value = String(state.lesionRadius);
  byId("ret-radius-val").textContent = `${state.lesionRadius.toFixed(1)} mm`;
  byId("cortex-heading").textContent = `${state.hemisphere === "left" ? "Left" : "Right"} V1 cortical sheet (Horton & Hoyt 1991)`;
  byId("ret-toggle-eye").textContent =
    state.monocularEye === "none"
      ? "Eye: Binocular"
      : state.monocularEye === "right"
        ? "Eye: Right (blind spot)"
        : "Eye: Left (blind spot)";

  const isCompare = state.lesionMode === "compare";
  const isDraw = state.lesionMode === "draw";
  byId("legend-lesion-b").hidden = !isCompare && interaction.inverseCandidates.length < 2;
  byId("legend-scotoma-both").hidden = !isCompare;
  byId("legend-blindspot").hidden = state.monocularEye === "none";
  byId("ret-iou-wrap").hidden = !isCompare && interaction.inverseCandidates.length < 2;

  byId("ret-mode-single").className = state.lesionMode === "single" ? "btn-primary" : "btn-subtle";
  byId("ret-mode-compare").className = isCompare ? "btn-primary" : "btn-subtle";
  byId("ret-mode-draw").className = isDraw ? "btn-primary" : "btn-subtle";

  const forwardRes = api.retinotopyForward({
    hemisphere: state.hemisphere,
    uMm: state.lesionU,
    vMm: state.lesionV,
    radiusMm: state.lesionRadius,
    monocularEye: state.monocularEye,
    gridRadiusDeg: GRID_RADIUS_DEG,
    gridStepDeg: GRID_STEP_DEG,
  });

  let compareRes = null;
  if (isCompare) {
    compareRes = api.retinotopyCompare({
      hemisphere: state.hemisphere,
      lesionA: { uMm: state.lesionU, vMm: state.lesionV, radiusMm: state.lesionRadius },
      lesionB: { uMm: state.lesion2U, vMm: state.lesion2V, radiusMm: state.lesion2Radius },
      monocularEye: state.monocularEye,
      gridRadiusDeg: GRID_RADIUS_DEG,
      gridStepDeg: GRID_STEP_DEG,
    });
    byId("ret-iou").textContent = `${(compareRes.iou * 100).toFixed(1)}%`;
  } else if (interaction.inverseCandidates.length >= 2) {
    byId("ret-iou").textContent = `${(interaction.inverseCandidates[1].iou * 100).toFixed(1)}%`;
  }

  byId("ret-lesion-a").textContent = `u = ${state.lesionU.toFixed(1)} mm, v = ${state.lesionV.toFixed(1)} mm, r = ${state.lesionRadius.toFixed(1)} mm`;
  if (forwardRes.projectedCenter) {
    const p = forwardRes.projectedCenter;
    byId("ret-proj").textContent = `(${p.x.toFixed(1)}°, ${p.y.toFixed(1)}°)`;
    byId("ret-mag").textContent = `${p.magnification.toFixed(2)} mm/°`;
  } else {
    byId("ret-proj").textContent = "Outside V1 border";
    byId("ret-mag").textContent = "—";
  }
  byId("ret-dist10").textContent = `${forwardRes.dist10Mm.toFixed(2)} mm`;

  drawCortexSheet(state, isCompare, interaction.inverseCandidates);
  drawVisualField(state, forwardRes, compareRes, interaction.drawnBlindPoints);
}
