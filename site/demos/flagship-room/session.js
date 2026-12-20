// session.js — Flagship Period Room draw queue, interaction wiring, canvas
// resizing, model installation, and scene rebuild controller extracted from
// `demo.js` so `demo.js` stays a thin entry point.

import { createFrameScheduler } from "../../js/frame-scheduler.js";
import { surfaceOptionsFromHash } from "../../js/texture-assets.js";
import { settleDemoRtGi, syncDemoRtGi } from "../../js/wgpu-gi-demo.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain, drawOrExplainPaced } from "../camera/unsupported.js";
import {
  createFlagshipHandlers,
  effectiveDpr,
  stateChangedForRebuild,
} from "./baked.js";
import {
  bindFlagshipControls,
  bindPointerLook,
  bindWalkKeys,
  syncButtons,
  writeReadouts,
} from "./controls.js";
import { uploadSceneAssets, uploadSceneMeshes } from "./scene-assets.js";
import { hashFromState, stateFromHash } from "./state.js";

/** Yields one macrotask so browser painting stays responsive between setup steps. */
export const yieldTask = () => new Promise((r) => setTimeout(r, 0));

/** Scanned CC0 prop `.sbmesh` assets installed into the flagship room. */
export const FLAGSHIP_MODEL_IDS = ["ceramic_vase", "brass_vase", "alarm_clock", "brass_lantern"];

/** Installs fetched scanned `.sbmesh` models onto `view` when in room mode. */
export function installFlagshipModels(view, state, scannedModels) {
  if (state.mode !== "room") return;
  for (const [id, bytes] of scannedModels) {
    view.loadModel(id, bytes);
  }
}

/** Creates a canvas backing-buffer resizer honoring software-rasteriser DPR caps. */
export function createCanvasResizer(
  canvas,
  exec,
  getDevicePixelRatio = () => globalThis.window?.devicePixelRatio ?? 1,
) {
  return () => {
    const [w, h] = canvasSize(
      canvas.clientWidth,
      canvas.clientHeight,
      effectiveDpr(exec, getDevicePixelRatio()),
    );
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    return [w, h];
  };
}

/** Wires controls, pointer look, walk keys, hash changes, and resize observation. */
export function wireFlagshipInteractions({
  doc,
  win,
  canvas,
  keys,
  getState,
  setState,
  getView,
  exec,
  loop,
  photo,
  rebuild,
  onSetTextures,
  onSurfaceHashChange,
  syncBaked,
  draw,
  requestRedraw,
  replaceHash,
  ResizeObserverImpl = globalThis.ResizeObserver,
}) {
  const onSceneRefit = () => syncDemoRtGi(exec, getView(), "refit");
  bindFlagshipControls(doc, {
    ...createFlagshipHandlers({
      getState,
      setState,
      getView,
      rebuild,
      syncBaked,
      uploadAssets: () => uploadSceneMeshes(exec, getView()),
      onSceneRefit,
      syncUi: () => syncButtons(doc, getState(), exec, getView().readouts?.()),
      draw,
      requestRedraw,
      loop,
      replaceHash,
    }),
    onSetTextures,
    onTogglePhoto: () => photo.toggle(),
  });
  bindPointerLook(canvas, (dyaw, dpitch) => {
    photo.stop();
    getView().look(dyaw, dpitch);
    requestRedraw();
  });
  bindWalkKeys(win, keys, () => {
    photo.stop();
    if (!loop.isBreezeActive()) loop.startLoop();
  });
  win.addEventListener("hashchange", () => {
    const loc = win.location ?? location;
    const next = stateFromHash(loc.hash, loc.search);
    const nextSurface = surfaceOptionsFromHash(loc.hash, loc.search);
    if (stateChangedForRebuild(getState(), next)) {
      onSurfaceHashChange?.(nextSurface, false);
      void rebuild(next);
    } else {
      onSurfaceHashChange?.(nextSurface, true);
    }
  });
  if (ResizeObserverImpl) {
    new ResizeObserverImpl(() => {
      const [w, h] = canvasSize(
        canvas.clientWidth,
        canvas.clientHeight,
        effectiveDpr(exec, win.devicePixelRatio),
      );
      if (canvas.width !== w || canvas.height !== h) requestRedraw();
    }).observe(canvas);
  }
}

