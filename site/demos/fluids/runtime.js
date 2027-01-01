// runtime.js — Worker and main-thread build, warm-up, frame-loop pacing, and
// pointer/resize input routing for the fluids demo.

import { startFrameLoop } from "../../js/frame-pacer.js";
import { createGpuSmokeSessionManager, resolveGpuSmokeConfig, updateFluidsPathBadge } from "./gpu-smoke.js";
import { POOL_VIEWS, SMOKE_VIEWS, buildOptionsFor, isPixelView, isSurfaceView } from "./state.js";
import { stepsFor, warmSteps, WARM_BUDGET_MS } from "./stepping.js";

function publishCpuPathBadge(ctx, dims, is3d) {
  if (!ctx.doc) return;
  const gpuCtx = ctx.getGpuCtx?.();
  const override = ctx.getSimOverride?.();
  updateFluidsPathBadge(ctx.doc, {
    backend: "cpu",
    dims,
    software: Boolean(gpuCtx?.software),
    fallbackReason: override?.mode === "cpu"
      ? "CPU fallback selected"
      : (gpuCtx?.fallbackReason || "WebGPU unavailable"),
    compare: Boolean(override?.compare),
    is3d,
  });
}

async function runWorkerWarmup(ctx, gen, warmLeft, pixels, w, h) {
  let remaining = warmLeft;
  while (remaining > 0) {
    if (gen !== ctx.buildGen) return false;
    const chunk = Math.min(remaining, pixels ? 30 : 10);
    const isLast = remaining === chunk;
    const snap = await ctx.worker.cmd("advance", { steps: chunk, width: w, height: h, encode: isLast });
    if (gen !== ctx.buildGen) return false;
    remaining -= chunk;
    if (snap.stepMs > 0) ctx.presenter.setLastStepMs(snap.stepMs);
    if (isLast) {
      ctx.presenter.presentWorkerSnapshot(snap, { sync: true });
    } else {
      ctx.presenter.updateReadoutsFrom(snap.readouts, snap.iterations, ctx.presenter.getLastStepMs());
    }
  }
  return gen === ctx.buildGen;
}

async function buildWorkerSession(ctx, gen) {
  const state = ctx.getState();
  const opts = ctx.getOpts();
  const tankOpts = ctx.getTankOpts?.() ?? { preset: "stir", re: 100 };
  const slice2d = Boolean(opts.slice2d || opts.debugBand);
  const pixels = isPixelView(state.view, slice2d);
  const surface3d = isSurfaceView(state.view, slice2d);
  const tank = state.view === "tank";
  const isCylinder = tank && tankOpts.preset === "cylinder";
  const pool = POOL_VIEWS.includes(state.view);
  const buildOpts = buildOptionsFor(state.view, opts.resolution, opts.solver, slice2d);

  ctx.viewCanvas.hidden = pixels;
  ctx.tankCanvas.hidden = !pixels;
  ctx.onReady(false);
  ctx.sceneCopy.show(state.view, { slice2d, tankPreset: tankOpts.preset });
  ctx.tabs.show(state.view);
  publishCpuPathBadge(
    ctx,
    surface3d ? [12, 10, 12] : [buildOpts.nx ?? 24, buildOpts.nx === 64 ? 64 : 40, buildOpts.nx ?? 24],
    !pixels,
  );
  ctx.worker.resetGpuAssets();
  ctx.worker.clearState();
  ctx.lastRenderedSeq = -1;
  ctx.presenter.resetMetrics();

  const [w, h] = pixels ? [600, 400] : ctx.presenter.measureViewDims();
  const initSnap = await ctx.worker.cmd("create", {
    view: state.view,
    preset: isCylinder ? "cylinder" : "stir",
    re: tankOpts.re,
    surface: surface3d,
    buildOpts,
    swirl: Boolean(state.swirl && !isCylinder),
    debugBand: Boolean(pool && opts.debugBand),
    width: w,
    height: h,
    encode: state.warm <= 0,
  });
  if (gen !== ctx.buildGen) return;

  const activeDt = initSnap.dt || (surface3d ? 1 / 120 : pixels ? (pool ? 1 / 240 : 1 / 60) : 1 / 30);
  const cpuDims = Array.isArray(initSnap.gridDims) && initSnap.gridDims.length === 3
    ? initSnap.gridDims
    : Array.isArray(initSnap.volumeDims) && initSnap.volumeDims.length === 3
      ? initSnap.volumeDims
      : (surface3d ? [12, 10, 12] : [buildOpts.nx ?? 24, buildOpts.nx === 64 ? 64 : 40, buildOpts.nx ?? 24]);
  publishCpuPathBadge(ctx, cpuDims, !pixels);
  ctx.setDye0(tank && !isCylinder ? initSnap.readouts?.smoke ?? null : null);
  const warmLeft = warmSteps(state.warm, activeDt);

  if (warmLeft === 0) {
    ctx.presenter.presentWorkerSnapshot(initSnap, { sync: true });
    if (gen !== ctx.buildGen) return;
    ctx.onReady(true);
  } else {
    const ok = await runWorkerWarmup(ctx, gen, warmLeft, pixels, w, h);
    if (!ok) return;
    ctx.onReady(true);
  }

  ctx.workerUnsub = ctx.worker.onState((entry) => {
    if (gen !== ctx.buildGen || !entry) return;
    if (entry.stepMs > 0) ctx.presenter.setLastStepMs(entry.stepMs);
  });

  const intervalMs = Math.max(1000 / 60, activeDt * 1000);
  ctx.loopHandle = startFrameLoop(
    (_dt, _scale, timing) => {
      if (gen !== ctx.buildGen) return false;
      const latest = ctx.worker.latest();
      if (!latest || latest.seq === ctx.lastRenderedSeq) return false;
      ctx.lastRenderedSeq = latest.seq;
      if (latest.stepMs > 0) timing.stepMs = latest.stepMs;
      if (latest.encodeMs > 0) timing.encodeMs = latest.encodeMs;
      return Boolean(ctx.presenter.presentWorkerSnapshot(latest));
    },
    ctx.pacer,
    ctx.loopOpts,
  );

  ctx.worker.sendInput({ paused: ctx.controls.paused, width: w, height: h }, { encode: false });
  void ctx.worker.startLoop({
    intervalMs,
    loopArgs: { steps: 1, width: w, height: h },
    immediate: !ctx.controls.paused,
    maxInFlight: 1,
  });
}

