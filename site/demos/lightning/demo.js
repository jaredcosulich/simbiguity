// Lightning & branching discharges demo: loads simbiguity-lightning WASM and wires components together.

import { boot } from "../../js/boot.js";
import { loadLightning } from "../../js/engines/lightning.js";
import { copyForScene } from "./copy.js";
import { readoutTextFor } from "./format.js";
import { renderLightningCanvas } from "./render.js";
import { hashFromState, stateFromHash } from "./state.js";
import { Controls } from "./components/controls.js";
import { ReadoutsPanel } from "./components/readouts-panel.js";
import { SceneCopy } from "./components/scene-copy.js";
import { Tabs } from "./components/tabs.js";

function resizeCanvas(canvas) {
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const w = Math.max(320, Math.round((canvas.clientWidth || 640) * dpr));
  const h = Math.max(240, Math.round((canvas.clientHeight || 480) * dpr));
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
}

async function main() {
  const canvas = document.getElementById("lightning-canvas");
  const statusEl = document.getElementById("status");
  if (statusEl) statusEl.textContent = "Loading simbiguity-lightning WebAssembly module…";

  const api = await loadLightning(
    new URL("../../pkg/simbiguity_lightning_wasm.wasm", import.meta.url),
  );
  if (statusEl) statusEl.textContent = "";

  let state = stateFromHash(location.hash);
  let snapshot = null;
  let lastElapsedMs = null;

  const syncUrl = () => history.replaceState(null, "", hashFromState(state));

  const readouts = new ReadoutsPanel();
  const sceneCopy = new SceneCopy();

  function draw() {
    if (!snapshot) return;
    resizeCanvas(canvas);
    renderLightningCanvas(canvas, snapshot, {
      scene: state.scene,
      showField: state.showField,
      showSphere: state.showSphere,
    });
    readouts.show(readoutTextFor(state.scene, snapshot.readouts, lastElapsedMs));
  }

  function applyParams(patch, measureTime) {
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
  }

  function triggerNewStrike() {
    state = { ...state, seed: state.seed + 1, batch: 0 };
    const t0 = performance.now();
    snapshot = api.strike(state.seed);
    lastElapsedMs = performance.now() - t0;
    syncUrl();
    draw();
  }

  const tabs = new Tabs((nextScene) => {
    const d = copyForScene(nextScene).defaults;
    state = {
      scene: nextScene,
      eta: d.eta,
      seed: d.seed,
      rodHeight: d.rodHeight,
      sphereRadius: d.sphereRadius,
      showSphere: d.showSphere,
      listenerDist: d.listenerDist,
      showField: d.showField,
      batch: 0,
    };
    syncUrl();
    build();
  });

  const controls = new Controls({
    onStrike: triggerNewStrike,
    onBatch: (count) => {
      const t0 = performance.now();
      snapshot = api.runBatch(count);
      state = { ...state, seed: state.seed + count };
      lastElapsedMs = (performance.now() - t0) / count;
      syncUrl();
      draw();
    },
    onShowField: (showField) => {
      state = { ...state, showField };
      syncUrl();
      draw();
    },
    onShowSphere: (showSphere) => {
      state = { ...state, showSphere };
      syncUrl();
      draw();
    },
    onEta: (eta) => applyParams({ eta }, true),
    onRodHeight: (rodHeight) => applyParams({ rodHeight }, true),
    onSphereRadius: (sphereRadius) => applyParams({ sphereRadius }, true),
    onListenerDist: (listenerDist) => applyParams({ listenerDist }, false),
  });

  function build() {
    document.body.dataset.ready = "false";
    const t0 = performance.now();
    snapshot = api.createScene({
      scene: state.scene,
      eta: state.eta,
      seed: state.seed,
      rodHeight: state.rodHeight,
      sphereRadius: state.sphereRadius,
      listenerDist: state.listenerDist,
    });
    if (state.batch > 0 && (state.scene === "storm" || state.scene === "rod")) {
      snapshot = api.runBatch(state.batch);
    }
    lastElapsedMs = performance.now() - t0;
    tabs.show(state.scene);
    sceneCopy.show(state.scene);
    controls.sync(state);
    draw();
    document.body.dataset.ready = "true";
  }

  canvas.addEventListener("click", triggerNewStrike);
  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    build();
  });

  build();
}

boot(main);
