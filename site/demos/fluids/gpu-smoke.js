// gpu-smoke.js — GPU 3D smoke compute session lifecycle orchestration for the
// fluids demo, delegating pure config/budget logic, badge DOM updates, and
// `#compare=1` CPU pane rendering to sibling modules.

import { startFrameLoop } from "../../js/frame-pacer.js";
import { GpuSimHost, GpuSmoke3dSim } from "../../js/gpu-sim.js";
import { formatSmokeBadge, updateFluidsPathBadge } from "./components/path-badge.js";
import { createComparePaneController } from "./gpu-smoke-compare.js";
import {
  AUTO_FALLBACK_FRAMES,
  DEFAULT_GPU_NX,
  FALLBACK_GPU_NX,
  GPU_STEP_BUDGET_MS,
  STATS_READOUT_INTERVAL,
  copySnapshotCommands,
  createGpuBudgetTracker,
  resolveGpuSmokeConfig,
} from "./gpu-smoke-config.js";
import { readoutTextFor } from "./format.js";
import { stepsFor, warmSteps } from "./stepping.js";

export {
  AUTO_FALLBACK_FRAMES,
  DEFAULT_GPU_NX,
  FALLBACK_GPU_NX,
  GPU_STEP_BUDGET_MS,
  STATS_READOUT_INTERVAL,
  copySnapshotCommands,
  createGpuBudgetTracker,
  formatSmokeBadge,
  resolveGpuSmokeConfig,
  updateFluidsPathBadge,
};

