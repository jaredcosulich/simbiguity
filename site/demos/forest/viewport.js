// viewport.js — WebGL2 GPU resource sync, shader pre-warming, and playback
// controller for the photoreal 3D Forest Succession demo.

import { FramePacer, publishPacerProbe } from "../../js/frame-pacer.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { applyReadoutTexts, setElementText, syncControlsUi } from "./controls.js";
import { drawBasalAreaPlot, drawYodaPlot } from "./plots.js";
import { formatPlantInspection, formatStandReadouts } from "./readouts.js";
import { CAMERA_PRESETS, hashFromState, PRESET_DEFAULTS, stateFromHash } from "./state.js";
import { createForestWorkerPlayback, syncForestThreadMeta } from "./worker-playback.js";

const yieldMacrotask = () => new Promise((r) => setTimeout(r, 0));

/** Pre-compiles heavy instanced & shadow shader programs across macrotasks. */
export async function warmForestPrograms(exec) {
  const ids = [22, 29, 23];
  for (const id of ids) {
    await yieldMacrotask();
    exec.getProgram(id);
  }
  await yieldMacrotask();
  return ids;
}

/** Tracks mesh/texture version counters and uploads dirty 3D assets to WebGL2. */
export function createGpuSyncer(exec) {
  let uploadedMeshVer = -1;
  let uploadedTexVer = -1;
  return {
    reset() {
      uploadedMeshVer = -1;
      uploadedTexVer = -1;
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
        for (const t of stand.textures()) {
          exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
        }
        uploadedTexVer = tv;
      }
    },
  };
}

/** Measures and resizes the forest WebGL2 canvas to match DPR. */
function sizeStandCanvas(standCanvas) {
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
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

/** Creates the stateful 3D viewport, timeline playback, and chart sync controller. */
export function createForestController({ plants, exec, standCanvas, baCanvas, yodaCanvas, yodaCard }) {
  const gpuSync = createGpuSyncer(exec);
  const pacer = new FramePacer();
  publishPacerProbe(pacer);

  let playing = false;
  let rafId = 0;
  let lastFrameMs = 0;
  let lastSizeKey = "";
  let rebuilding = false;
  let lastFingerprintHex = "–";

  const sizeCanvas = () => sizeStandCanvas(standCanvas);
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

  function tickPlayMainThread(now) {
    if (!playing || !ctrl.stand) return;
    if (now - lastFrameMs >= 90) {
      lastFrameMs = now;
      if (ctrl.state.year >= PRESET_DEFAULTS[ctrl.state.preset].maxYear) { ctrl.stopPlay(); return; }
      const t0 = performance.now();
      ctrl.stand.step(2);
      const stepMs = performance.now() - t0;
      const t1 = performance.now();
      ctrl.render();
      pacer.frame(performance.now() - t0, null, null, stepMs, performance.now() - t1);
    }
    rafId = requestAnimationFrame(tickPlayMainThread);
  }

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
      if (rafId) { cancelAnimationFrame(rafId); rafId = 0; }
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
      lastFrameMs = 0;
      syncControlsUi(ctrl.state, playing, yodaCard);
      rafId = requestAnimationFrame(tickPlayMainThread);
    },
    renderFrameOnly() {
      if (!ctrl.stand) return;
      if (ctrl.stand.isWorker) {
        const sample = ctrl.stand.sample(performance.now(), { interpolate: playing });
        if (sample?.commands?.length) workerPlayback.submitFrame(sample.commands, { paced: true });
        return;
      }
      const [w, h] = sizeCanvas();
      const cmds = ctrl.stand.frame(w, h);
      gpuSync.sync(ctrl.stand);
      exec.execute(cmds);
    },
    render() {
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
      syncControlsUi(ctrl.state, playing, yodaCard);
      ctrl.renderFrameOnly();
      drawChartsAndReadouts();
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
      rebuilding = true;
      ctrl.stopPlay();
      workerPlayback.detachListeners();
      if (ctrl.stand) ctrl.stand.free();
      gpuSync.reset();
      lastSizeKey = `${standCanvas.clientWidth}x${standCanvas.clientHeight}`;
      await yieldMacrotask();
      ctrl.stand = plants.forest(ctrl.state.preset, { seed: ctrl.state.seed });
      const cam = CAMERA_PRESETS[ctrl.state.cam];
      const camera = cam && ctrl.state.cam !== "canopy" ? cam : null;
      setElementText("r-plant-inspect", formatPlantInspection(null));
      if (ctrl.stand.isWorker) await workerPlayback.initWorkerStand(camera);
      else await initMainThreadStand(ctrl, { exec, gpuSync, sizeCanvas, drawChartsAndReadouts, yodaCard, camera });
      lastSizeKey = `${standCanvas.clientWidth}x${standCanvas.clientHeight}`;
      rebuilding = false;
    },
  };

  return ctrl;
}
