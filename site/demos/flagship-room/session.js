// session.js — Flagship Period Room interaction wiring and shared re-exports
// of draw-queue and lifecycle helpers so `demo.js` stays a thin entry point.

import { surfaceOptionsFromHash } from "../../js/texture-assets.js";
import { readGiOptsFromLocation, syncDemoRtGi } from "../../js/wgpu-gi-demo.js";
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
  syncButtons,
} from "./controls.js";
import { uploadSceneMeshes } from "./scene-assets.js";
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
  loop,
  photo,
  rebuild,
  onSetTextures,
  onSurfaceHashChange,
  onGiModeChange = null,
  onAfterBakeToggle = null,
  syncBaked,
  draw,
  requestRedraw,
  replaceHash,
  ResizeObserverImpl = globalThis.ResizeObserver,
}) {
  const initLoc = win.location ?? globalThis.location;
  let lastForceProbes = readGiOptsFromLocation(initLoc?.search, initLoc?.hash).forceProbes;
  const onSceneRefit = () => syncDemoRtGi(exec, getView(), "refit", { enabled: !getState().baked });
  bindFlagshipControls(doc, {
    ...createFlagshipHandlers({
      getState,
      setState,
      getView,
      rebuild,
      syncBaked,
      uploadAssets: () => uploadSceneMeshes(exec, getView()),
      onSceneRefit,
      onAfterBakeToggle,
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
    const loc = win.location ?? globalThis.location;
    const next = stateFromHash(loc.hash, loc.search);
    const nextSurface = surfaceOptionsFromHash(loc.hash, loc.search);
    const nextForceProbes = readGiOptsFromLocation(loc.search, loc.hash).forceProbes;
    const giChanged = nextForceProbes !== lastForceProbes;
    lastForceProbes = nextForceProbes;
    if (stateChangedForRebuild(getState(), next)) {
      onSurfaceHashChange?.(nextSurface, false);
      void rebuild(next);
    } else {
      onSurfaceHashChange?.(nextSurface, true);
      if (giChanged) void onGiModeChange?.();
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
