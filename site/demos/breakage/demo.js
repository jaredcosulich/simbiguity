import { boot } from "../../js/boot.js";
import { loadPhysics } from "../../js/engines/physics.js";
import { FramePacer, startFrameLoop } from "../../js/frame-pacer.js";
import { pickExecutor } from "../../js/renderer-select.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { breakageApi } from "./breakage.js";
import { bindControls, showReadouts, syncControls } from "./controls.js";
import { defaultFloorForPreset, stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const { bridge } = await loadPhysics(
    new URL("../../pkg/simbiguity_physics_wasm.wasm", import.meta.url),
  );
  const Breakage = breakageApi(bridge.exports);
  const exec = await pickExecutor(canvas, {
    webglAttributes: { antialias: true, preserveDrawingBuffer: true },
  });
  await new Promise((r) => setTimeout(r, 0));
  const demo = new Breakage();

  function uploadAll() {
    for (const m of demo.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
  }

  const hashState = stateFromHash(location.hash);
  const ui = {
    preset: hashState.preset,
    floor: hashState.floor ?? defaultFloorForPreset(hashState.preset),
    height: hashState.height ?? 0.75,
    paused: true,
  };

  function refresh(forcedPaused = null) {
    uploadAll();
    const r = demo.readouts();
    if (forcedPaused !== null) {
      ui.paused = forcedPaused;
      demo.pause(ui.paused);
    }
    syncControls(document, ui);
    showReadouts(document, r);
  }

  function applyPreset(name, overrides = {}) {
    ui.preset = name;
    ui.floor = overrides.floor ?? defaultFloorForPreset(name);
    if (overrides.height !== undefined && overrides.height !== null) {
      ui.height = overrides.height;
    }
    demo.preset(name);
    if (overrides.floor) demo.setFloor(overrides.floor);
    if (overrides.height !== undefined && overrides.height !== null) demo.setHeight(overrides.height);
    if (overrides.steps !== undefined && overrides.steps !== null) {
      demo.seek(overrides.steps);
    }
    const paused = overrides.paused !== undefined && overrides.paused !== null ? overrides.paused : true;
    refresh(paused);
  }

  applyPreset(hashState.preset, {
    floor: hashState.floor,
    height: hashState.height,
    steps: hashState.steps,
    paused: hashState.paused,
  });
  await new Promise((r) => setTimeout(r, 0));

  bindControls(document, canvas, demo, {
    onPreset: (name) => applyPreset(name),
    onFloor: (floor) => {
      ui.floor = floor;
      demo.setFloor(floor);
      ui.paused = false;
      refresh(false);
    },
    onHeight: (height) => {
      ui.height = height;
      if (ui.preset !== "drop-bench") {
        ui.preset = "drop-bench";
        demo.preset("drop-bench");
        demo.setFloor(ui.floor);
      }
      demo.setHeight(height);
      ui.paused = false;
      refresh(false);
    },
    onDrop: () => {
      demo.drop();
      ui.paused = false;
      refresh(false);
    },
    onPause: () => {
      ui.paused = !ui.paused;
      demo.pause(ui.paused);
      syncControls(document, ui);
    },
  });

  startFrameLoop((dt, scale) => {
    demo.frame(dt);
    showReadouts(document, demo.readouts());
    const dpr = window.devicePixelRatio * scale;
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
    if (demo.idle(w, h)) return false;
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(demo.encode(w, h));
  }, new FramePacer());

  document.body.dataset.ready = "true";
}

boot(main);
