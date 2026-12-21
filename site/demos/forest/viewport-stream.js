// viewport-stream.js — progressive CC0 `.sbtex` texture streaming, main-thread
// playback ticker, and stand-rebuild orchestration extracted from viewport.js.

import { streamSceneMaterials } from "../../js/texture-assets.js";
import { formatPlantInspection } from "./readouts.js";
import { CAMERA_PRESETS, PRESET_DEFAULTS } from "./state.js";
import { setElementText } from "./controls.js";

const DEFAULT_ASSETS_URL = new URL("../../assets/materials/", import.meta.url);

/** Attaches progressive CC0 `.sbtex` texture upgrades for a forest stand, returning the streamer or `null`. */
export function attachForestTextureStream(exec, stand, gpuSync, opts = {}) {
  const bindings = typeof stand?.textureBindings === "function" ? stand.textureBindings() : [];
  if (!Array.isArray(bindings) || bindings.length === 0) return null;
  gpuSync?.markStreamedBindings?.(bindings);
  stand?.markStreamedBindings?.(bindings);
  const streamFn = opts.streamFn ?? streamSceneMaterials;
  return streamFn(exec, bindings, {
    assetsBaseUrl: opts.assetsBaseUrl ?? DEFAULT_ASSETS_URL,
    enableProceduralWorker: false,
    onUpgrade: () => {
      if (!opts.canUpgrade || opts.canUpgrade()) opts.onUpgrade?.();
    },
  });
}

/** Creates a paced `requestAnimationFrame` playback loop for main-thread forest stands. */
export function createMainThreadTicker({
  getCtrl,
  isPlaying,
  pacer,
  stepIntervalMs = 90,
  stepYears = 2,
  requestFrame = (fn) => requestAnimationFrame(fn),
  cancelFrame = (id) => cancelAnimationFrame(id),
  nowMs = () => performance.now(),
}) {
  let rafId = 0;
  let lastFrameMs = 0;

  function tick(now) {
    const ctrl = getCtrl();
    if (!isPlaying() || !ctrl?.stand) return;
    if (now - lastFrameMs >= stepIntervalMs) {
      lastFrameMs = now;
      const maxYear = PRESET_DEFAULTS[ctrl.state.preset]?.maxYear ?? 500;
      if (ctrl.state.year >= maxYear) {
        ctrl.stopPlay();
        return;
      }
      const t0 = nowMs();
      ctrl.stand.step(stepYears);
      const stepMs = nowMs() - t0;
      const t1 = nowMs();
      ctrl.render();
      pacer?.frame?.(nowMs() - t0, null, null, stepMs, nowMs() - t1);
    }
    rafId = requestFrame(tick);
  }

  return {
    start() {
      lastFrameMs = 0;
      rafId = requestFrame(tick);
    },
    stop() {
      if (rafId) {
        cancelFrame(rafId);
        rafId = 0;
      }
    },
    tick,
  };
}

/** Rebuilds the active forest stand (worker or main thread) and re-attaches CC0 material streaming. */
export async function rebuildForestStand(ctrl, {
  plants,
  exec,
  gpuSync,
  standCanvas,
  workerPlayback,
  initMainThread,
  yieldTask,
  setRebuilding,
  isRebuilding,
  setLastSizeKey,
  getTexStreamer,
  setTexStreamer,
  streamFn,
}) {
  setRebuilding(true);
  ctrl.stopPlay();
  getTexStreamer()?.cancel?.();
  setTexStreamer(null);
  workerPlayback.detachListeners();
  if (ctrl.stand) ctrl.stand.free();
  gpuSync.reset();
  setLastSizeKey(`${standCanvas.clientWidth}x${standCanvas.clientHeight}`);
  await yieldTask();
  ctrl.stand = plants.forest(ctrl.state.preset, { seed: ctrl.state.seed });
  const cam = CAMERA_PRESETS[ctrl.state.cam];
  const camera = cam && ctrl.state.cam !== "canopy" ? cam : null;
  setElementText("r-plant-inspect", formatPlantInspection(null));
  if (ctrl.stand.isWorker) await workerPlayback.initWorkerStand(camera);
  else await initMainThread(camera);
  const nextStreamer = attachForestTextureStream(exec, ctrl.stand, gpuSync, {
    streamFn,
    canUpgrade: () => !isRebuilding() && Boolean(ctrl.stand),
    onUpgrade: () => (typeof ctrl.renderUpgrade === "function" ? ctrl.renderUpgrade() : ctrl.renderFrameOnly()),
  });
  setTexStreamer(nextStreamer);
  setLastSizeKey(`${standCanvas.clientWidth}x${standCanvas.clientHeight}`);
  setRebuilding(false);
}
