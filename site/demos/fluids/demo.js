// The fluids demo: loads the engine (in a dedicated Web Worker off the main
// thread when supported, with a main-thread fallback) and wires the page's
// parts together. Each part lives in ./components/; presentation and runtime
// orchestration live in ./presenter.js and ./runtime.js.

import { boot } from "../../js/boot.js";
import { isMtDisabled, isSoftwareExecutor, pickExecutor, preferWorker } from "../../js/engines/bridge.js";
import { loadFluids } from "../../js/engines/fluids.js";
import { FramePacer } from "../../js/frame-pacer.js";
import { acquireGpuSimContext, parseSimOverride } from "../../js/gpu-sim.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { createFluidsBenchHook } from "./bench-hook.js";
import { createFluidsPresenter } from "./presenter.js";
import { createFluidsRuntime } from "./runtime.js";
import {
  hashForViewChange, hashWithTankPreset, solverOptionsFromHash, stateFromHash, tankPresetFromHash,
} from "./state.js";
import { chooseExecutionPath } from "./stepping.js";
import { Tabs } from "./components/tabs.js";
import { SceneCopy } from "./components/scene-copy.js";
import { Controls } from "./components/controls.js";
import { ReadoutsPanel } from "./components/readouts-panel.js";
import { bindStir } from "./components/stir-input.js";
import { bindPebbles } from "./components/pebble-input.js";

function syncControlsFromOpts(controls, opts, tankOpts) {
  if (controls.resolution) controls.resolution.value = opts.resolution;
  if (controls.solver) controls.solver.value = opts.solver;
  controls.setSlice2d(opts.slice2d);
  controls.setDebugBand(opts.debugBand);
  if (tankOpts) controls.setTankPreset(tankOpts.preset, tankOpts.re);
}

function createFluidsControls({
  getRuntime, getOpts, setOpts, getTankOpts, setTankOpts, syncTankHash, clearOverrideRes,
}) {
  const controls = new Controls({
    restart: () => { void getRuntime().build(); },
    swirl: () => getRuntime().swirl(),
    onResolution: (resolution) => {
      setOpts({ ...getOpts(), resolution });
      clearOverrideRes();
      void getRuntime().build();
    },
    onSolver: (solver) => {
      setOpts({ ...getOpts(), solver });
      void getRuntime().build();
    },
    onToggleSlice: (slice2d) => {
      const next = { ...getOpts(), slice2d, debugBand: slice2d ? getOpts().debugBand : false };
      setOpts(next);
      controls.setDebugBand(next.debugBand);
      void getRuntime().build();
    },
    onDebugBand: (debugBand) => {
      const prev = getOpts();
      const wasSlice = Boolean(prev.slice2d);
      const next = { ...prev, debugBand, slice2d: debugBand ? true : prev.slice2d };
      setOpts(next);
      controls.setSlice2d(next.slice2d);
      if (debugBand && !wasSlice) void getRuntime().build();
      else getRuntime().setDebugBand(debugBand);
    },
    onTankPreset: (preset) => {
      const next = { ...getTankOpts(), preset };
      setTankOpts(next);
      syncTankHash(next);
      void getRuntime().build();
    },
    onReynolds: (re) => {
      const next = { ...getTankOpts(), re };
      setTankOpts(next);
      syncTankHash(next);
      getRuntime().setReynolds(re);
    },
  });
  const origToggle = controls.toggle.bind(controls);
  controls.toggle = () => {
    origToggle();
    getRuntime().setPaused(controls.paused);
  };
  syncControlsFromOpts(controls, getOpts(), getTankOpts());
  return controls;
}

