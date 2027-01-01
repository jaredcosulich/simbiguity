// demo.js — thin orchestration for Flocks and Schools.
// Loads simbiguity_flocks_wasm.wasm, renders 5 000+ instanced animals via
// WebGL2Executor, plots live order parameter φ via simbiguity-plot, and
// composes state, controls, readouts and canvas pointer helpers.

import { boot } from "../../js/boot.js";
import { drawChart, makeChart } from "../../js/chart-canvas.js";
import { loadFlocks } from "../../js/engines/flocks.js";
import { pickExecutor } from "../../js/renderer-select.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls } from "./controls.js";
import { bindCanvasPointer } from "./pointer.js";
import { writeReadouts } from "./readouts.js";
import { defaultSceneState, hashFromState, stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const flocks = await loadFlocks(
    new URL("../../pkg/simbiguity_flocks_wasm.wasm", import.meta.url),
  );
  const exec = await pickExecutor(canvas, {
    webglAttributes: { antialias: true, preserveDrawingBuffer: true },
  });
  await new Promise((r) => setTimeout(r, 0));
  const chart = await makeChart("phi-plot", null, { usePickExecutor: true });
  await new Promise((r) => setTimeout(r, 0));

  let state = stateFromHash(location.hash);
  let sim = null;
  let rafId = null;
  let lastSizeKey = "";
  const ui = { paused: state.still, predatorActive: true, steerMode: false };

  const draw = () => {
    if (!sim) return;
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(sim.frame(w, h));
    drawChart(chart, (cw, ch) => sim.chart(cw, ch));
    writeReadouts(document, sim.readouts(), state.scene);
  };

  const stopLoop = () => {
    if (rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
  };

  const scheduleTick = () => {
    stopLoop();
    if (!ui.paused && sim) rafId = requestAnimationFrame(tick);
  };

  const tick = () => {
    rafId = null;
    if (ui.paused || !sim) return;
    const stepsPerFrame = state.scene === "vicsek" ? 3 : 1;
    for (let i = 0; i < stepsPerFrame; i++) sim.step(1 / 30);
    draw();
    if (!ui.paused) rafId = requestAnimationFrame(tick);
  };

  const rebuild = () => {
    stopLoop();
    sim?.free();
    sim = flocks.scene(state.scene, { count: state.count, seed: 42 });
    for (const m of sim.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices, null);

    ui.predatorActive = state.scene === "murmuration" || state.scene === "sardines";
    ui.steerMode = false;
    sim.setNoise(state.noise);
    if (state.scene === "murmuration") sim.setWind(state.wind);
    for (let i = 0; i < state.warmup; i++) sim.step(1 / 30);

    syncControls(document, state, ui);
    draw();
    lastSizeKey = `${canvas.clientWidth}x${canvas.clientHeight}`;
    document.body.dataset.ready = "true";
    if (!ui.paused) scheduleTick();
  };

  bindControls(document, {
    onScene: (scene) => {
      state = defaultSceneState(scene);
      ui.paused = false;
      history.replaceState(null, "", hashFromState(state));
      rebuild();
    },
    onPredPursue: () => {
      ui.predatorActive = true;
      ui.steerMode = false;
      sim.setPredatorPursue();
      syncControls(document, state, ui);
      draw();
    },
    onPredSteer: () => {
      ui.predatorActive = true;
      ui.steerMode = true;
      sim.setPredatorActive(true);
      syncControls(document, state, ui);
      draw();
    },
    onPredOff: () => {
      ui.predatorActive = false;
      ui.steerMode = false;
      sim.setPredatorActive(false);
      syncControls(document, state, ui);
      draw();
    },
    onTogglePause: () => {
      ui.paused = !ui.paused;
      syncControls(document, state, ui);
      if (!ui.paused) scheduleTick();
      else stopLoop();
    },
    onRestart: () => { ui.paused = false; rebuild(); },
    onNoise: (noise) => {
      state.noise = noise;
      sim.setNoise(noise);
      syncControls(document, state, ui);
      if (ui.paused) draw();
    },
    onWind: (wind) => {
      state.wind = wind;
      sim.setWind(wind);
      syncControls(document, state, ui);
      if (ui.paused) draw();
    },
  });

  bindCanvasPointer(canvas, {
    isSteerMode: () => ui.steerMode,
    onOrbit: (dYaw, dPitch) => { sim.orbit(dYaw, dPitch); if (ui.paused) draw(); },
    onZoom: (factor) => { sim.zoom(factor); if (ui.paused) draw(); },
    onSteerAt: (px, py) => {
      if (state.scene !== "murmuration" && state.scene !== "sardines") return;
      ui.predatorActive = true;
      ui.steerMode = true;
      sim.steerPredatorScreen(px, py, canvas.width, canvas.height);
      syncControls(document, state, ui);
      if (ui.paused) draw();
    },
  });

  new ResizeObserver(() => {
    const key = `${canvas.clientWidth}x${canvas.clientHeight}`;
    if (key !== lastSizeKey) { lastSizeKey = key; draw(); }
  }).observe(canvas);
  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    ui.paused = state.still;
    rebuild();
  });

  rebuild();
}

boot(main);
