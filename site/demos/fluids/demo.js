// The fluids demo: loads the engine and wires the page's parts together.
// Each part lives in ./components/; the frame budget is in ./stepping.js.

import { boot } from "../../js/boot.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { loadFluids } from "../../js/engines/fluids.js";
import { flushAndAwaitFence } from "../../js/gl-pace.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { readoutTextFor } from "./format.js";
import {
  POOL_VIEWS,
  buildOptionsFor,
  hashFromState,
  isPixelView,
  solverOptionsFromHash,
  stateFromHash,
} from "./state.js";
import { stepsFor, warmSteps, WARM_BUDGET_MS } from "./stepping.js";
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
  const { fluids } = await loadFluids(new URL("../../pkg/simbiguity_fluids_wasm.wasm", import.meta.url));
  const exec = await WebGL2Executor.create(gl);

  let state = stateFromHash(location.hash);
  let opts = solverOptionsFromHash(location.hash);
  let sim = null;
  let owed = 0;
  let last = null;
  let dye0 = null;
  let warmLeft = 0;
  let lastStepMs = null;
  let buildGen = 0;
  let tickActive = false;
  const yieldTurn = () => new Promise((r) => setTimeout(r, 0));

  const tabs = new Tabs((view) => go({ view, warm: 0, swirl: false }));
  const sceneCopy = new SceneCopy();
  const readouts = new ReadoutsPanel();
  const controls = new Controls({
    restart: () => build(),
    swirl: () => sim.swirl(),
    onResolution: (resolution) => {
      opts = { ...opts, resolution };
      build();
    },
    onSolver: (solver) => {
      opts = { ...opts, solver };
      build();
    },
    onDebugBand: (debugBand) => {
      opts = { ...opts, debugBand };
      if (POOL_VIEWS.includes(state.view) && sim) {
        sim.setDebug(debugBand);
        draw();
      }
    },
  });
  if (controls.resolution) controls.resolution.value = opts.resolution;
  if (controls.solver) controls.solver.value = opts.solver;
  controls.setDebugBand(opts.debugBand);

  function build() {
    buildGen += 1;
    const gen = buildGen;
    sim?.free();
    const tank = state.view === "tank";
    const pool = POOL_VIEWS.includes(state.view);
    const pixels = isPixelView(state.view);
    const buildOpts = buildOptionsFor(state.view, opts.resolution, opts.solver);
    sim = tank
      ? fluids.tank(buildOpts)
      : pool
        ? fluids.pool(state.view, buildOpts)
        : fluids.room(state.view, buildOpts);
    if (pool && opts.debugBand) sim.setDebug(true);
    viewCanvas.hidden = pixels;
    tankCanvas.hidden = !pixels;
    if (!pixels) for (const m of sim.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
    dye0 = tank ? sim.readouts().smoke : null;
    if (state.swirl) sim.swirl();
    // The warm-up runs a slice per animation frame (see tick), never all at
    // once: a few seconds of 3D smoke is a few seconds of work.
    warmLeft = warmSteps(state.warm, sim.dt());
    lastStepMs = null;
    document.body.dataset.ready = "false";
    sceneCopy.show(state.view);
    tabs.show(state.view);
    owed = 0;
    if (warmLeft === 0) {
      void draw().then(() => {
        if (gen === buildGen && warmLeft === 0) document.body.dataset.ready = "true";
      });
    } else {
      updateReadouts();
    }
  }

  function updateReadouts() {
    if (!sim) return;
    const pool = POOL_VIEWS.includes(state.view);
    const perf = { iterations: sim.lastIterations(), stepMs: lastStepMs };
    readouts.show(readoutTextFor(state.view, sim.readouts(), pool, dye0, perf));
  }

  async function draw() {
    if (!sim) return;
    const gen = buildGen;
    if (isPixelView(state.view)) {
      sim.draw(tankCanvas);
    } else {
      const [w, h] = canvasSize(viewCanvas.clientWidth, viewCanvas.clientHeight, window.devicePixelRatio);
      if (viewCanvas.width !== w || viewCanvas.height !== h) {
        viewCanvas.width = w;
        viewCanvas.height = h;
      }
      const [nx, ny, nz] = sim.volumeDims();
      exec.uploadVolume(0, nx, ny, nz, sim.volume());
      const cmds = sim.frame(w, h);
      await exec.executePaced(cmds);
      if (gen !== buildGen) return;
      await flushAndAwaitFence(gl);
      if (gen !== buildGen) return;
    }
    updateReadouts();
  }

  async function tick(now) {
    if (tickActive) return;
    tickActive = true;
    const gen = buildGen;
    try {
      if (warmLeft > 0) {
        const start = performance.now();
        let ran = 0;
        while (warmLeft > 0 && performance.now() - start < WARM_BUDGET_MS) {
          sim.advance(1);
          warmLeft -= 1;
          ran += 1;
        }
        if (ran > 0) lastStepMs = (performance.now() - start) / ran;
        if (warmLeft === 0) {
          await draw();
          if (gen === buildGen) document.body.dataset.ready = "true";
        } else {
          updateReadouts();
        }
      } else if (last !== null && !controls.paused) {
        const due = stepsFor(owed, now - last, sim.dt());
        owed = due.owed;
        if (due.steps > 0) {
          const t0 = performance.now();
          sim.advance(due.steps);
          lastStepMs = (performance.now() - t0) / due.steps;
          await draw();
        }
      }
      last = performance.now();
      await yieldTurn();
    } finally {
      tickActive = false;
      requestAnimationFrame((t) => { void tick(t); });
    }
  }

  function go(next) {
    state = { ...state, ...next };
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    build();
  }

  bindOrbitZoom(viewCanvas, () => sim, draw);
  // Dragging stirs only the stir tank; on the liquid views it does nothing.
  const noStir = { stir() {} };
  bindStir(tankCanvas, () => (state.view === "tank" ? sim : noStir));
  bindPebbles(tankCanvas, document.getElementById("drop"), () => state.view === "ripple", () => sim);
  new ResizeObserver(() => { if (!isPixelView(state.view)) draw(); }).observe(viewCanvas);
  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    opts = solverOptionsFromHash(location.hash);
    if (controls.resolution) controls.resolution.value = opts.resolution;
    if (controls.solver) controls.solver.value = opts.solver;
    controls.setDebugBand(opts.debugBand);
    build();
  });

  build();
  requestAnimationFrame((t) => { void tick(t); });
}

boot(main);
