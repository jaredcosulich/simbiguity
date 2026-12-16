// demo.js — thin orchestration for the interactive 3D Winter Garden showcase.
// Loads simbiguity_snow_wasm.wasm, uploads Rust-computed snow-coverage mask
// textures into WebGL2Executor (pbr.frag u_snow), and wires orbit + controls.

import { boot } from "../../js/boot.js";
import { loadSnow } from "../../js/engines/snow.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls, syncWeatherSliders } from "./controls.js";
import { createCrystalStudio } from "./crystal-studio.js";
import { writeReadouts } from "./readouts.js";
import { hashFromState, SCENE_INFO, stateFromHash } from "./state.js";

function createGardenRuntime(doc, canvas, exec, snow, getState, isPaused) {
  let sim = null;
  let stepTimer = null;

  const stopTimer = () => {
    if (stepTimer !== null) {
      clearTimeout(stepTimer);
      stepTimer = null;
    }
  };

  const uploadTextures = () => {
    for (const t of sim.textures()) {
      exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    }
  };

  const draw = () => {
    if (!sim) return;
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(sim.frame(w, h));
    writeReadouts(doc, sim.readouts());
  };

  const runOneStep = () => {
    stepTimer = null;
    const state = getState();
    if (isPaused() || !sim || state.scene === "crystal") return;
    sim.advance(0.12 * state.speed);
    uploadTextures();
    draw();
    if (!isPaused()) stepTimer = setTimeout(runOneStep, 140);
  };

  const scheduleNextStep = () => {
    stopTimer();
    const state = getState();
    if (!isPaused() && sim && state.scene !== "crystal") stepTimer = setTimeout(runOneStep, 140);
  };

  const load = (state) => {
    stopTimer();
    sim?.free();
    sim = snow.scene(state.scene);
    for (const m of sim.meshes()) {
      exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    }
    if (state.extraHours > 0) sim.advance(state.extraHours * 3600);
    uploadTextures();
    const r = sim.readouts();
    syncWeatherSliders(doc, r.air_temp_c, r.precip_mm_h);
    draw();
    scheduleNextStep();
  };

  return {
    load,
    draw,
    scheduleNextStep,
    stop: () => {
      stopTimer();
      sim?.free();
      sim = null;
    },
    stepHours: (hours) => {
      if (!sim) return;
      sim.advance(hours * 3600);
      uploadTextures();
      draw();
    },
    setTemp: (tempC) => {
      if (!sim) return;
      sim.setTemp(tempC);
      uploadTextures();
      draw();
    },
    setPrecip: (mmPerH) => {
      if (!sim) return;
      sim.setPrecip(mmPerH);
      uploadTextures();
      draw();
    },
    getSim: () => sim,
  };
}

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const snow = await loadSnow(
    new URL("../../pkg/simbiguity_snow_wasm.wasm", import.meta.url),
  );
  const exec = await WebGL2Executor.create(gl);
  // Yield once after WebGL2 program compilation so software renderers never
  // stack shader linking and initial draw into a single long main-thread task.
  await new Promise((r) => setTimeout(r, 0));

  const gardenStage = document.getElementById("garden-stage");
  const crystalStage = document.getElementById("crystal-stage");
  let state = stateFromHash(location.hash);
  let paused = state.still;

  const garden = createGardenRuntime(document, canvas, exec, snow, () => state, () => paused);
  let studio = null;

  const rebuild = () => {
    const isCrystal = state.scene === "crystal";
    if (gardenStage) gardenStage.classList.toggle("hidden", isCrystal);
    if (crystalStage) crystalStage.classList.toggle("hidden", !isCrystal);
    syncControls(document, state, paused);

    if (isCrystal) {
      garden.stop();
      studio.loadState(state.preset, state.model);
      document.body.dataset.ready = "true";
      return;
    }

    garden.load(state);
    document.body.dataset.ready = "true";
  };

  const go = (next) => {
    state = { ...state, ...next };
    paused = state.still;
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    rebuild();
  };

  studio = createCrystalStudio(document, snow, (next) => {
    go({ scene: "crystal", ...next });
  });

  bindControls(document, {
    onScene: (scene) => {
      const info = SCENE_INFO[scene];
      go({ scene, speed: info.defaultSpeed, extraHours: 0, still: false });
    },
    onSpeed: (speed) => { state = { ...state, speed }; },
    onStepHours: (hours) => garden.stepHours(hours),
    onTogglePause: () => {
      paused = !paused;
      syncControls(document, state, paused);
      if (!paused) garden.scheduleNextStep();
    },
    onRestart: () => go({ extraHours: 0, still: false }),
    onTemp: (tempC) => garden.setTemp(tempC),
    onPrecip: (mmPerH) => garden.setPrecip(mmPerH),
  });

  const DEG_TO_RAD = Math.PI / 180;
  bindOrbitZoom(
    canvas,
    () => ({
      orbit: (dYawDeg, dPitchDeg) => garden.getSim()?.orbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD),
      zoom: (factor) => garden.getSim()?.zoom(factor),
    }),
    garden.draw,
  );

  new ResizeObserver(() => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (garden.getSim() && (canvas.width !== w || canvas.height !== h)) garden.draw();
  }).observe(canvas);
  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    paused = state.still;
    rebuild();
  });
  rebuild();
}

boot(main);