function buildMainSession(ctx, gen) {
  ctx.sim?.free();
  const state = ctx.getState();
  const opts = ctx.getOpts();
  const tankOpts = ctx.getTankOpts?.() ?? { preset: "stir", re: 100 };
  const slice2d = Boolean(opts.slice2d || opts.debugBand);
  const tank = state.view === "tank";
  const isCylinder = tank && tankOpts.preset === "cylinder";
  const pool = POOL_VIEWS.includes(state.view);
  const surface3d = isSurfaceView(state.view, slice2d);
  const pixels = isPixelView(state.view, slice2d);
  const buildOpts = buildOptionsFor(state.view, opts.resolution, opts.solver, slice2d);

  ctx.sim = isCylinder
    ? ctx.fluids.cylinderWake({ ...buildOpts, re: tankOpts.re })
    : tank
      ? ctx.fluids.tank(buildOpts)
      : surface3d
        ? ctx.fluids.surface(state.view, buildOpts)
        : pool
          ? ctx.fluids.pool(state.view, buildOpts)
          : ctx.fluids.room(state.view, buildOpts);
  if (pool && !surface3d && opts.debugBand) ctx.sim.setDebug(true);
  ctx.viewCanvas.hidden = pixels;
  ctx.tankCanvas.hidden = !pixels;
  if (!pixels) for (const m of ctx.sim.meshes()) ctx.exec.uploadMesh(m.id, m.vertices, m.indices);
  const cpuDims = !pixels && typeof ctx.sim.gridDims === "function"
    ? ctx.sim.gridDims()
    : !pixels && typeof ctx.sim.volumeDims === "function"
      ? ctx.sim.volumeDims()
      : [24, 40, 24];
  publishCpuPathBadge(ctx, cpuDims, !pixels);
  ctx.setDye0(tank && !isCylinder ? ctx.sim.readouts().smoke : null);
  if (state.swirl && !isCylinder) ctx.sim.swirl();

  let warmLeft = warmSteps(state.warm, ctx.sim.dt());
  let owed = 0;
  ctx.presenter.resetMetrics();
  ctx.onReady(false);
  ctx.sceneCopy.show(state.view, { slice2d, tankPreset: tankOpts.preset });
  ctx.tabs.show(state.view);
  if (warmLeft === 0) {
    ctx.presenter.drawMain(ctx.sim);
    if (gen === ctx.buildGen) ctx.onReady(true);
  } else {
    ctx.presenter.updateReadoutsFrom(ctx.sim.readouts(), ctx.sim.lastIterations(), null);
  }

  ctx.loopHandle = startFrameLoop(
    (dtSeconds, _scale, timing) => {
      if (gen !== ctx.buildGen || !ctx.sim) return false;
      if (warmLeft > 0) {
        const start = ctx.now();
        let ran = 0;
        while (warmLeft > 0 && ctx.now() - start < WARM_BUDGET_MS) {
          ctx.sim.advance(1);
          warmLeft -= 1;
          ran += 1;
        }
        if (ran > 0) {
          const stepMs = (ctx.now() - start) / ran;
          ctx.presenter.setLastStepMs(stepMs);
          timing.stepMs = stepMs;
        }
        if (warmLeft === 0) {
          ctx.presenter.drawMain(ctx.sim);
          if (gen === ctx.buildGen) ctx.onReady(true);
        } else {
          ctx.presenter.updateReadoutsFrom(
            ctx.sim.readouts(),
            ctx.sim.lastIterations(),
            ctx.presenter.getLastStepMs(),
          );
        }
        return true;
      }
      if (ctx.controls.paused) return false;
      const due = stepsFor(owed, dtSeconds * 1000, ctx.sim.dt());
      owed = due.owed;
      if (due.steps <= 0) return false;
      const t0 = ctx.now();
      ctx.sim.advance(due.steps);
      const stepMs = (ctx.now() - t0) / due.steps;
      ctx.presenter.setLastStepMs(stepMs);
      timing.stepMs = stepMs;
      ctx.presenter.drawMain(ctx.sim);
      return true;
    },
    ctx.pacer,
    ctx.loopOpts,
  );
}