async function acquireSceneParamsAndCmds({ isWorker, worker, fluids, exec, view, targetNx, w, h, gen, isCurrentGen }) {
  if (isWorker && worker) {
    worker.resetGpuAssets();
    worker.clearState();
    await worker.cmd("create", {
      view,
      buildOpts: { nx: 24, preconditioner: "multigrid" },
      width: w,
      height: h,
      encode: false,
    });
    if (!isCurrentGen(gen)) return null;
    const gp = await worker.cmd("gpuParams", { nx: targetNx });
    if (!isCurrentGen(gen)) return null;
    const encSnap = await worker.cmd("encode", { width: w, height: h, includeVolume: false });
    if (!isCurrentGen(gen)) return null;
    worker.flushGpuAssets(exec);
    return { params: gp.params, cmds: copySnapshotCommands(encSnap), roomSim: null };
  }
  if (fluids) {
    const roomSim = fluids.room(view, { nx: 24, preconditioner: "multigrid" });
    for (const m of roomSim.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
    return { params: roomSim.gpuParams(targetNx), cmds: roomSim.frame(w, h), roomSim };
  }
  return null;
}

async function runGpuSmokeWarmup({ gpuSim, comparePane, gpuCtx, warmSeconds, gen, isCurrentGen, now }) {
  const warmTotal = warmSteps(warmSeconds, gpuSim.dt);
  let lastWallMs = null;
  if (warmTotal > 0) {
    let left = warmTotal;
    while (left > 0) {
      if (!isCurrentGen(gen)) return { ok: false, lastWallMs };
      const chunk = Math.min(left, gpuCtx.software ? 5 : 15);
      const isLast = left === chunk;
      const t0 = now();
      gpuSim.step(chunk, { packVolume: isLast, timed: isLast });
      comparePane.advance(chunk);
      await gpuCtx.device.queue.onSubmittedWorkDone();
      lastWallMs = (now() - t0) / chunk;
      left -= chunk;
    }
  } else {
    gpuSim.packVolume();
  }
  return { ok: true, lastWallMs };
}

function publishGpuSmokeStats({ doc, readouts, view, dims, autoScaled, gpuCtx, compare, stats, fallbackMs }) {
  if (!stats) return;
  const stepMs = stats.gpuStepMs ?? fallbackMs;
  const text = readoutTextFor(
    view,
    {
      time: stats.time,
      iterations: stats.vCycles,
      divergence: stats.divergence,
      smoke: stats.smoke,
      fastest: stats.fastest,
    },
    false,
    null,
    { iterations: stats.vCycles, stepMs },
  );
  text.iterations = `${stats.vCycles} V-cycles`;
  readouts.show(text);
  updateFluidsPathBadge(doc, {
    backend: "gpu",
    dims,
    autoScaled,
    software: Boolean(gpuCtx?.software),
    sharedDevice: Boolean(gpuCtx?.sharedDevice),
    stepMs,
    compare,
    is3d: true,
  });
}

function buildGpuSessionControls(s, { isWorker, worker, presenter, comparePane, drawFrames, refreshCamera }) {
  return {
    orbit: (dYawDeg, dPitchDeg) => {
      if (!s.active) return;
      comparePane.orbit(dYawDeg, dPitchDeg);
      if (isWorker && worker) {
        const [w, h] = presenter.applyViewSize();
        void worker.cmd("orbit", { dYawDeg, dPitchDeg, width: w, height: h, includeVolume: false }).then((snap) => {
          if (!s.active) return;
          s.cachedCmds = copySnapshotCommands(snap) ?? s.cachedCmds;
          drawFrames();
        });
      } else if (s.roomSim) {
        s.roomSim.orbit(dYawDeg, dPitchDeg);
        void refreshCamera();
      }
    },
    zoom: (factor) => {
      if (!s.active) return;
      comparePane.zoom(factor);
      if (isWorker && worker) {
        const [w, h] = presenter.applyViewSize();
        void worker.cmd("zoom", { factor, width: w, height: h, includeVolume: false }).then((snap) => {
          if (!s.active) return;
          s.cachedCmds = copySnapshotCommands(snap) ?? s.cachedCmds;
          drawFrames();
        });
      } else if (s.roomSim) {
        s.roomSim.zoom(factor);
        void refreshCamera();
      }
    },
    handleResize: () => {
      if (!s.active) return;
      const [w, h] = presenter.measureViewDims();
      if (w !== s.cachedW || h !== s.cachedH) void refreshCamera();
    },
    drawIfPaused: () => {
      if (s.active) drawFrames();
    },
  };
}

function startGpuSmokeLoop({
  s, pacer, loopOpts, controls, comparePane, drawFrames,
  gen, isCurrentGen, gpuCtx, explicitRes, budgetTracker,
  pub, now, onAutoFallback,
}) {
  let frameCounter = 0;
  let owed = 0;
  return startFrameLoop(
    (dtSeconds, _scale, timing) => {
      if (!isCurrentGen(gen) || !s.active || !s.gpuSim || controls.paused) return false;
      const due = stepsFor(owed, dtSeconds * 1000, s.gpuSim.dt);
      owed = due.owed;
      if (due.steps <= 0) return false;
      const t0 = now();
      s.gpuSim.step(due.steps, { packVolume: true, timed: true });
      comparePane.advance(due.steps);
      const wallStepMs = (now() - t0) / due.steps;
      timing.stepMs = s.gpuSim.lastGpuStepMs() ?? wallStepMs;
      drawFrames();
      frameCounter += 1;
      if (frameCounter % STATS_READOUT_INTERVAL === 0) {
        void s.gpuSim.readStats().then((st) => {
          if (isCurrentGen(gen) && s.active) pub(st, wallStepMs);
        });
      }
      const gpuTs = s.gpuSim.lastGpuStepMs();
      if (
        !explicitRes &&
        !gpuCtx.software &&
        s.gpuSim.nx > FALLBACK_GPU_NX &&
        gpuTs !== null &&
        budgetTracker.record(gpuTs)
      ) {
        onAutoFallback();
        return false;
      }
      return true;
    },
    pacer,
    loopOpts,
  );
}

function prepareGpuSmokeUi({ doc, viewCanvas, onReady, sceneCopy, tabs, view, targetNx, isAutoScaled, gpuCtx, compare }) {
  viewCanvas.hidden = false;
  const tankCanvas = doc?.getElementById?.("tank");
  if (tankCanvas) tankCanvas.hidden = true;
  onReady(false);
  sceneCopy.show(view);
  tabs.show(view);
  updateFluidsPathBadge(doc, {
    backend: "gpu",
    dims: [targetNx, Math.round(0.8 / (0.48 / targetNx)), targetNx],
    autoScaled: isAutoScaled,
    software: Boolean(gpuCtx?.software),
    sharedDevice: Boolean(gpuCtx?.sharedDevice),
    compare,
    is3d: true,
  });
}

/** Manages the GPU 3D smoke compute session and optional `#compare=1` side-by-side CPU pane. */
export function createGpuSmokeSessionManager({
  doc, exec, viewCanvas, compareCanvas, presenter, pacer, controls,
  readouts, sceneCopy, tabs, fluids, isWorker, worker, onReady,
  now = () => performance.now(),
  loopOpts = undefined,
}) {
  const s = {
    gpuHost: null, gpuSim: null, roomSim: null, active: false,
    activeDims: [DEFAULT_GPU_NX, 213, DEFAULT_GPU_NX],
    cachedCmds: null, cachedW: 0, cachedH: 0, loopHandle: null,
  };
  const comparePane = createComparePaneController({ compareCanvas, fluids });

  function drawFrames() {
    if (!s.active || !s.gpuSim || !s.cachedCmds) return;
    s.gpuSim.bindToRenderer(exec, 0);
    exec.execute(s.cachedCmds);
    comparePane.draw();
  }

  function dispose({ detach = true } = {}) {
    if (s.loopHandle) { s.loopHandle.stop(); s.loopHandle = null; }
    s.active = false;
    s.cachedCmds = null;
    s.gpuSim?.destroy?.();
    s.gpuSim = null;
    if (detach && s.gpuHost && exec) s.gpuHost.detachAllFrom(exec);
    if (s.roomSim) {
      try { s.roomSim.free(); } catch { /* ignore */ }
      s.roomSim = null;
    }
    comparePane.disposeRoom();
  }

  async function refreshCamera() {
    if (!s.active) return;
    const [w, h] = presenter.applyViewSize();
    s.cachedW = w;
    s.cachedH = h;
    if (isWorker && worker) {
      const snap = await worker.cmd("encode", { width: w, height: h, includeVolume: false });
      worker.flushGpuAssets(exec);
      s.cachedCmds = copySnapshotCommands(snap);
    } else if (s.roomSim) {
      s.cachedCmds = s.roomSim.frame(w, h);
    }
    drawFrames();
  }

  async function start({ state, opts, gpuCtx, override, gen, isCurrentGen, nxOverride = null, isAutoScaled = false }) {
    dispose({ detach: true });
    const cfg = resolveGpuSmokeConfig({ override, opts, gpuAvailable: true });
    const targetNx = nxOverride ?? cfg.nx;
    const explicitRes = cfg.explicitRes || nxOverride !== null;
    const budgetTracker = createGpuBudgetTracker();
    prepareGpuSmokeUi({
      doc, viewCanvas, onReady, sceneCopy, tabs, view: state.view,
      targetNx, isAutoScaled, gpuCtx, compare: cfg.compare,
    });

    const [w, h] = presenter.applyViewSize();
    const scene = await acquireSceneParamsAndCmds({
      isWorker, worker, fluids, exec, view: state.view, targetNx, w, h, gen, isCurrentGen,
    });
    if (!scene?.params) return false;
    s.roomSim = scene.roomSim;
    s.cachedCmds = scene.cmds;
    if (!s.gpuHost) {
      s.gpuHost = new GpuSimHost(gpuCtx.device, { adapter: gpuCtx.adapter, adapterInfo: gpuCtx.adapterInfo });
    }
    s.gpuSim = await GpuSmoke3dSim.create(s.gpuHost, { params: scene.params });
    if (!isCurrentGen(gen)) { s.gpuSim.destroy(); s.gpuSim = null; return false; }
    s.activeDims = [s.gpuSim.nx, s.gpuSim.ny, s.gpuSim.nz];
    s.cachedW = w;
    s.cachedH = h;
    s.active = true;

    if (cfg.compare) {
      await comparePane.start(state.view, () => isCurrentGen(gen));
      if (!isCurrentGen(gen)) return false;
    }
    const warm = await runGpuSmokeWarmup({
      gpuSim: s.gpuSim, comparePane, gpuCtx, warmSeconds: state.warm, gen, isCurrentGen, now,
    });
    if (!warm.ok) return false;

    drawFrames();
    const initStats = await s.gpuSim.readStats();
    if (!isCurrentGen(gen)) return false;
    const pub = (stats, ms) => publishGpuSmokeStats({
      doc, readouts, view: state.view, dims: s.activeDims,
      autoScaled: isAutoScaled, gpuCtx, compare: cfg.compare, stats, fallbackMs: ms,
    });
    pub(initStats, warm.lastWallMs);
    onReady(true);

    s.loopHandle = startGpuSmokeLoop({
      s, pacer, loopOpts, controls, comparePane, drawFrames,
      gen, isCurrentGen, gpuCtx, explicitRes, budgetTracker, pub, now,
      onAutoFallback: () => {
        void start({ state, opts, gpuCtx, override, gen, isCurrentGen, nxOverride: FALLBACK_GPU_NX, isAutoScaled: true });
      },
    });
    return true;
  }

  const ctrl = buildGpuSessionControls(s, {
    isWorker, worker, presenter, comparePane, drawFrames, refreshCamera,
  });
  return {
    isActive: () => s.active,
    activeDims: () => s.activeDims,
    start,
    dispose,
    ...ctrl,
    destroyAll: () => {
      dispose({ detach: true });
      s.gpuHost?.destroy?.();
      s.gpuHost = null;
      comparePane.destroyAll();
    },
  };
}
