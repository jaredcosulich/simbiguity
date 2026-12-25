// viewport.js — WebGL2 GPU resource sync, shader pre-warming, and playback
// controller for the photoreal 3D Forest Succession demo.

import { FramePacer, publishPacerProbe } from "../../js/frame-pacer.js";
import { isSoftwareExecutor, prewarmProgram } from "../../js/renderer-select.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { applyReadoutTexts, syncControlsUi } from "./controls.js";
import { drawBasalAreaPlot, drawYodaPlot } from "./plots.js";
import { formatStandReadouts } from "./readouts.js";
import { hashFromState, PRESET_DEFAULTS, stateFromHash } from "./state.js";
import { createMainThreadTicker, rebuildForestStand } from "./viewport-stream.js";
import { createForestWorkerPlayback, syncForestThreadMeta } from "./worker-playback.js";

const yieldMacrotask = () => new Promise((r) => setTimeout(r, 0));

/** Pre-compiles heavy instanced, grass, impostor & shadow shader programs across macrotasks. */
export async function warmForestPrograms(exec) {
  const ids = [22, 29, 23, 24];
  for (const id of ids) {
    await yieldMacrotask();
    prewarmProgram(exec, id);
  }
  await yieldMacrotask();
  return ids;
}

/** Tracks mesh/texture version counters and uploads dirty 3D assets to WebGL2. */
export function createGpuSyncer(exec) {
  let uploadedMeshVer = -1;
  let uploadedTexVer = -1;
  let streamedIds = new Set();
  return {
    reset() {
      uploadedMeshVer = -1;
      uploadedTexVer = -1;
      streamedIds = new Set();
    },
    markStreamedBindings(bindings) {
      for (const b of bindings || []) {
        streamedIds.add(b.albedo);
        streamedIds.add(b.surface);
        streamedIds.add(b.detail);
      }
    },
    sync(stand) {
      const mv = stand.meshVersion();
      if (mv !== uploadedMeshVer) {
        for (const m of stand.meshes()) {
          exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
        }
        uploadedMeshVer = mv;
      }
      const tv = stand.textureVersion();
      if (tv !== uploadedTexVer) {
        const firstUpload = uploadedTexVer === -1;
        for (const t of stand.textures()) {
          if (!firstUpload && streamedIds.has(t.id)) continue;
          exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
        }
        uploadedTexVer = tv;
      }
    },
  };
}

/** Measures and resizes the forest WebGL2 canvas to match DPR (capped at 1 on software rasterisers). */
function sizeStandCanvas(standCanvas, exec) {
  const rawDpr = Math.min(window.devicePixelRatio || 1, 2);
  const dpr = rawDpr > 1 && isSoftwareExecutor(exec) ? 1 : rawDpr;
  const [w, h] = canvasSize(standCanvas.clientWidth || 720, standCanvas.clientHeight || 450, dpr);
  if (standCanvas.width !== w || standCanvas.height !== h) {
    standCanvas.width = w;
    standCanvas.height = h;
  }
  return [w, h];
}

/** Initializes a synchronous main-thread `ForestStand` after rebuild. */
async function initMainThreadStand(ctrl, { exec, gpuSync, sizeCanvas, drawChartsAndReadouts, yodaCard, camera }) {
  if (ctrl.state.year > 0) ctrl.stand.setYear(ctrl.state.year);
  if (typeof ctrl.stand.setHillside === "function") ctrl.stand.setHillside(Boolean(ctrl.state.hillside));
  ctrl.stand.setSunHour(ctrl.state.sunHour);
  ctrl.stand.setSeason(ctrl.state.doy, ctrl.state.tempC);
  if (camera) ctrl.stand.setCamera(camera.yaw, camera.pitch, camera.distance, camera.targetY);
  await yieldMacrotask();
  ctrl.lastReadouts = ctrl.stand.readouts();
  ctrl.lastInstances = ctrl.stand.instances();
  ctrl.state.year = ctrl.lastReadouts.year;
  syncControlsUi(ctrl.state, ctrl.isPlaying(), yodaCard);
  const [w, h] = sizeCanvas();
  const cmds = ctrl.stand.frame(w, h);
  gpuSync.sync(ctrl.stand);
  await exec.executePaced(cmds);
  drawChartsAndReadouts();
}