function createRuntimeControls(ctx, gpuManager) {
  const { isWorker, worker, presenter, viewCanvas, controls, getState } = ctx;
  const noStir = { stir() {} };

  return {
    swirl: () => {
      if (isWorker) worker.sendInput({ swirl: 0.3 }, { encode: controls.paused });
      else if (ctx.sim) ctx.sim.swirl();
    },
    setReynolds: (re) => {
      if (getState().view !== "tank") return;
      if (isWorker) {
        worker.sendInput({ reynolds: re }, { encode: controls.paused });
      } else if (ctx.sim && typeof ctx.sim.setReynolds === "function") {
        ctx.sim.setReynolds(re);
        if (controls.paused) presenter.drawMain(ctx.sim);
      }
    },
    setDebugBand: (debugBand) => {
      if (!POOL_VIEWS.includes(getState().view)) return;
      if (isWorker) {
        void worker.cmd("setDebug", { enabled: debugBand }).then((snap) => {
          if (controls.paused) presenter.presentWorkerSnapshot(snap);
        });
      } else if (ctx.sim) {
        ctx.sim.setDebug(debugBand);
        presenter.drawMain(ctx.sim);
      }
    },
    setPaused: (paused) => {
      if (gpuManager?.isActive()) return;
      if (isWorker && worker) worker.sendInput({ paused }, { encode: false });
    },
    drawMainIfPaused: () => {
      if (gpuManager?.isActive()) {
        if (controls.paused) gpuManager.drawIfPaused();
        return;
      }
      if (!isWorker && controls.paused) presenter.drawMain(ctx.sim);
    },
    cameraTarget: () => ({
      orbit: (dYawDeg, dPitchDeg) => {
        if (gpuManager?.isActive()) { gpuManager.orbit(dYawDeg, dPitchDeg); return; }
        if (isWorker) {
          const [w, h] = presenter.measureViewDims();
          worker.sendInput({ dYawDeg, dPitchDeg, width: w, height: h }, { encode: controls.paused });
        } else if (ctx.sim) ctx.sim.orbit(dYawDeg, dPitchDeg);
      },
      zoom: (factor) => {
        if (gpuManager?.isActive()) { gpuManager.zoom(factor); return; }
        if (isWorker) {
          const [w, h] = presenter.measureViewDims();
          worker.sendInput({ zoomFactor: factor, width: w, height: h }, { encode: controls.paused });
        } else if (ctx.sim) ctx.sim.zoom(factor);
      },
    }),
    stirTarget: () => {
      const tankOpts = ctx.getTankOpts?.() ?? { preset: "stir" };
      if (getState().view !== "tank" || tankOpts.preset === "cylinder") return noStir;
      if (isWorker) {
        return {
          stir: (fx, fy, vx, vy, dye) => {
            worker.sendInput({ stir: { fx, fy, vx, vy, dye } }, { encode: false });
          },
        };
      }
      return ctx.sim || noStir;
    },
    dropTarget: () => (isWorker
      ? { drop: (fx) => worker.sendInput({ drop: fx }, { encode: false }) }
      : (ctx.sim || { drop() {} })),
    handleResize: () => {
      const opts = ctx.getOpts();
      if (isPixelView(getState().view, Boolean(opts.slice2d || opts.debugBand))) return;
      if (gpuManager?.isActive()) { gpuManager.handleResize(); return; }
      const [w, h] = presenter.measureViewDims();
      if (isWorker) {
        if (viewCanvas.width !== w || viewCanvas.height !== h) {
          worker.sendInput({ width: w, height: h }, { encode: true });
        }
      } else if (ctx.sim) presenter.drawMain(ctx.sim);
    },
  };
}

