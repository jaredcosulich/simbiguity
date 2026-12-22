// The fluids demo: loads the engine (in a dedicated Web Worker off the main
// thread when supported, with a main-thread fallback) and wires the page's
// parts together. Each part lives in ./components/; presentation and runtime
// orchestration live in ./presenter.js and ./runtime.js.

import { boot } from "../../js/boot.js";
import { isSoftwareExecutor, preferWorker } from "../../js/engines/bridge.js";
import { loadFluids } from "../../js/engines/fluids.js";
import { FramePacer } from "../../js/frame-pacer.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { createFluidsPresenter } from "./presenter.js";
import { createFluidsRuntime } from "./runtime.js";
import { hashFromState, solverOptionsFromHash, stateFromHash } from "./state.js";
import { chooseExecutionPath } from "./stepping.js";
import { Tabs } from "./components/tabs.js";
import { SceneCopy } from "./components/scene-copy.js";
import { Controls } from "./components/controls.js";
import { ReadoutsPanel } from "./components/readouts-panel.js";
import { bindStir } from "./components/stir-input.js";
import { bindPebbles } from "./components/pebble-input.js";

async function main() {
  const viewCanvas = document.getElementById("view");
  const tankCanvas = document.getElementById("tank");
  const gl = viewCanvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });

  const execPath = chooseExecutionPath({ supportsWorker: preferWorker() });
  const loaded = await loadFluids(
    new URL("../../pkg/simbiguity_fluids_wasm.wasm", import.meta.url),
    { worker: execPath === "worker" },
  );
  const { fluids, isWorker, worker } = loaded;
  if (document.body?.dataset) {
    document.body.dataset.simThread = isWorker ? "worker" : "main";
    document.body.dataset.simPath = isWorker ? "worker" : "main";
  }
  const exec = await WebGL2Executor.create(gl);
  const pacer = new FramePacer({ budgetMs: 1000 / 60 });

  let state = stateFromHash(location.hash);
  let opts = solverOptionsFromHash(location.hash);
  let dye0 = null;

  const tabs = new Tabs((view) => go({ view, warm: 0, swirl: false }));
  const sceneCopy = new SceneCopy();
  const readouts = new ReadoutsPanel();

  const presenter = createFluidsPresenter({
    viewCanvas,
    tankCanvas,
    exec,
    worker,
    readouts,
    softwareRenderer: isSoftwareExecutor(exec),
    getView: () => state.view,
    getDye0: () => dye0,
  });

  const controls = new Controls({
    restart: () => { void runtime.build(); },
    swirl: () => runtime.swirl(),
    onResolution: (resolution) => {
      opts = { ...opts, resolution };
      void runtime.build();
    },
    onSolver: (solver) => {
      opts = { ...opts, solver };
      void runtime.build();
    },
    onDebugBand: (debugBand) => {
      opts = { ...opts, debugBand };
      runtime.setDebugBand(debugBand);
    },
  });
  const origToggle = controls.toggle.bind(controls);
  controls.toggle = () => {
    origToggle();
    runtime.setPaused(controls.paused);
  };
  if (controls.resolution) controls.resolution.value = opts.resolution;
  if (controls.solver) controls.solver.value = opts.solver;
  controls.setDebugBand(opts.debugBand);

  const runtime = createFluidsRuntime({
    fluids,
    isWorker,
    worker,
    exec,
    pacer,
    presenter,
    viewCanvas,
    tankCanvas,
    tabs,
    sceneCopy,
    controls,
    getState: () => state,
    getOpts: () => opts,
    setDye0: (value) => { dye0 = value; },
    onReady: (ready) => {
      document.body.dataset.ready = ready ? "true" : "false";
    },
  });

  function go(next) {
    state = { ...state, ...next };
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    void runtime.build();
  }

  bindOrbitZoom(viewCanvas, runtime.cameraTarget, runtime.drawMainIfPaused);
  bindStir(tankCanvas, runtime.stirTarget);
  bindPebbles(tankCanvas, document.getElementById("drop"), () => state.view === "ripple", runtime.dropTarget);
  new ResizeObserver(() => runtime.handleResize()).observe(viewCanvas);

  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    opts = solverOptionsFromHash(location.hash);
    if (controls.resolution) controls.resolution.value = opts.resolution;
    if (controls.solver) controls.solver.value = opts.solver;
    controls.setDebugBand(opts.debugBand);
    void runtime.build();
  });

  await runtime.build();
}

boot(main);
