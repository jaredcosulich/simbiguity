// controller.js — Orchestrates lightning scene builds, incremental leader
// stepping, parameter updates, batch runs, and camera/resize commands across
// worker and main-thread execution paths.

import { DEFAULT_GROWTH_STEPS_PER_FRAME } from "./animator.js";
import { readoutTextFor } from "./format.js";

const DEG_TO_RAD = Math.PI / 180;

/** Yields one macrotask so the browser can paint UI state transitions. */
export const yieldTask = () => new Promise((resolve) => setTimeout(resolve, 0));

function renderMainView(ctx) {
  if (ctx.viewport) ctx.viewport.render(ctx.getDpr());
}

function drawCurrentSnapshot(ctx) {
  if (!ctx.snapshot) return;
  if (ctx.isWorker) {
    ctx.presenter.present(ctx.snapshot);
  } else {
    renderMainView(ctx);
    ctx.readouts.show(
      readoutTextFor(ctx.getState().scene, ctx.snapshot.readouts, ctx.presenter.getLastElapsedMs()),
    );
  }
}

function startIncrementalLeader(ctx, gen) {
  ctx.animator.startIncrementalStrike(ctx.getState().scene, {
    stepsPerFrame: DEFAULT_GROWTH_STEPS_PER_FRAME,
    stepGrowth: async (steps) => {
      if (gen !== ctx.buildGen) return { done: true };
      if (ctx.isWorker) {
        const [w, h] = ctx.presenter.measureDims();
        const snap = await ctx.worker.cmd("stepGrowth", { steps, width: w, height: h });
        if (gen !== ctx.buildGen) return { done: true };
        ctx.snapshot = snap;
        ctx.pendingWorkerRender = snap;
        return { done: Boolean(snap.growthDone), readouts: snap.readouts, stepMs: snap.stepMs };
      }
      const t0 = ctx.now();
      const done = ctx.api.stepGrowth(steps);
      const stepMs = ctx.now() - t0;
      ctx.snapshot = ctx.api.snapshot();
      ctx.presenter.setLastElapsedMs(stepMs);
      drawCurrentSnapshot(ctx);
      return { done, readouts: ctx.snapshot.readouts, stepMs };
    },
    onComplete: () => {
      if (gen === ctx.buildGen) ctx.onReady(true);
    },
  });
}

async function buildWorkerScene(ctx, gen, state, incremental) {
  ctx.worker.resetGpuAssets();
  const [w, h] = ctx.presenter.measureDims();
  const snap = await ctx.worker.cmd("createScene", {
    scene: state.scene,
    eta: state.eta,
    seed: state.seed,
    rodHeight: state.rodHeight,
    sphereRadius: state.sphereRadius,
    listenerDist: state.listenerDist,
    showSphere: state.showSphere,
    showField: state.showField,
    batch: state.batch,
    incremental,
    width: w,
    height: h,
  });
  if (gen !== ctx.buildGen) return;
  ctx.snapshot = snap;
  ctx.presenter.present(snap, { sync: true });
  if (gen !== ctx.buildGen) return;
  if (incremental) {
    startIncrementalLeader(ctx, gen);
  } else {
    ctx.onReady(true);
  }
  ctx.animator.startCloudDrift(() => Boolean(ctx.snapshot));
}

async function buildMainScene(ctx, gen, state, incremental) {
  const t0 = ctx.now();
  const args = {
    scene: state.scene,
    eta: state.eta,
    seed: state.seed,
    rodHeight: state.rodHeight,
    sphereRadius: state.sphereRadius,
    listenerDist: state.listenerDist,
  };
  ctx.snapshot = incremental ? ctx.api.createSceneIncremental(args) : ctx.api.createScene(args);
  ctx.api.setViewFlags({ showSphere: state.showSphere, showField: state.showField });
  if (!incremental && state.batch > 0 && (state.scene === "storm" || state.scene === "rod")) {
    ctx.snapshot = ctx.api.runBatch(state.batch);
  }
  ctx.presenter.setLastElapsedMs(ctx.now() - t0);
  ctx.viewport.reset();
  await ctx.yieldTask();
  if (gen !== ctx.buildGen) return;
  drawCurrentSnapshot(ctx);
  if (incremental) {
    startIncrementalLeader(ctx, gen);
  } else {
    ctx.onReady(true);
  }
  ctx.animator.startCloudDrift(() => Boolean(ctx.snapshot));
}

