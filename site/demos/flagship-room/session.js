// session.js — Flagship Period Room interaction wiring and shared re-exports
// of draw-queue and lifecycle helpers so `demo.js` stays a thin entry point.

import { bindRecheckTierButton, shouldShowTouchControls } from "../../js/device-tier.js";
import { surfaceOptionsFromHash } from "../../js/texture-assets.js";
import { bindTouchWalk } from "../../js/touch-walk.js";
import { readGiOptsFromLocation, syncDemoRtGi, syncGiScaleFromLocation } from "../../js/wgpu-gi-demo.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import {
  createFlagshipHandlers,
  effectiveDpr,
  stateChangedForRebuild,
} from "./baked.js";
import {
  bindFlagshipControls,
  bindPointerLook,
  bindWalkKeys,
  LOOK_RAD_PER_PX,
  syncButtons,
} from "./controls.js";
import { uploadSceneMeshWears, uploadSceneMeshes } from "./scene-assets.js";
import { stateFromHash } from "./state.js";

export { createCanvasResizer, createDrawQueue } from "./draw-queue.js";
export {
  FLAGSHIP_MODEL_IDS,
  createFlagshipRebuilder,
  installFlagshipModels,
  yieldTask,
} from "./room-lifecycle.js";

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
  tierInfo = null,
  onTouchMove = null,
  loop,
  photo,
  rebuild,
  onSetTextures,
  onSurfaceHashChange,
  onGiModeChange = null,
  onAfterBakeToggle = null,
  onToggleSound = null,
  onUserInput = null,
  latencyTracker = null,
  syncBaked,
  draw,
  requestRedraw,
  replaceHash,
  ResizeObserverImpl = globalThis.ResizeObserver,
}) {
  const initLoc = win.location ?? globalThis.location;
  let lastForceProbes = readGiOptsFromLocation(initLoc?.search, initLoc?.hash).forceProbes;
  const onSceneRefit = () => syncDemoRtGi(exec, getView(), "refit", { enabled: !getState().baked });
  const baseHandlers = createFlagshipHandlers({
    getState,
    setState,
    getView,
    rebuild,
    syncBaked,
    uploadAssets: () => uploadSceneMeshes(exec, getView()),
    uploadWears: (wears) => uploadSceneMeshWears(exec, getView(), wears),
    onSceneRefit,
    onAfterBakeToggle,
    syncUi: () => syncButtons(doc, getState(), exec, getView().readouts?.()),
    draw,
    requestRedraw,
    loop,
    replaceHash,
  });
  const wrapInput = (fn) => (...args) => {
    onUserInput?.();
    return fn?.(...args);
  };
  bindFlagshipControls(doc, {
    onRebuild: wrapInput(baseHandlers.onRebuild),
    onSetBaked: wrapInput(baseHandlers.onSetBaked),
    onToggleLampOnly: wrapInput(baseHandlers.onToggleLampOnly),
    onLampDimmer: wrapInput(baseHandlers.onLampDimmer),
    onCarryBox: wrapInput(baseHandlers.onCarryBox),
    onLivedIn: wrapInput(baseHandlers.onLivedIn),
    onToggleBreeze: wrapInput(baseHandlers.onToggleBreeze),
    onToggleAir: wrapInput(baseHandlers.onToggleAir),
    onToggleSound: () => onToggleSound?.(),
    onReset: wrapInput(baseHandlers.onReset),
    onSetTextures: wrapInput(onSetTextures),
    onTogglePhoto: wrapInput(() => photo.toggle()),
  });
  const noteInput = (e) => latencyTracker?.noteInput(e);
  bindPointerLook(
    canvas,
    (dyaw, dpitch) => {
      onUserInput?.();
      photo.stop();
      getView().look(dyaw, dpitch);
      requestRedraw();
    },
    () => onUserInput?.(),
    noteInput,
  );
  bindWalkKeys(
    win,
    keys,
    () => {
      onUserInput?.();
      photo.stop();
      if (!loop.isBreezeActive()) loop.startLoop();
    },
    noteInput,
  );
  bindTouchWalk(canvas, {
    doc,
    lookRadPerPx: LOOK_RAD_PER_PX,
    visible: shouldShowTouchControls(tierInfo, win),
    onTouchStart: () => onUserInput?.(),
    onMove: (forward, strafe) => {
      onTouchMove?.(forward, strafe);
      if (forward !== 0 || strafe !== 0) {
        onUserInput?.();
        photo.stop();
        if (!loop.isBreezeActive()) loop.startLoop();
      }
    },
    onLook: (dyaw, dpitch) => {
      onUserInput?.();
      photo.stop();
      getView().look(dyaw, dpitch);
      requestRedraw();
    },
  });
  bindRecheckTierButton(doc, { win });
  const defaultMaxMip =
    tierInfo?.tier === "phone" ? (tierInfo.settings?.maxTextureMip ?? 512) : 2048;
  const dprCap = tierInfo?.settings?.dprCap ?? null;
  win.addEventListener("hashchange", () => {
    onUserInput?.();
    const loc = win.location ?? globalThis.location;
    const next = stateFromHash(loc.hash, loc.search);
    const nextSurface = surfaceOptionsFromHash(loc.hash, loc.search, defaultMaxMip);
    const nextForceProbes = readGiOptsFromLocation(loc.search, loc.hash).forceProbes;
    const giChanged = nextForceProbes !== lastForceProbes;
    lastForceProbes = nextForceProbes;
    const scaleChanged = syncGiScaleFromLocation(exec, loc);
    if (stateChangedForRebuild(getState(), next)) {
      onSurfaceHashChange?.(nextSurface, false);
      void rebuild(next);
    } else {
      const prev = getState();
      if (next.age !== prev.age || next.use !== prev.use) {
        void baseHandlers.onLivedIn(next.age, next.use);
      }
      onSurfaceHashChange?.(nextSurface, true);
      if (giChanged) void onGiModeChange?.();
      else if (scaleChanged) requestRedraw();
    }
  });
  if (ResizeObserverImpl) {
    new ResizeObserverImpl(() => {
      const [w, h] = canvasSize(
        canvas.clientWidth,
        canvas.clientHeight,
        effectiveDpr(exec, win.devicePixelRatio, dprCap),
      );
      if (canvas.width !== w || canvas.height !== h) requestRedraw();
    }).observe(canvas);
  }
}
