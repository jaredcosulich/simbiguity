import { boot } from "../../js/boot.js";
import { loadPhysics } from "../../js/engines/physics.js";
import { FramePacer, startFrameLoop } from "../../js/frame-pacer.js";
import { pickExecutor } from "../../js/renderer-select.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { breakageApi } from "./breakage.js";
import { bindControls, showReadouts, syncControls } from "./controls.js";
import { defaultFloorForPreset, stateFromHash } from "./state.js";

/** Derives the initial Breakage UI control state from a parsed URL hash. */
export function initialUiState(hashState) {
  return {
    preset: hashState.preset,
    floor: hashState.floor ?? defaultFloorForPreset(hashState.preset),
    height: hashState.height ?? 0.75,
    paused: hashState.paused !== null ? hashState.paused : true,
  };
}

/** Builds the interactive preset, floor, height, drop, and pause handlers for `bindControls`. */
export function buildControlHandlers(doc, demo, ui, refresh) {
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

  return {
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
      syncControls(doc, ui);
    },
  };
}

/** Boots the Breakage demo with one WASM build and parallel bridge/renderer startup. */
export async function main(deps = {}) {
  const doc = deps.document ?? document;
  const win = deps.window ?? window;
  const loc = deps.location ?? location;
  const loadBridge = deps.loadPhysics ?? loadPhysics;
  const pickExec = deps.pickExecutor ?? pickExecutor;
  const runLoop = deps.startFrameLoop ?? startFrameLoop;
  const yieldTick = deps.yieldTick ?? (() => new Promise((r) => setTimeout(r, 0)));

  const canvas = doc.getElementById("view");
  const [{ bridge }, exec] = await Promise.all([
    loadBridge(new URL("../../pkg/simbiguity_physics_wasm.wasm", import.meta.url)),
    pickExec(canvas, {
      webglAttributes: { antialias: true, preserveDrawingBuffer: true },
    }),
  ]);
  const Breakage = breakageApi(bridge.exports);
  await yieldTick();

  const hashState = stateFromHash(loc.hash);
  const demo = Breakage.create({
    preset: hashState.preset,
    floor: hashState.floor,
    height: hashState.height,
    steps: hashState.steps,
  });

  function uploadAll() {
    for (const m of demo.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
  }

  const ui = initialUiState(hashState);

  function refresh(forcedPaused = null) {
    uploadAll();
    const r = demo.readouts();
    if (forcedPaused !== null) {
      ui.paused = forcedPaused;
      demo.pause(ui.paused);
    }
    syncControls(doc, ui);
    showReadouts(doc, r);
  }

  refresh(ui.paused);
  await yieldTick();

  bindControls(doc, canvas, demo, buildControlHandlers(doc, demo, ui, refresh));

  runLoop((dt, scale) => {
    demo.frame(dt);
    showReadouts(doc, demo.readouts());
    const dpr = win.devicePixelRatio * scale;
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
    if (demo.idle(w, h)) return false;
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(demo.encode(w, h));
  }, new FramePacer());

  doc.body.dataset.ready = "true";
  return { demo, ui };
}

if (typeof document !== "undefined") {
  boot(main);
}
