// Photorealistic 3D storm lightning demo: loads simbiguity-lightning WASM in a
// dedicated Web Worker off the main thread (with main-thread fallback), drives
// warm-started incremental leader growth across 60 fps frames, and replays
// Rust-encoded HDR draw commands on WebGL2Executor.

import { boot } from "../../js/boot.js";
import { isSoftwareExecutor, preferWorker } from "../../js/engines/bridge.js";
import { loadLightning } from "../../js/engines/lightning.js";
import { FramePacer, startFrameLoop } from "../../js/frame-pacer.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { StormAnimator } from "./animator.js";
import { createLightningController } from "./controller.js";
import { Viewport3D } from "./render.js";
import { hashFromState, sceneDefaultsState, stateFromHash } from "./state.js";
import { bindViewportResize, createLightningWorkerPresenter } from "./worker-presenter.js";
import { Controls } from "./components/controls.js";
import { ReadoutsPanel } from "./components/readouts-panel.js";
import { SceneCopy } from "./components/scene-copy.js";
import { Tabs } from "./components/tabs.js";

async function main() {
  const canvas = document.getElementById("lightning-canvas");
  const statusEl = document.getElementById("status");
  const setStatus = (text) => {
    if (statusEl) statusEl.textContent = text;
  };
  setStatus("Loading simbiguity-lightning 3D WebAssembly engine…");

  const api = await loadLightning(
    new URL("../../pkg/simbiguity_lightning_wasm.wasm", import.meta.url),
    { worker: preferWorker() },
  );
  const { isWorker, worker } = api;
  if (document.body?.dataset) {
    document.body.dataset.simThread = isWorker ? "worker" : "main";
  }

  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  if (!gl) {
    setStatus("WebGL2 is required for the 3D storm lightning viewport.");
    return;
  }
  const exec = await WebGL2Executor.create(gl);
  const viewport = isWorker ? null : new Viewport3D(canvas, api, exec);
  const pacer = new FramePacer({ budgetMs: 1000 / 60 });
  setStatus("");

  let state = stateFromHash(location.hash);
  const readouts = new ReadoutsPanel();
  const sceneCopy = new SceneCopy();
  const syncUrl = () => history.replaceState(null, "", hashFromState(state));

  const presenter = createLightningWorkerPresenter({
    canvas,
    exec,
    worker,
    readouts,
    softwareRenderer: isSoftwareExecutor(exec),
    getScene: () => state.scene,
  });

  const tabs = new Tabs((nextScene) => {
    animator.stopReturnStroke();
    setStatus("");
    state = sceneDefaultsState(nextScene);
    syncUrl();
    void controller.build();
  });

  const controls = new Controls({
    onStrike: () => { void controller.triggerNewStrike(); },
    onBatch: (count) => { void controller.runBatch(count); },
    onShowField: (showField) => { void controller.toggleViewFlag({ showField }); },
    onShowSphere: (showSphere) => { void controller.toggleViewFlag({ showSphere }); },
    onEta: (eta) => { void controller.applyParams({ eta }, true); },
    onRodHeight: (rodHeight) => { void controller.applyParams({ rodHeight }, true); },
    onSphereRadius: (sphereRadius) => { void controller.applyParams({ sphereRadius }, true); },
    onListenerDist: (listenerDist) => { void controller.applyParams({ listenerDist }, false); },
  });

  const controller = createLightningController({
    api,
    viewport,
    presenter,
    readouts,
    tabs,
    sceneCopy,
    controls,
    getState: () => state,
    setState: (next) => {
      state = next;
      return state;
    },
    syncUrl,
    onReady: (ready) => {
      document.body.dataset.ready = ready ? "true" : "false";
    },
  });

  const animator = new StormAnimator({
    onLeaderStart: controller.onLeaderStart,
    onTick: controller.onTick,
    onStatus: setStatus,
  });
  controller.attachAnimator(animator);

  startFrameLoop((_dt, _scale, timing) => {
    if (!isWorker) return false;
    const snap = controller.consumePendingRender();
    if (!snap) return false;
    if (snap.stepMs > 0) timing.stepMs = snap.stepMs;
    if (snap.encodeMs > 0) timing.encodeMs = snap.encodeMs;
    return Boolean(presenter.present(snap));
  }, pacer);

  bindOrbitZoom(canvas, controller.cameraTarget, () => {
    if (!isWorker) controller.renderMain();
  });
  canvas.addEventListener("dblclick", () => { void controller.triggerNewStrike(); });
  bindViewportResize(canvas, controller.handleResize, controller.hasSnapshot);

  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    void controller.build();
  });

  void controller.build();
}

boot(main);
