// Rivers and floods demo: loads simbiguity-rivers WASM and wires components together.

import { boot } from "../../js/boot.js";
import { loadRivers } from "../../js/engines/rivers.js";
import { copyForScene } from "./copy.js";
import { readoutTextFor } from "./format.js";
import { renderRiverCanvas } from "./render.js";
import { hashFromState, stateFromHash } from "./state.js";
import { Controls } from "./components/controls.js";
import { ReadoutsPanel } from "./components/readouts-panel.js";
import { SceneCopy } from "./components/scene-copy.js";
import { Tabs } from "./components/tabs.js";

const STEP_DT = 0.06;

async function main() {
  const canvas = document.getElementById("river-canvas");
  const statusEl = document.getElementById("status");
  if (statusEl) statusEl.textContent = "Loading simbiguity-rivers WebAssembly module…";

  const api = await loadRivers(
    new URL("../../pkg/simbiguity_rivers_wasm.wasm", import.meta.url),
  );
  if (statusEl) statusEl.textContent = "";

  let state = stateFromHash(location.hash);
  let snapshot = null;
  let lastStepMs = null;
  let lastTs = null;

  const tabs = new Tabs((scene) => {
    const defaults = copyForScene(scene).defaults;
    go({
      scene,
      manningN: defaults.manningN,
      rain: defaults.rain,
      damBreak: defaults.damBreak,
      weirHeight: defaults.weirHeight,
      overlay: scene === "weir" ? "froude" : "depth",
      warm: 0,
    });
  });
  const sceneCopy = new SceneCopy();
  const readouts = new ReadoutsPanel();
  const controls = new Controls({
    onRestart: () => build(),
    onBreachDam: () => {
      state = { ...state, damBreak: true };
      snapshot = api.breachDam();
      syncUrl();
      draw();
    },
    onToggleWeir: (dropped) => {
      const weirHeight = dropped ? 0.55 : 0;
      state = { ...state, weirHeight };
      snapshot = api.setWeir(weirHeight);
      syncUrl();
      draw();
    },
    onRain: (rain) => {
      state = { ...state, rain };
      snapshot = api.setRain(rain);
      syncUrl();
      draw();
    },
    onManning: (manningN) => {
      state = { ...state, manningN };
      snapshot = api.setManning(manningN);
      syncUrl();
      draw();
    },
    onOverlay: (overlay) => {
      state = { ...state, overlay };
      syncUrl();
      draw();
    },
    onArrows: (arrows) => {
      state = { ...state, arrows };
      syncUrl();
      draw();
    },
  });

  function syncUrl() {
    history.replaceState(null, "", hashFromState(state));
  }

  function resizeCanvas() {
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = Math.max(320, Math.round((canvas.clientWidth || 640) * dpr));
    const h = Math.max(240, Math.round((canvas.clientHeight || 480) * dpr));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
  }

  function draw() {
    if (!snapshot) return;
    resizeCanvas();
    renderRiverCanvas(canvas, snapshot, {
      overlay: state.overlay,
      arrows: state.arrows,
    });
    readouts.show(readoutTextFor(snapshot.readouts, lastStepMs));
  }

  function build() {
    document.body.dataset.ready = "false";
    const t0 = performance.now();
    snapshot = api.createScene({
      scene: state.scene,
      manningN: state.manningN,
      rainMmHr: state.rain,
      damBroken: state.damBreak,
      weirHeight: state.weirHeight,
    });
    if (state.warm > 0) {
      const nSteps = Math.max(1, Math.round(state.warm / STEP_DT));
      snapshot = api.step(nSteps, STEP_DT);
    }
    lastStepMs = performance.now() - t0;
    tabs.show(state.scene);
    sceneCopy.show(state.scene);
    controls.sync(state);
    draw();
    document.body.dataset.ready = "true";
  }

  function go(next) {
    state = { ...state, ...next };
    syncUrl();
    build();
  }

  function tick(ts) {
    if (lastTs !== null && !controls.paused && snapshot) {
      const dtWall = Math.min((ts - lastTs) / 1000, 0.08);
      if (dtWall > 0.01) {
        const t0 = performance.now();
        snapshot = api.step(2, STEP_DT);
        lastStepMs = (performance.now() - t0) / 2;
        draw();
      }
    }
    lastTs = ts;
    requestAnimationFrame(tick);
  }

  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    build();
  });

  build();
  requestAnimationFrame(tick);
}

boot(main);