/** Starts autonomous worker playback from the current stand year. */
async function startWorkerForestPlay(ctrl, { maxYear, sizeCanvas, workerPlayback }) {
  if (typeof workerPlayback.waitForGpuIdle === "function") {
    await workerPlayback.waitForGpuIdle();
  }
  if (!ctrl.isPlaying() || !ctrl.stand?.isWorker) return;
  const [width, height] = sizeCanvas();
  if (ctrl.state.year >= maxYear) {
    ctrl.state.year = 0;
    await ctrl.stand.setYear(0, { width, height });
  }
  if (!ctrl.isPlaying() || !ctrl.stand?.isWorker) return;
  workerPlayback.startDisplayLoop();
  await ctrl.stand.startLoop({
    intervalMs: 110,
    loopArgs: { stepYears: 1, maxYear, width, height },
    immediate: true,
  });
}

/** Redraws basal-area / Yoda plots, readout text, and thread/fingerprint DOM. */
function renderForestChartsAndReadouts(ctrl, { baCanvas, yodaCanvas, pacer, lastFingerprintHex }) {
  if (!ctrl.stand || !ctrl.lastReadouts) return lastFingerprintHex;
  const def = PRESET_DEFAULTS[ctrl.state.preset];
  const history = ctrl.stand.history();
  drawBasalAreaPlot(baCanvas, history, ctrl.lastReadouts.year, def.maxYear);
  if (ctrl.state.preset === "plantation") drawYodaPlot(yodaCanvas, history, ctrl.lastReadouts.yodaSlope);
  applyReadoutTexts(formatStandReadouts(ctrl.lastReadouts), null, ctrl.state.tool);
  const fpHex = syncForestThreadMeta(ctrl, pacer, lastFingerprintHex);
  window.__forestReady = true;
  if (document.body?.dataset) document.body.dataset.ready = "true";
  return fpHex;
}

/** Builds the main-thread and worker frame-rendering methods for the forest controller. */
function createForestRenderActions(ctrl, { exec, gpuSync, sizeCanvas, workerPlayback, isPlaying, isRebuilding, drawChartsAndReadouts, yodaCard }) {
  let mainDrawInFlight = false;
  let mainDrawQueued = false;

  const renderFrameOnly = () => {
    if (!ctrl.stand) return;
    if (ctrl.stand.isWorker) {
      const sample = ctrl.stand.sample(performance.now(), { interpolate: isPlaying() });
      if (sample?.commands?.length) workerPlayback.submitFrame(sample.commands, { paced: true });
      return;
    }
    const [w, h] = sizeCanvas();
    const cmds = ctrl.stand.frame(w, h);
    gpuSync.sync(ctrl.stand);
    exec.execute(cmds);
  };

  const renderUpgrade = () => {
    if (!ctrl.stand) return;
    if (ctrl.stand.isWorker || typeof exec.executePaced !== "function") {
      renderFrameOnly();
      return;
    }
    if (mainDrawInFlight) {
      mainDrawQueued = true;
      return;
    }
    mainDrawInFlight = true;
    const [w, h] = sizeCanvas();
    const cmds = ctrl.stand.frame(w, h);
    gpuSync.sync(ctrl.stand);
    void exec.executePaced(cmds).finally(() => {
      mainDrawInFlight = false;
      if (mainDrawQueued && !isRebuilding() && ctrl.stand && !ctrl.stand.isWorker) {
        mainDrawQueued = false;
        renderUpgrade();
      }
    });
  };

  const render = () => {
    if (!ctrl.stand) return;
    if (ctrl.stand.isWorker) {
      const latest = ctrl.stand.sample(performance.now(), { interpolate: false });
      if (latest?.curr) workerPlayback.syncReadouts(latest.curr);
      if (latest?.commands?.length) workerPlayback.submitFrame(latest.commands, { paced: true });
      return;
    }
    ctrl.lastReadouts = ctrl.stand.readouts();
    ctrl.lastInstances = ctrl.stand.instances();
    ctrl.state.year = ctrl.lastReadouts.year;
    syncControlsUi(ctrl.state, isPlaying(), yodaCard);
    renderFrameOnly();
    drawChartsAndReadouts();
  };

  return { renderFrameOnly, renderUpgrade, render };
}