async function applyControllerParams(ctx, patch, measureTime) {
  const gen = ctx.buildGen;
  const state = ctx.setState({ ...ctx.getState(), ...patch });
  ctx.syncUrl();
  const params = {
    eta: state.eta,
    rodHeight: state.rodHeight,
    sphereRadius: state.sphereRadius,
    listenerDist: state.listenerDist,
  };
  if (ctx.isWorker) {
    const [w, h] = ctx.presenter.measureDims();
    const snap = await ctx.worker.cmd("setParams", { ...params, width: w, height: h });
    if (gen !== ctx.buildGen) return;
    if (measureTime && snap.stepMs > 0) ctx.presenter.setLastElapsedMs(snap.stepMs);
    ctx.snapshot = snap;
    ctx.presenter.present(snap);
    return;
  }
  const t0 = ctx.now();
  ctx.snapshot = ctx.api.setParams(params);
  if (measureTime) ctx.presenter.setLastElapsedMs(ctx.now() - t0);
  drawCurrentSnapshot(ctx);
}

async function triggerControllerStrike(ctx) {
  const gen = ctx.buildGen;
  ctx.animator.stopReturnStroke();
  const state = ctx.setState({ ...ctx.getState(), seed: ctx.getState().seed + 1, batch: 0 });
  ctx.syncUrl();
  if (ctx.isWorker) {
    const [w, h] = ctx.presenter.measureDims();
    const snap = await ctx.worker.cmd("beginStrike", { seed: state.seed, width: w, height: h });
    if (gen !== ctx.buildGen) return;
    ctx.snapshot = snap;
    ctx.presenter.present(snap);
    startIncrementalLeader(ctx, gen);
    return;
  }
  const t0 = ctx.now();
  ctx.snapshot = ctx.api.beginStrike(state.seed);
  ctx.presenter.setLastElapsedMs(ctx.now() - t0);
  drawCurrentSnapshot(ctx);
  startIncrementalLeader(ctx, gen);
}

async function runControllerBatch(ctx, count) {
  const gen = ctx.buildGen;
  ctx.animator.stopReturnStroke();
  if (ctx.isWorker) {
    const [w, h] = ctx.presenter.measureDims();
    const snap = await ctx.worker.cmd("runBatch", { count, width: w, height: h });
    if (gen !== ctx.buildGen) return;
    const state = ctx.setState({ ...ctx.getState(), seed: ctx.getState().seed + count });
    ctx.syncUrl();
    ctx.snapshot = snap;
    ctx.presenter.present(snap);
    ctx.animator.startReturnStroke(state.scene, snap.readouts);
    return;
  }
  const t0 = ctx.now();
  ctx.snapshot = ctx.api.runBatch(count);
  const state = ctx.setState({ ...ctx.getState(), seed: ctx.getState().seed + count });
  ctx.presenter.setLastElapsedMs((ctx.now() - t0) / count);
  ctx.syncUrl();
  drawCurrentSnapshot(ctx);
  ctx.animator.startReturnStroke(state.scene, ctx.snapshot.readouts);
}

async function toggleControllerViewFlag(ctx, patch) {
  const gen = ctx.buildGen;
  const state = ctx.setState({ ...ctx.getState(), ...patch });
  ctx.syncUrl();
  const flags = { showSphere: state.showSphere, showField: state.showField };
  if (ctx.isWorker) {
    const [w, h] = ctx.presenter.measureDims();
    const snap = await ctx.worker.cmd("setViewFlags", { ...flags, width: w, height: h });
    if (gen !== ctx.buildGen) return;
    ctx.snapshot = snap;
    ctx.presenter.present(snap);
    return;
  }
  ctx.api.setViewFlags(flags);
  drawCurrentSnapshot(ctx);
}

