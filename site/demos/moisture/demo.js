// demo.js — thin orchestration for the interactive 3D moisture showcase.
// Loads simbiguity_moisture_wasm.wasm, uploads dynamic wet_material PBR
// textures into WebGL2Executor, and composes controls, readouts and pointer.

import { boot } from "../../js/boot.js";
import { loadMoisture } from "../../js/engines/moisture.js";
import { FramePacer, startFrameLoop } from "../../js/frame-pacer.js";
import { pickExecutor } from "../../js/renderer-select.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncAirSliders, syncControls } from "./controls.js";
import { bindCanvasPointer } from "./pointer.js";
import { writeReadouts } from "./readouts.js";
import {
  frameStepSeconds,
  hashFromState,
  SCENE_INFO,
  stateFromHash,
  warmUpSimulation,
} from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const moisture = await loadMoisture(
    new URL("../../pkg/simbiguity_moisture_wasm.wasm", import.meta.url),
  );
  const exec = await pickExecutor(canvas, {
    webglAttributes: { antialias: true, preserveDrawingBuffer: true },
  });

  const pacer = new FramePacer();
  let state = stateFromHash(location.hash);
  let sim = null;
  let paused = state.still;
  let dirty = true;

  const uploadTextures = () => {
    for (const t of sim.textures()) exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  };

  const draw = (scale = pacer.scale, timing = null) => {
    const dpr = (window.devicePixelRatio || 1) * scale;
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    const encStart = timing ? performance.now() : 0;
    const cmds = sim.frame(w, h);
    if (timing) timing.encodeMs = performance.now() - encStart;
    exec.execute(cmds);
    writeReadouts(document, sim.readouts(), state.scene);
  };

  const rebuild = () => {
    sim?.free();
    sim = moisture.scene(state.scene);
    for (const m of sim.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    if (state.t > 0) warmUpSimulation(sim, state.t);
    uploadTextures();
    syncControls(document, state, paused);
    const r = sim.readouts();
    syncAirSliders(document, r.temp_c, r.rh_pct);
    draw();
    dirty = false;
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
      go({ scene, liquid: info.defaultLiquid, speed: info.defaultSpeed, t: 0, still: false });
    },
    onLiquid: (liquid) => {
      state = { ...state, liquid };
      syncControls(document, state, paused);
    },
    onDripCentre: () => {
      const code = moisture.LIQUIDS[state.liquid] ?? moisture.LIQUIDS.tea;
      sim.drip(state.scene === "plaster" ? 0.25 : 0.5, 0.5, code);
      uploadTextures();
      dirty = true;
      if (paused) {
        draw();
        dirty = false;
      }
    },
    onSpeed: (speed) => { state = { ...state, speed }; },
    onTogglePause: () => {
      paused = !paused;
      syncControls(document, state, paused);
    },
    onRestart: () => go({ t: 0, still: false }),
    onAir: (temp, rh) => {
      sim.setAir(temp, rh / 100);
      writeReadouts(document, sim.readouts(), state.scene);
    },
  });

  bindCanvasPointer(
    canvas,
    {
      onOrbit: (dYaw, dPitch) => {
        sim.orbit(dYaw, dPitch);
        dirty = true;
      },
      onZoom: (factor) => {
        sim.zoom(factor);
        dirty = true;
      },
      onDripAt: (px, py) => {
        const code = moisture.LIQUIDS[state.liquid] ?? moisture.LIQUIDS.tea;
        if (sim.dripScreen(px, py, canvas.width, canvas.height, code)) {
          uploadTextures();
          dirty = true;
        }
      },
    },
    () => (window.devicePixelRatio || 1) * pacer.scale,
  );

  new ResizeObserver(() => {
    dirty = true;
  }).observe(canvas);
  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    paused = state.still;
    rebuild();
  });

  rebuild();

  startFrameLoop((dt, scale, timing) => {
    if (!sim) return false;
    if (paused) {
      if (!dirty) return false;
      dirty = false;
      draw(scale, timing);
      return true;
    }
    const simDt = frameStepSeconds(dt, state.speed);
    if (simDt > 0) {
      const stepStart = performance.now();
      sim.advance(simDt);
      timing.stepMs = performance.now() - stepStart;
      uploadTextures();
    } else if (!dirty) {
      return false;
    }
    dirty = false;
    draw(scale, timing);
    return true;
  }, pacer);
}

boot(main);
