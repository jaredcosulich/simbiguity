// Photorealistic 3D storm lightning demo: loads simbiguity-lightning WASM,
// drives the WebGL2Executor HDR viewport, orbit/zoom camera, and return-stroke animation.

import { boot } from "../../js/boot.js";
import { loadLightning } from "../../js/engines/lightning.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { StormAnimator } from "./animator.js";
import { readoutTextFor } from "./format.js";
import { resizeCanvas, Viewport3D } from "./render.js";
import { hashFromState, sceneDefaultsState, stateFromHash } from "./state.js";
import { Controls } from "./components/controls.js";
import { ReadoutsPanel } from "./components/readouts-panel.js";
import { SceneCopy } from "./components/scene-copy.js";
import { Tabs } from "./components/tabs.js";

const DEG_TO_RAD = Math.PI / 180;
const yieldTask = () => new Promise((resolve) => setTimeout(resolve, 0));

function bindViewportResize(canvas, viewport, hasSnapshot) {
  if (typeof ResizeObserver === "undefined") return;
  new ResizeObserver(() => {
    if (!hasSnapshot()) return;
    const prevW = canvas.width;
    const prevH = canvas.height;
    const [w, h] = resizeCanvas(canvas, window.devicePixelRatio || 1);
    if (w !== prevW || h !== prevH) {
      viewport.render(window.devicePixelRatio || 1);
    }
  }).observe(canvas);
}

async function main() {
  const canvas = document.getElementById("lightning-canvas");
  const statusEl = document.getElementById("status");
  const setStatus = (text) => {
    if (statusEl) statusEl.textContent = text;
  };
  setStatus("Loading simbiguity-lightning 3D WebAssembly engine…");

  const api = await loadLightning(
    new URL("../../pkg/simbiguity_lightning_wasm.wasm", import.meta.url),
  );
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  if (!gl) {
    setStatus("WebGL2 is required for the 3D storm lightning viewport.");
    return;
  }
  const exec = await WebGL2Executor.create(gl);
  const viewport = new Viewport3D(canvas, api, exec);
  setStatus("");

  let state = stateFromHash(location.hash);
  let snapshot = null;
  let lastElapsedMs = null;

  const syncUrl = () => history.replaceState(null, "", hashFromState(state));
  const render = () => viewport.render(window.devicePixelRatio || 1);
  const readouts = new ReadoutsPanel();
  const sceneCopy = new SceneCopy();
  const draw = () => {
    if (!snapshot) return;
    render();
    readouts.show(readoutTextFor(state.scene, snapshot.readouts, lastElapsedMs));
  };

  const animator = new StormAnimator({
    onLeaderStart: (t0) => { api.setFlashTime(t0); render(); },
    onTick: (dt) => { api.tick(dt); render(); },
    onStatus: setStatus,
  });

  const applyParams = (patch, measureTime) => {
    state = { ...state, ...patch };
    const t0 = performance.now();
    snapshot = api.setParams({
      eta: state.eta,
      rodHeight: state.rodHeight,
      sphereRadius: state.sphereRadius,
      listenerDist: state.listenerDist,
    });
    if (measureTime) lastElapsedMs = performance.now() - t0;
    syncUrl();
    draw();
  };

  const triggerNewStrike = () => {
    state = { ...state, seed: state.seed + 1, batch: 0 };
    const t0 = performance.now();
    snapshot = api.strike(state.seed);
    lastElapsedMs = performance.now() - t0;
    syncUrl();
    draw();
    animator.startReturnStroke(state.scene, snapshot.readouts);
  };

  const tabs = new Tabs((nextScene) => {
    animator.stopReturnStroke();
    setStatus("");
    state = sceneDefaultsState(nextScene);
    syncUrl();
    build();
  });

  const toggleViewFlag = (patch) => {
    state = { ...state, ...patch };
    api.setViewFlags({ showSphere: state.showSphere, showField: state.showField });
    syncUrl();
    draw();
  };

  const controls = new Controls({
    onStrike: triggerNewStrike,
    onBatch: (count) => {
      const t0 = performance.now();
      snapshot = api.runBatch(count);
      state = { ...state, seed: state.seed + count };
      lastElapsedMs = (performance.now() - t0) / count;
      syncUrl();
      draw();
      animator.startReturnStroke(state.scene, snapshot.readouts);
    },
    onShowField: (showField) => toggleViewFlag({ showField }),
    onShowSphere: (showSphere) => toggleViewFlag({ showSphere }),
    onEta: (eta) => applyParams({ eta }, true),
    onRodHeight: (rodHeight) => applyParams({ rodHeight }, true),
    onSphereRadius: (sphereRadius) => applyParams({ sphereRadius }, true),
    onListenerDist: (listenerDist) => applyParams({ listenerDist }, false),
  });

  bindOrbitZoom(
    canvas,
    () => ({
      orbit: (dYawDeg, dPitchDeg) => api.orbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD),
      zoom: (factor) => api.zoom(factor),
    }),
    render,
  );
  canvas.addEventListener("dblclick", triggerNewStrike);
  bindViewportResize(canvas, viewport, () => Boolean(snapshot));

  async function build() {
    document.body.dataset.ready = "false";
    animator.stopReturnStroke();
    await yieldTask();
    const t0 = performance.now();
    snapshot = api.createScene({
      scene: state.scene,
      eta: state.eta,
      seed: state.seed,
      rodHeight: state.rodHeight,
      sphereRadius: state.sphereRadius,
      listenerDist: state.listenerDist,
    });
    api.setViewFlags({ showSphere: state.showSphere, showField: state.showField });
    if (state.batch > 0 && (state.scene === "storm" || state.scene === "rod")) {
      snapshot = api.runBatch(state.batch);
    }
    lastElapsedMs = performance.now() - t0;
    viewport.reset();
    tabs.show(state.scene);
    sceneCopy.show(state.scene);
    controls.sync(state);
    await yieldTask();
    draw();
    document.body.dataset.ready = "true";
    animator.startCloudDrift(() => Boolean(snapshot));
  }

  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    build();
  });

  build();
}

boot(main);
