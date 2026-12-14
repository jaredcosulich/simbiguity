// demo.js — thin orchestration for the interactive 3D Wind Field showcase.
// Loads simbiguity_wind_wasm.wasm, uploads Rust-computed terrain/gust textures
// and dynamic 3D streamline ribbons into WebGL2Executor, draws the live
// vertical wind-profile chart, and binds orbit + parameter controls.

import { boot } from "../../js/boot.js";
import { loadWind } from "../../js/engines/wind.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls, syncWindSliders } from "./controls.js";
import { drawProfileChart } from "./profile-chart.js";
import { writeReadouts } from "./readouts.js";
import { hashFromState, SCENE_INFO, stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const profileCanvas = document.getElementById("profile-plot");
  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const wind = await loadWind(
    new URL("../../pkg/simbiguity_wind_wasm.wasm", import.meta.url),
  );
  const exec = await WebGL2Executor.create(gl);
  // Yield once after WebGL2 shader compilation so software renderers never
  // stack linking and initial draw into one long main-thread task.
  await new Promise((r) => setTimeout(r, 0));

  let state = stateFromHash(location.hash);
  let sim = null;
  let paused = state.still;
  let uploadedVersion = -1;
  let stepTimer = null;

  const uploadTextures = () => {
    for (const t of sim.textures()) {
      exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    }
  };

  const syncMeshes = () => {
    const v = sim.meshVersion();
    if (v !== uploadedVersion) {
      for (const m of sim.meshes()) {
        exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
      }
      uploadedVersion = v;
    }
  };

  const draw = () => {
    if (!sim) return;
    syncMeshes();
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(sim.frame(w, h));
    const r = sim.readouts();
    writeReadouts(document, r);
    drawProfileChart(profileCanvas, r);
  };

  const scheduleNextStep = () => {
    if (stepTimer !== null) {
      clearTimeout(stepTimer);
      stepTimer = null;
    }
    if (!paused && sim) stepTimer = setTimeout(runOneStep, 90);
  };

  const runOneStep = () => {
    stepTimer = null;
    if (paused || !sim) return;
    sim.advance(0.12);
    uploadTextures();
    draw();
    if (!paused) stepTimer = setTimeout(runOneStep, 90);
  };

  const updateHash = () => {
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
  };

  const rebuild = () => {
    sim?.free();
    uploadedVersion = -1;
    sim = wind.scene(state.scene);
    const info = SCENE_INFO[state.scene];
    if (
      Math.abs(state.speed - info.defaultSpeed) > 0.05 ||
      Math.abs(state.dir - info.defaultDir) > 0.5
    ) {
      sim.setWind(state.speed, state.dir);
    }
    if (Math.abs(state.roughness - info.defaultRoughness) > 0.001) {
      sim.setRoughness(state.roughness);
    }
    uploadTextures();
    syncControls(document, state, paused);
    syncWindSliders(document, state.speed, state.dir, state.roughness);
    draw();
    scheduleNextStep();
    document.body.dataset.ready = "true";
  };

  const go = (next) => {
    state = { ...state, ...next };
    paused = state.still;
    updateHash();
    rebuild();
  };

  bindControls(document, {
    onScene: (scene) => {
      const info = SCENE_INFO[scene];
      go({
        scene,
        speed: info.defaultSpeed,
        dir: info.defaultDir,
        roughness: info.defaultRoughness,
        still: false,
      });
    },
    onStepSeconds: (dt) => {
      sim.advance(dt);
      uploadTextures();
      draw();
    },
    onTogglePause: () => {
      paused = !paused;
      syncControls(document, state, paused);
      if (!paused) scheduleNextStep();
    },
    onRestart: () => {
      const info = SCENE_INFO[state.scene];
      go({
        speed: info.defaultSpeed,
        dir: info.defaultDir,
        roughness: info.defaultRoughness,
        still: false,
      });
    },
    onSpeed: (speed) => {
      state = { ...state, speed };
      updateHash();
      sim.setWind(state.speed, state.dir);
      uploadTextures();
      draw();
    },
    onDir: (dir) => {
      state = { ...state, dir };
      updateHash();
      sim.setWind(state.speed, state.dir);
      uploadTextures();
      draw();
    },
    onRoughness: (roughness) => {
      state = { ...state, roughness };
      updateHash();
      sim.setRoughness(state.roughness);
      uploadTextures();
      draw();
    },
  });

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
