// demo.js — thin orchestration for the interactive 3D Winter Garden showcase.
// Loads simbiguity_snow_wasm.wasm, uploads Rust-computed snow-coverage mask
// textures into WebGL2Executor (pbr.frag u_snow), and wires orbit + controls.

import { boot } from "../../js/boot.js";
import { loadSnow } from "../../js/engines/snow.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls, syncWeatherSliders } from "./controls.js";
import { writeReadouts } from "./readouts.js";
import { hashFromState, SCENE_INFO, stateFromHash } from "./state.js";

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

  let state = stateFromHash(location.hash);
  let sim = null;
  let paused = state.still;
  let stepTimer = null;

  const uploadTextures = () => {
    for (const t of sim.textures()) {
      exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    }
  };

  const draw = () => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(sim.frame(w, h));
    writeReadouts(document, sim.readouts());
  };

  const scheduleNextStep = () => {
    if (stepTimer !== null) {
      clearTimeout(stepTimer);
      stepTimer = null;
    }
    if (!paused && sim) stepTimer = setTimeout(runOneStep, 140);
  };

  const runOneStep = () => {
    stepTimer = null;
    if (paused || !sim) return;
    sim.advance(0.12 * state.speed);
    uploadTextures();
    draw();
    if (!paused) stepTimer = setTimeout(runOneStep, 140);
  };

  const rebuild = () => {
    sim?.free();
    sim = snow.scene(state.scene);
    for (const m of sim.meshes()) {
      exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    }
    if (state.extraHours > 0) {
      sim.advance(state.extraHours * 3600);
    }
    uploadTextures();
    syncControls(document, state, paused);
    const r = sim.readouts();
    syncWeatherSliders(document, r.air_temp_c, r.precip_mm_h);
    draw();
    scheduleNextStep();
    document.body.dataset.ready = "true";
  };

  const go = (next) => {
    state = { ...state, ...next };
    paused = state.still;
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    rebuild();
  };

  bindControls(document, {
    onScene: (scene) => {
      const info = SCENE_INFO[scene];
      go({ scene, speed: info.defaultSpeed, extraHours: 0, still: false });
    },
    onSpeed: (speed) => { state = { ...state, speed }; },
    onStepHours: (hours) => {
      sim.advance(hours * 3600);
      uploadTextures();
      draw();
    },
    onTogglePause: () => {
      paused = !paused;
      syncControls(document, state, paused);
      if (!paused) scheduleNextStep();
    },
    onRestart: () => go({ extraHours: 0, still: false }),
    onTemp: (tempC) => {
      sim.setTemp(tempC);
      uploadTextures();
      draw();
    },
    onPrecip: (mmPerH) => {
      sim.setPrecip(mmPerH);
      uploadTextures();
      draw();
    },
  });

  // Orbit & zoom pointer controls on the 3D canvas (shared orbit-input helper)
  const DEG_TO_RAD = Math.PI / 180;
  bindOrbitZoom(
    canvas,
    () => ({
      orbit: (dYawDeg, dPitchDeg) => sim?.orbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD),
      zoom: (factor) => sim?.zoom(factor),
    }),
    draw,
  );

  new ResizeObserver(() => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (sim && (canvas.width !== w || canvas.height !== h)) draw();
  }).observe(canvas);
  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    paused = state.still;
    rebuild();
  });
  rebuild();
}

boot(main);