/**
 * Wraps `createFrameScheduler` for the Flagship Room demo so interactive redraws
 * coalesce to at most one paced frame per animation frame while keeping `drawSync`
 * available for deterministic deep-link captures and stepping hooks.
 */
export function createDrawQueue(
  canvas,
  exec,
  unsupported,
  getView,
  onFrameMs,
  onBeforeDraw = null,
  {
    doc = globalThis.document,
    getDevicePixelRatio = () => globalThis.window?.devicePixelRatio ?? 1,
    now = () => performance.now(),
    raf,
    cancelRaf,
    onSyncQuality = null,
  } = {},
) {
  const resizeCanvas = createCanvasResizer(canvas, exec, getDevicePixelRatio);

  async function renderFrame() {
    const [w, h] = resizeCanvas();
    onSyncQuality?.();
    const t0 = now();
    if (onBeforeDraw) await onBeforeDraw();
    await drawOrExplainPaced(exec, getView().frame(w, h), unsupported);
    const ms = now() - t0;
    onFrameMs(ms);
    const readouts = onSyncQuality?.() ?? getView().readouts();
    writeReadouts(doc, readouts, ms);
  }

  const schedulerOpts = { draw: renderFrame };
  if (raf) schedulerOpts.raf = raf;
  if (cancelRaf) schedulerOpts.cancelRaf = cancelRaf;
  const scheduler = createFrameScheduler(schedulerOpts);

  function drawSync() {
    const [w, h] = resizeCanvas();
    onSyncQuality?.();
    const t0 = now();
    drawOrExplain(exec, getView().frame(w, h), unsupported);
    const ms = now() - t0;
    onFrameMs(ms);
    const readouts = onSyncQuality?.() ?? getView().readouts();
    writeReadouts(doc, readouts, ms);
  }

  return {
    resizeCanvas,
    draw: () => scheduler.drawNow(),
    requestRedraw: (beforeDraw) => scheduler.requestRedraw(beforeDraw),
    scheduleDraw: (beforeDraw) => scheduler.requestRedraw(beforeDraw),
    drawSync,
  };
}

/** Builds the async scene-rebuild / preset-switch handler for the flagship demo. */
export function createFlagshipRebuilder({
  doc,
  exec,
  Flagship,
  scannedModels,
  getState,
  setState,
  getView,
  setView,
  surfaces,
  photo,
  loop,
  syncBaked,
  draw,
  replaceHash,
}) {
  return async function rebuild(patch) {
    photo.stop();
    const prev = getState();
    const presetReset =
      patch.preset !== undefined && patch.preset !== prev.preset
        ? { lampOnly: false, lamp: 1 }
        : {};
    const state = { ...prev, ...presetReset, ...patch, to: null, adapt: 0 };
    setState(state);
    replaceHash(hashFromState(state));
    const presetOnly =
      prev.mode === "room" &&
      state.mode === "room" &&
      prev.seed === state.seed &&
      prev.preset !== state.preset;
    let view = getView();
    if (presetOnly) {
      view.setPreset(state.preset);
    } else {
      surfaces.cancel();
      view.free();
      view = new Flagship(state);
      installFlagshipModels(view, state, scannedModels);
      view.setSurfaceDetail(surfaces.isDetailEnabled());
      setView(view);
    }
    await syncBaked();
    if (presetOnly) uploadSceneMeshes(exec, view);
    else uploadSceneAssets(exec, view);
    await syncDemoRtGi(exec, view, presetOnly ? "refit" : "full");
    await yieldTask();
    syncButtons(doc, { ...state, textures: surfaces.getOptions().textures }, exec);
    await draw();
    await settleDemoRtGi(exec, draw, { skip: state.baked, softwareFrames: 4, hardwareFrames: 12 });
    if (!presetOnly) surfaces.start();
    loop.setAdapting(presetOnly && !state.lampOnly);
  };
}