/** Creates the stateful 3D viewport, timeline playback, and chart sync controller. */
export function createForestController({ plants, exec, standCanvas, baCanvas, yodaCanvas, yodaCard }) {
  const gpuSync = createGpuSyncer(exec);
  const pacer = new FramePacer();
  publishPacerProbe(pacer);

  let playing = false;
  let lastSizeKey = "";
  let rebuilding = false;
  let lastFingerprintHex = "–";
  let texStreamer = null;

  const sizeCanvas = () => sizeStandCanvas(standCanvas, exec);
  const drawChartsAndReadouts = () => {
    lastFingerprintHex = renderForestChartsAndReadouts(ctrl, { baCanvas, yodaCanvas, pacer, lastFingerprintHex });
  };

  const workerPlayback = createForestWorkerPlayback({
    exec,
    pacer,
    yodaCard,
    getCtrl: () => ctrl,
    isPlaying: () => playing,
    sizeCanvas,
    drawChartsAndReadouts,
    setFingerprintHex: (hex) => { lastFingerprintHex = hex; },
  });

  const mainTicker = createMainThreadTicker({
    getCtrl: () => ctrl,
    isPlaying: () => playing,
    pacer,
  });

  const ctrl = {
    state: stateFromHash(location.hash),
    stand: null,
    pacer,
    yodaCard,
    lastReadouts: null,
    lastInstances: new Float32Array(0),
    isPlaying: () => playing,
    viewportSize: sizeCanvas,
    setState(next) { ctrl.state = next; },
    updateHash() { history.replaceState(null, "", hashFromState(ctrl.state)); },
    orbitCamera(dYaw, dPitch) {
      if (!ctrl.stand) return;
      if (ctrl.stand.isWorker) {
        const [width, height] = sizeCanvas();
        ctrl.stand.sendInput({ dYaw, dPitch, width, height }, { encode: true });
      } else ctrl.stand.orbit(dYaw, dPitch);
    },
    zoomCamera(factor) {
      if (!ctrl.stand) return;
      if (ctrl.stand.isWorker) {
        const [width, height] = sizeCanvas();
        ctrl.stand.sendInput({ zoomFactor: factor, width, height }, { encode: true });
      } else ctrl.stand.zoom(factor);
    },
    stopPlay() {
      playing = false;
      mainTicker.stop();
      workerPlayback.stopDisplayLoop();
      if (ctrl.stand?.isWorker) void ctrl.stand.stopLoop().catch(() => {});
      syncControlsUi(ctrl.state, playing, yodaCard);
    },
    togglePlay() {
      if (playing) { ctrl.stopPlay(); return; }
      const maxYear = PRESET_DEFAULTS[ctrl.state.preset].maxYear;
      if (ctrl.stand?.isWorker) {
        playing = true;
        syncControlsUi(ctrl.state, playing, yodaCard);
        void startWorkerForestPlay(ctrl, { maxYear, sizeCanvas, workerPlayback });
        return;
      }
      if (ctrl.state.year >= maxYear) { ctrl.state.year = 0; ctrl.stand.setYear(0); }
      playing = true;
      syncControlsUi(ctrl.state, playing, yodaCard);
      mainTicker.start();
    },
    async onResize() {
      if (rebuilding || !ctrl.stand) return;
      const key = `${standCanvas.clientWidth}x${standCanvas.clientHeight}`;
      if (key === lastSizeKey) return;
      lastSizeKey = key;
      if (ctrl.stand.isWorker) {
        const [w, h] = sizeCanvas();
        await ctrl.stand.encode(w, h);
      }
      ctrl.render();
    },
    async rebuild() {
      await rebuildForestStand(ctrl, {
        plants,
        exec,
        gpuSync,
        standCanvas,
        workerPlayback,
        initMainThread: (camera) =>
          initMainThreadStand(ctrl, { exec, gpuSync, sizeCanvas, drawChartsAndReadouts, yodaCard, camera }),
        yieldTask: yieldMacrotask,
        setRebuilding: (v) => { rebuilding = v; },
        isRebuilding: () => rebuilding,
        setLastSizeKey: (k) => { lastSizeKey = k; },
        getTexStreamer: () => texStreamer,
        setTexStreamer: (s) => { texStreamer = s; },
      });
    },
  };

  Object.assign(
    ctrl,
    createForestRenderActions(ctrl, {
      exec,
      gpuSync,
      sizeCanvas,
      workerPlayback,
      isPlaying: () => playing,
      isRebuilding: () => rebuilding,
      drawChartsAndReadouts,
      yodaCard,
    }),
  );

  return ctrl;
}
