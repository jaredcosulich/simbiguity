// renderer.js — WebGL2 mesh upload, paced rebuild rendering, soil panel, and
// spectrum chart orchestration for the Botanical Garden demo.

import { drawChart } from "../../js/chart-canvas.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { writeReadouts } from "./readouts.js";
import { drawSoilPanel } from "./soil-panel.js";
import { isFallScene } from "./state.js";
import { drawFallTrajectory } from "./trajectory.js";
import { applySceneOverrides } from "./wind-loop.js";

const yieldMacrotask = () => new Promise((r) => setTimeout(r, 0));

/**
 * Creates the rendering and scene-rebuild coordinator for the garden demo.
 * Uses paced WebGL2 pass execution during rebuilds so software WebGL2 backends
 * stay responsive and clears the "Loading…" indicator only after both canvases paint.
 */
export function createGardenRenderer({
  doc,
  canvas,
  soilCanvas,
  exec,
  chart,
  plants,
  windLoop,
  getState,
  getSim,
  setSim,
  sync,
  stopGrow,
  getDpr = () => (typeof window !== "undefined" ? window.devicePixelRatio : 1),
  yieldTask = yieldMacrotask,
  renderSoil = drawSoilPanel,
  renderChart = drawChart,
  renderReadouts = writeReadouts,
  renderTrajectory = drawFallTrajectory,
}) {
  let uploadedVersion = -1;
  let lastSizeKey = "";
  let rebuilding = false;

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

  const sizeCanvas = () => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, getDpr());
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    return [w, h];
  };

  const drawFrameOnly = () => {
    const sim = getSim();
    if (!sim) return;
    syncMeshes();
    const [w, h] = sizeCanvas();
    exec.execute(sim.frame(w, h));
    const readouts = sim.readouts();
    renderReadouts(doc, readouts);
    renderSoil(soilCanvas, sim.soilGrid(), sim.rootSegments(), readouts);
  };

  const drawProbe = () => {
    const sim = getSim();
    if (!sim) return;
    renderReadouts(doc, sim.readouts());
    if (isFallScene(getState().scene)) {
      renderTrajectory(doc.getElementById?.("fall-trajectory"), sim.fallTrajectory());
    }
  };

  const draw = () => {
    const sim = getSim();
    if (!sim) return;
    drawFrameOnly();
    renderChart(chart, (cw, ch) => sim.chart(cw, ch));
    if (isFallScene(getState().scene)) {
      renderTrajectory(doc.getElementById?.("fall-trajectory"), sim.fallTrajectory());
    }
    windLoop.ensure();
  };

  const rebuild = async () => {
    rebuilding = true;
    if (doc.body?.dataset) delete doc.body.dataset.ready;
    stopGrow();
    windLoop.stop();
    getSim()?.free();
    uploadedVersion = -1;
    sync(false);
    lastSizeKey = `${canvas.clientWidth}x${canvas.clientHeight}`;
    await yieldTask();
    const state = getState();
    const sim = plants.scene(state.scene, {
      species: state.species,
      age: state.age,
      seed: 42,
    });
    setSim(sim);
    applySceneOverrides(sim, state);
    await yieldTask();
    syncMeshes();
    await yieldTask();
    const [w, h] = sizeCanvas();
    await exec.executePaced(sim.frame(w, h));
    await yieldTask();
    const readouts = sim.readouts();
    renderSoil(soilCanvas, sim.soilGrid(), sim.rootSegments(), readouts);
    renderChart(chart, (cw, ch) => sim.chart(cw, ch));
    if (isFallScene(state.scene)) {
      renderTrajectory(doc.getElementById?.("fall-trajectory"), sim.fallTrajectory());
    }
    renderReadouts(doc, readouts);
    windLoop.ensure();
    lastSizeKey = `${canvas.clientWidth}x${canvas.clientHeight}`;
    rebuilding = false;
    if (doc.body?.dataset) doc.body.dataset.ready = "true";
  };

  const onResize = () => {
    if (rebuilding) return;
    const key = `${canvas.clientWidth}x${canvas.clientHeight}`;
    if (key !== lastSizeKey) {
      lastSizeKey = key;
      draw();
    }
  };

  return { drawFrameOnly, drawProbe, draw, rebuild, onResize };
}
