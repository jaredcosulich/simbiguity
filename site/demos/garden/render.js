// render.js — WebGL2 mesh upload, paced startup drawing, probe redraw, and
// scene rebuild orchestration for the Botanical Garden demo.

import { drawChart } from "../../js/chart-canvas.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { writeReadouts } from "./readouts.js";
import { renderTrunkView } from "./rings-view.js";
import { isFallScene } from "./state.js";
import { drawFallTrajectory } from "./trajectory.js";
import { applySceneOverrides } from "./wind-loop.js";

const yieldTurn = () => new Promise((r) => setTimeout(r, 0));

/**
 * Creates the rendering and scene-rebuild coordinator for the Garden demo.
 * Keeps WebGL2 upload/draw pacing and 2D trajectory updates testable in Node.
 */
export function createGardenRenderer({
  canvas,
  exec,
  chart,
  doc,
  plants,
  getState,
  getSim,
  setSim,
  windLoop,
  sync,
  getStopGrow,
  getDevicePixelRatio = () => window.devicePixelRatio,
  yieldFn = yieldTurn,
  drawChartFn = drawChart,
  writeReadoutsFn = writeReadouts,
  drawTrajectoryFn = drawFallTrajectory,
  renderTrunkFn = renderTrunkView,
}) {
  let uploadedVersion = -1;
  let lastSizeKey = "";

  const resizeCanvas = () => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, getDevicePixelRatio());
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    return [w, h];
  };

  const syncMeshes = () => {
    const sim = getSim();
    if (!sim) return;
    const v = sim.meshVersion();
    if (v !== uploadedVersion) {
      for (const m of sim.meshes()) {
        exec.uploadMesh(m.id, m.vertices, m.indices, null);
      }
      uploadedVersion = v;
    }
  };

  const drawFramePaced = async () => {
    const sim = getSim();
    if (!sim) return;
    syncMeshes();
    const [w, h] = resizeCanvas();
    await exec.executePaced(sim.frame(w, h));
    writeReadoutsFn(doc, sim.readouts());
  };

  const drawFrameOnly = () => {
    const sim = getSim();
    if (!sim) return;
    syncMeshes();
    const [w, h] = resizeCanvas();
    exec.execute(sim.frame(w, h));
    writeReadoutsFn(doc, sim.readouts());
  };

  const drawProbe = () => {
    const sim = getSim();
    if (!sim) return;
    writeReadoutsFn(doc, sim.readouts());
    if (isFallScene(getState().scene)) {
      drawTrajectoryFn(doc.getElementById("fall-trajectory"), sim.fallTrajectory());
    }
  };

  const draw = () => {
    const sim = getSim();
    if (!sim) return;
    const state = getState();
    if (state.scene === "cut-trunk") {
      renderTrunkFn(doc, sim, state);
      windLoop.stop();
      return;
    }
    drawFrameOnly();
    drawChartFn(chart, (cw, ch) => sim.chart(cw, ch));
    if (isFallScene(state.scene)) {
      drawTrajectoryFn(doc.getElementById("fall-trajectory"), sim.fallTrajectory());
    }
    windLoop.ensure();
  };

  const rebuild = async () => {
    getStopGrow()();
    windLoop.stop();
    getSim()?.free();
    uploadedVersion = -1;
    const state = getState();
    if (state.scene === "cut-trunk") {
      const sim = plants.scene("field-oak", { species: state.species, age: 1, seed: 42 });
      setSim(sim);
      sync(false);
      await yieldFn();
      renderTrunkFn(doc, sim, state);
      if (doc.body?.dataset) doc.body.dataset.ready = "true";
      return;
    }
    const sim = plants.scene(state.scene, {
      species: state.species,
      age: state.age,
      seed: 42,
    });
    setSim(sim);
    await yieldFn();
    applySceneOverrides(sim, state);
    sync(false);
    // Yield between upload, 3D draw, and chart draw so software WebGL2
    // backends stay responsive during scene startup.
    const hintEl = doc.getElementById("scene-hint");
    if (hintEl) hintEl.textContent = "Loading…";
    await yieldFn();
    syncMeshes();
    await yieldFn();
    await drawFramePaced();
    await yieldFn();
    drawChartFn(chart, (cw, ch) => sim.chart(cw, ch));
    if (isFallScene(state.scene)) {
      drawTrajectoryFn(doc.getElementById("fall-trajectory"), sim.fallTrajectory());
    }
    sync(false);
    windLoop.ensure();
    lastSizeKey = `${canvas.clientWidth}x${canvas.clientHeight}`;
    if (doc.body?.dataset) doc.body.dataset.ready = "true";
  };

  const onResize = () => {
    const key = `${canvas.clientWidth}x${canvas.clientHeight}`;
    if (key !== lastSizeKey) {
      lastSizeKey = key;
      draw();
    }
  };

  return { syncMeshes, drawFramePaced, drawFrameOnly, drawProbe, draw, rebuild, onResize };
}
