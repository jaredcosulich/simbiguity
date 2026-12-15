// Thin Canvas 2D dispatcher for all four Earthquakes from Sticking Faults scenes.

import { renderBlockScene } from "./render-block.js";
import { ofcLayout, renderOfcScene } from "./render-ofc.js";
import { kmToMapPx, mapPxToKm, renderTriangulateScene, triangulateLayout } from "./render-triangulate.js";
import { renderWavesScene } from "./render-waves.js";

export { kmToMapPx, mapPxToKm, ofcLayout, triangulateLayout };

/** Draws the active Earthquakes scene onto `ctx`. */
export function renderQuakes(ctx, width, height, snap) {
  ctx.clearRect(0, 0, width, height);
  ctx.fillStyle = "#0b1220";
  ctx.fillRect(0, 0, width, height);

  if (!snap || !snap.readouts) return;
  const code = snap.readouts.sceneCode;
  if (code === 0) {
    renderBlockScene(ctx, width, height, snap);
  } else if (code === 1) {
    renderOfcScene(ctx, width, height, snap);
  } else if (code === 2) {
    renderTriangulateScene(ctx, width, height, snap);
  } else {
    renderWavesScene(ctx, width, height, snap);
  }
}