/** Creates the fluids runtime coordinating worker/main-thread sessions and inputs. */
export function createFluidsRuntime({
  doc = typeof document !== "undefined" ? document : null,
  fluids,
  isWorker,
  worker,
  exec,
  pacer,
  presenter,
  viewCanvas,
  compareCanvas = null,
  tankCanvas,
  tabs,
  sceneCopy,
  controls,
  readouts = null,
  getState,
  getOpts,
  getTankOpts = () => ({ preset: "stir", re: 100 }),
  getGpuCtx = () => null,
  getSimOverride = () => ({ mode: "auto", resolution: null, compare: false }),
  setDye0,
  onReady = () => {},
  now = () => performance.now(),
  loopOpts = undefined,
}) {
  const ctx = {
    doc, fluids, isWorker, worker, exec, pacer, presenter,
    viewCanvas, compareCanvas, tankCanvas, tabs, sceneCopy, controls, readouts,
    getState, getOpts, getTankOpts, getGpuCtx, getSimOverride, setDye0, onReady, now, loopOpts,
    sim: null, buildGen: 0, loopHandle: null, workerUnsub: null, lastRenderedSeq: -1,
  };

  const gpuManager = exec?.backend === "webgpu" && readouts
    ? createGpuSmokeSessionManager({
        doc, exec, viewCanvas, compareCanvas, presenter, pacer, controls,
        readouts, sceneCopy, tabs, fluids, isWorker, worker, onReady, now, loopOpts,
      })
    : null;

  function stopLoops() {
    gpuManager?.dispose({ detach: true });
    if (ctx.loopHandle) { ctx.loopHandle.stop(); ctx.loopHandle = null; }
    if (ctx.workerUnsub) { ctx.workerUnsub(); ctx.workerUnsub = null; }
    if (isWorker && worker) void worker.stopLoop();
  }

  async function build() {
    ctx.buildGen += 1;
    const gen = ctx.buildGen;
    stopLoops();

    const state = getState();
    const opts = getOpts();
    const gpuCtx = getGpuCtx();
    const override = getSimOverride();
    const gpuAvailable = Boolean(gpuManager && gpuCtx?.backend === "gpu" && gpuCtx.device && exec?.backend === "webgpu");
    const cfg = resolveGpuSmokeConfig({ override, opts, gpuAvailable });

    if (SMOKE_VIEWS.includes(state.view) && cfg.wantGpu) {
      try {
        const started = await gpuManager.start({
          state, opts, gpuCtx, override, gen, isCurrentGen: (g) => g === ctx.buildGen,
        });
        if (started || gen !== ctx.buildGen) return;
      } catch {
        gpuManager.dispose({ detach: true });
      }
    }

    if (isWorker) await buildWorkerSession(ctx, gen);
    else buildMainSession(ctx, gen);
  }

  return { build, stopLoops, ...createRuntimeControls(ctx, gpuManager) };
}