function makeCameraTarget(ctx) {
  return {
    orbit: (dYawDeg, dPitchDeg) => {
      if (ctx.isWorker) {
        const [w, h] = ctx.presenter.measureDims();
        void ctx.worker
          .cmd("orbit", {
            dYawRad: dYawDeg * DEG_TO_RAD,
            dPitchRad: dPitchDeg * DEG_TO_RAD,
            width: w,
            height: h,
          })
          .then((snap) => {
            ctx.pendingWorkerRender = snap;
          });
      } else {
        ctx.api.orbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD);
      }
    },
    zoom: (factor) => {
      if (ctx.isWorker) {
        const [w, h] = ctx.presenter.measureDims();
        void ctx.worker.cmd("zoom", { factor, width: w, height: h }).then((snap) => {
          ctx.pendingWorkerRender = snap;
        });
      } else {
        ctx.api.zoom(factor);
      }
    },
  };
}

/**
 * Creates the controller managing lightning simulation state, worker vs
 * main-thread commands, incremental leader stepping, and display scheduling.
 */
export function createLightningController({
  api,
  viewport,
  presenter,
  readouts,
  tabs,
  sceneCopy,
  controls,
  getState,
  setState,
  syncUrl,
  onReady = () => {},
  getDpr = () => (typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1),
  now = () => performance.now(),
  yieldFn = yieldTask,
}) {
  const ctx = {
    api,
    isWorker: api.isWorker,
    worker: api.worker,
    viewport,
    presenter,
    readouts,
    tabs,
    sceneCopy,
    controls,
    getState,
    setState,
    syncUrl,
    onReady,
    getDpr,
    now,
    yieldTask: yieldFn,
    animator: null,
    snapshot: null,
    pendingWorkerRender: null,
    buildGen: 0,
  };

  async function build() {
    ctx.buildGen += 1;
    const gen = ctx.buildGen;
    onReady(false);
    ctx.animator.stopReturnStroke();
    ctx.pendingWorkerRender = null;
    await yieldFn();
    if (gen !== ctx.buildGen) return;
    const state = getState();
    tabs.show(state.scene);
    sceneCopy.show(state.scene);
    controls.sync(state);
    if (ctx.isWorker) {
      await buildWorkerScene(ctx, gen, state, Boolean(state.grow));
    } else {
      await buildMainScene(ctx, gen, state, Boolean(state.grow));
    }
  }

  return {
    attachAnimator: (animator) => { ctx.animator = animator; },
    build,
    applyParams: (patch, measureTime) => applyControllerParams(ctx, patch, measureTime),
    triggerNewStrike: () => triggerControllerStrike(ctx),
    runBatch: (count) => runControllerBatch(ctx, count),
    toggleViewFlag: (patch) => toggleControllerViewFlag(ctx, patch),
    renderMain: () => renderMainView(ctx),
    hasSnapshot: () => Boolean(ctx.snapshot),
    consumePendingRender: () => {
      const snap = ctx.pendingWorkerRender;
      ctx.pendingWorkerRender = null;
      return snap;
    },
    onLeaderStart: (timeS) => {
      if (ctx.isWorker) {
        const [w, h] = presenter.measureDims();
        void ctx.worker.cmd("setFlashTime", { timeS, width: w, height: h }).then((snap) => {
          ctx.pendingWorkerRender = snap;
        });
      } else {
        api.setFlashTime(timeS);
        renderMainView(ctx);
      }
    },
    onTick: (dtS) => {
      if (ctx.isWorker) {
        const [w, h] = presenter.measureDims();
        void ctx.worker.cmd("tick", { dtS, width: w, height: h }).then((snap) => {
          ctx.pendingWorkerRender = snap;
        });
      } else {
        api.tick(dtS);
        renderMainView(ctx);
      }
    },
    cameraTarget: () => makeCameraTarget(ctx),
    handleResize: (width, height) => {
      if (ctx.isWorker) {
        void ctx.worker.cmd("encode", { width, height }).then((snap) => {
          ctx.pendingWorkerRender = snap;
        });
      } else {
        renderMainView(ctx);
      }
    },
  };
}