async function main() {
  const viewCanvas = document.getElementById("view");
  const compareCanvas = document.getElementById("view-compare");
  const tankCanvas = document.getElementById("tank");

  const execPath = chooseExecutionPath({ supportsWorker: preferWorker() });
  const mtDisabled = isMtDisabled(location.search, location.hash);
  const loaded = await loadFluids(
    new URL("../../pkg/simbiguity_fluids_wasm.wasm", import.meta.url),
    { worker: execPath === "worker", threads: true, mtDisabled },
  );
  const { fluids, isWorker, worker, threads = 1 } = loaded;
  const isolated = Boolean(globalThis.crossOriginIsolated);
  if (document.body?.dataset) {
    document.body.dataset.simThread = isWorker ? "worker" : "main";
    document.body.dataset.simPath = isWorker ? "worker" : "main";
    document.body.dataset.simThreads = String(threads);
    document.body.dataset.crossOriginIsolated = String(isolated);
  }
  let simOverride = parseSimOverride(location.search, location.hash);
  const exec = await pickExecutor(viewCanvas, {
    allowFallback: simOverride.mode === "gpu" ? true : undefined,
    webglAttributes: { antialias: true, preserveDrawingBuffer: true },
  });
  let gpuCtx = await acquireGpuSimContext({ exec, search: location.search, hash: location.hash });
  const pacer = new FramePacer({ budgetMs: 1000 / 60 });

  let state = stateFromHash(location.hash);
  let opts = solverOptionsFromHash(location.hash, location.search);
  let tankOpts = tankPresetFromHash(location.hash, location.search);
  let dye0 = null;
  let runtime = null;

  const tabs = new Tabs((view) => go({ view, warm: 0, swirl: false }));
  const sceneCopy = new SceneCopy();
  const readouts = new ReadoutsPanel();

  const presenter = createFluidsPresenter({
    viewCanvas,
    compareCanvas,
    tankCanvas,
    exec,
    worker,
    readouts,
    softwareRenderer: isSoftwareExecutor(exec),
    threadInfo: { threads, isolated, mtDisabled },
    getView: () => state.view,
    getSlice2d: () => Boolean(opts.slice2d || opts.debugBand),
    getTankOpts: () => tankOpts,
    getDye0: () => dye0,
  });

  function syncTankHash(nextTank) {
    if (state.view !== "tank") return;
    const nextHash = hashWithTankPreset(location.hash, nextTank);
    history.replaceState(null, "", nextHash || location.pathname + location.search);
  }

  const controls = createFluidsControls({
    getRuntime: () => runtime,
    getOpts: () => opts,
    setOpts: (next) => { opts = next; },
    getTankOpts: () => tankOpts,
    setTankOpts: (next) => { tankOpts = next; },
    syncTankHash,
    clearOverrideRes: () => { simOverride = { ...simOverride, resolution: null }; },
  });

  runtime = createFluidsRuntime({
    doc: document,
    fluids,
    isWorker,
    worker,
    exec,
    pacer,
    presenter,
    viewCanvas,
    compareCanvas,
    tankCanvas,
    tabs,
    sceneCopy,
    controls,
    readouts,
    getState: () => state,
    getOpts: () => opts,
    getTankOpts: () => tankOpts,
    getGpuCtx: () => gpuCtx,
    getSimOverride: () => simOverride,
    setDye0: (value) => { dye0 = value; },
    onReady: (ready) => {
      document.body.dataset.ready = ready ? "true" : "false";
      const loadingEl = document.getElementById("r-loading");
      if (loadingEl) {
        loadingEl.hidden = Boolean(ready);
        loadingEl.textContent = ready ? "" : "Loading…";
      }
    },
  });

  function go(next) {
    state = { ...state, ...next };
    const nextHash = hashForViewChange(location.hash, state, tankOpts);
    history.replaceState(null, "", nextHash || location.pathname + location.search);
    simOverride = parseSimOverride(location.search, location.hash);
    void (async () => {
      gpuCtx = await acquireGpuSimContext({ exec, search: location.search, hash: location.hash });
      await runtime.build();
    })();
  }

  bindOrbitZoom(viewCanvas, runtime.cameraTarget, runtime.drawMainIfPaused);
  if (compareCanvas) {
    bindOrbitZoom(compareCanvas, runtime.cameraTarget, runtime.drawMainIfPaused);
  }
  bindStir(tankCanvas, runtime.stirTarget);
  bindPebbles(tankCanvas, document.getElementById("drop"), () => state.view === "ripple", runtime.dropTarget);
  new ResizeObserver(() => runtime.handleResize()).observe(viewCanvas);

  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    opts = solverOptionsFromHash(location.hash, location.search);
    tankOpts = tankPresetFromHash(location.hash, location.search);
    simOverride = parseSimOverride(location.search, location.hash);
    syncControlsFromOpts(controls, opts, tankOpts);
    void (async () => {
      gpuCtx = await acquireGpuSimContext({ exec, search: location.search, hash: location.hash });
      await runtime.build();
    })();
  });

  window.__fluidsBench = createFluidsBenchHook({
    runtime,
    fluids,
    isWorker,
    worker,
    threads,
    isolated,
  });

  await runtime.build();
}

boot(main);
