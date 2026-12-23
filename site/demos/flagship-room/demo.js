import { boot } from "../../js/boot.js";
import { createInputLatencyTracker, publishLatencyProbe } from "../../js/input-latency.js";
import { readPhotoUrlFlags } from "../../js/photo-mode.js";
import { createSurfaceController, surfaceOptionsChanged } from "../../js/surface-controller.js";
import { surfaceOptionsFromHash } from "../../js/texture-assets.js";
import { createDemoTourController } from "../../js/tour-player.js";
import { readGiOptsFromLocation, syncDemoRtGi } from "../../js/wgpu-gi-demo.js";
import { initComparePanel, setLoadStage, syncButtons, syncGpuErrorsReadout } from "./controls.js";
import { createDrawQueue } from "./draw-queue.js";
import { createFlagshipLoop } from "./loop.js";
import { createFlagshipPhotoController } from "./photo.js";
import {
  createGiSettleController,
  finishInitialFlagshipBoot,
  syncQualityToExecutor,
} from "./quality.js";
import {
  createFlagshipRebuilder,
  initializeFlagshipSession,
  syncFlagshipBakedState,
  yieldTask,
} from "./room-lifecycle.js";
import { wireFlagshipInteractions } from "./session.js";
import { createFlagshipSoundController } from "./sound.js";
import { governorReplayFromHash, motionReplayFromHash } from "./state.js";

/** Builds the GI-mode and baked-lightmap toggle callbacks for flagship interactions. */
function createFlagshipGiCallbacks({ exec, surfaces, giSettle, getView, getState, draw }) {
  return {
    onSurfaceHashChange: (nextSurface, applyNow) => {
      if (!surfaceOptionsChanged(surfaces.getOptions(), nextSurface)) return;
      surfaces.setOptions(nextSurface);
      if (applyNow) void surfaces.applyMode(nextSurface);
    },
    onGiModeChange: async () => {
      giSettle.cancel();
      const state = getState();
      const view = getView();
      const rtActive = await syncDemoRtGi(exec, view, "full", { enabled: !state.baked });
      syncButtons(document, { ...state, textures: surfaces.getOptions().textures }, exec, view.readouts?.());
      await draw();
      if (rtActive) {
        await giSettle.start({ skip: state.baked, alreadyRendered: true, softwareFrames: 4, hardwareFrames: 12 });
      }
    },
    onAfterBakeToggle: async (baked) => {
      giSettle.cancel();
      if (baked) {
        exec.setRtGiEnabled?.(false);
        return;
      }
      const rtActive = await syncDemoRtGi(exec, getView(), "full", { enabled: true });
      if (rtActive) {
        await giSettle.start({ alreadyRendered: true, softwareFrames: 4, hardwareFrames: 12 });
      }
    },
  };
}

function createFlagshipControllers({
  canvas,
  photoCanvas,
  unsupported,
  wasmUrl,
  exec,
  Flagship,
  scannedModels,
  tierInfo,
  effectiveSurface,
  keys,
  touchMove,
  latencyTracker,
  getState,
  setState,
  getView,
  setView,
  getLastFrameMs,
  setLastFrameMs,
  isForceProbes,
  syncBaked,
  replaceHash,
  setStage,
}) {
  const dprCap = tierInfo?.settings?.dprCap ?? null;
  const allowStillPhoneRtGi = () =>
    tierInfo?.tier === "phone"
    && tierInfo?.source !== "override"
    && exec.backend === "webgpu"
    && keys.size === 0
    && touchMove.forward === 0
    && touchMove.strafe === 0;
  let surfaces = null;
  const drawQueue = createDrawQueue(
    canvas,
    exec,
    unsupported,
    getView,
    setLastFrameMs,
    null,
    {
      getDprCap: () => dprCap,
      onSyncQuality: () => syncQualityToExecutor(
        document,
        exec,
        getView(),
        getState(),
        isForceProbes(),
        { allowStillRtGi: allowStillPhoneRtGi() },
      ),
      latencyTracker,
      onTextureNeeds: (needs) => surfaces?.onFrame?.(needs),
    },
  );
  const { resizeCanvas, draw, drawSettlingFrame, requestRedraw } = drawQueue;
  surfaces = createSurfaceController({
    doc: document,
    exec,
    getView,
    initialOptions: effectiveSurface,
    assetsBaseUrl: new URL("../../assets/materials/", import.meta.url),
    wasmUrl,
    onSyncUi: (opts) => syncButtons(document, { ...getState(), textures: opts.textures }, exec, getView().readouts?.()),
    onRedraw: requestRedraw,
    onImmediateRedraw: draw,
  });
  syncGpuErrorsReadout(document, 0);
  const loop = createFlagshipLoop({
    getView,
    getState,
    getLastFrameMs,
    keys,
    getTouchVector: () => touchMove,
    getQualityCeilingCode: () => tierInfo?.settings?.ladderCeiling ?? 0,
    draw: requestRedraw,
    requestFrame: requestRedraw,
    device: exec.device ?? null,
    onGpuError: (count) => {
      syncGpuErrorsReadout(document, count);
    },
    onBreezeRefit: () => {
      if (exec.backend === "webgpu" && exec.isRtGiFrameActive?.()) {
        void syncDemoRtGi(exec, getView(), "refit", { enabled: !getState().baked });
      }
    },
    onSyncGiTelemetry: () => syncQualityToExecutor(
      document,
      exec,
      getView(),
      getState(),
      isForceProbes(),
      { allowStillRtGi: allowStillPhoneRtGi() },
    ),
  });
  const photoFlags = readPhotoUrlFlags(location);
  const photo = createFlagshipPhotoController({
    doc: document,
    photoCanvas,
    liveCanvas: canvas,
    getView,
    getCanvasSize: resizeCanvas,
    auto: true,
    isSceneAnimating: () => loop.isBreezeActive(),
    allowFallback: photoFlags.allowFallback,
    forceUnavailable: photoFlags.forceUnavailable,
    onResumeLive: () => requestRedraw(),
  });
  const giSettle = createGiSettleController({
    exec, draw, settleStep: drawSettlingFrame, loc: location, onStage: setStage,
  });
  const rebuild = createFlagshipRebuilder({
    doc: document, exec, Flagship, scannedModels,
    getState, setState, getView, setView,
    getTierInfo: () => tierInfo,
    surfaces, photo, loop, syncBaked, draw,
    settleStep: drawSettlingFrame, replaceHash,
    cancelSettle: giSettle.cancel, onSettleHandle: giSettle.replace, onStage: setStage,
    baseUrl: import.meta.url,
  });
  return { drawQueue, surfaces, loop, photo, giSettle, rebuild };
}

async function main() {
  const canvas = document.getElementById("view");
  const photoCanvas = document.getElementById("photo-view");
  const unsupported = document.getElementById("unsupported");
  const wasmUrl = new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url);
  const initialSurface = surfaceOptionsFromHash(location.hash, location.search);
  const setStage = (stage, detail = null) => setLoadStage(document, stage, detail);
  const replaceHash = (nextHash) => {
    if (location.hash !== nextHash) {
      history.replaceState(null, "", nextHash || location.pathname + location.search);
    }
  };

  const session = await initializeFlagshipSession({
    canvas,
    wasmUrl,
    initialSurface,
    baseUrl: import.meta.url,
    doc: document,
    onStage: setStage,
  });
  let { state, view } = session;
  const { exec, Flagship, scannedModels, lockedScale, tierInfo } = session;
  const effectiveSurface = session.initialSurface ?? initialSurface;

  const syncBaked = () => syncFlagshipBakedState(view, state, { baseUrl: import.meta.url });
  await yieldTask();
  syncButtons(document, { ...state, textures: effectiveSurface.textures }, exec, view.readouts?.());
  initComparePanel(document, import.meta.url, state.compare, (compare) => {
    state = { ...state, compare };
  });

  const isForceProbes = () =>
    (tierInfo?.tier === "phone" && tierInfo?.source === "override")
    || readGiOptsFromLocation(location.search, location.hash).forceProbes;
  const govReplay = governorReplayFromHash(location.hash, location.search);
  const motionReplay = motionReplayFromHash(location.hash, location.search);
  let lastFrameMs = 0;
  const keys = new Set();
  const touchMove = { forward: 0, strafe: 0 };
  const latencyTracker = createInputLatencyTracker();
  publishLatencyProbe(latencyTracker);
  const { drawQueue, surfaces, loop, photo, giSettle, rebuild } = createFlagshipControllers({
    canvas,
    photoCanvas,
    unsupported,
    wasmUrl,
    exec,
    Flagship,
    scannedModels,
    tierInfo,
    effectiveSurface,
    keys,
    touchMove,
    latencyTracker,
    getState: () => state,
    setState: (next) => { state = next; },
    getView: () => view,
    setView: (next) => { view = next; },
    getLastFrameMs: () => lastFrameMs,
    setLastFrameMs: (ms) => { lastFrameMs = ms; },
    isForceProbes,
    syncBaked,
    replaceHash,
    setStage,
  });
  const { draw, drawSettlingFrame, requestRedraw, drawSync } = drawQueue;
  const RAD = Math.PI / 180;
  let tourCtrl = null;
  tourCtrl = createDemoTourController({
    tourUrl: new URL("./tour.json", import.meta.url),
    button: document.getElementById("tour"),
    cancelTarget: window,
    doc: document,
    search: location.search,
    applyPose: ([x, y, z, yawDeg, pitchDeg]) => {
      const v = view;
      v.setPose(x, y, z, yawDeg * RAD, pitchDeg * RAD);
      v.step(0, 0, 1 / 60);
      if (lastFrameMs > 0) v.reportFrameMs(lastFrameMs);
    },
    renderFrame: () => drawSync(),
    onStart: () => {
      giSettle.cancel();
      photo.stop();
    },
  });
  const soundCtrl = createFlagshipSoundController({
    getView: () => view,
    getSeed: () => state.seed,
    isBreezeActive: () => loop.isBreezeActive(),
    doc: document,
  });
  const rebuildWithSound = async (...args) => {
    const res = await rebuild(...args);
    soundCtrl.refreshLayout();
    return res;
  };
  wireFlagshipInteractions({
    doc: document,
    win: window,
    canvas,
    keys,
    getState: () => ({ ...state, textures: surfaces.getOptions().textures }),
    setState: (next) => { state = next; },
    getView: () => view,
    exec,
    tierInfo,
    onTouchMove: (forward, strafe) => {
      touchMove.forward = forward;
      touchMove.strafe = strafe;
    },
    loop,
    photo,
    rebuild: rebuildWithSound,
    onToggleSound: soundCtrl.toggle,
    onUserInput: () => {
      tourCtrl?.stop();
      giSettle.cancel();
      photo.notifyMotion();
    },
    latencyTracker,
    onSetTextures: (mode) => void surfaces.applyMode(mode),
    ...createFlagshipGiCallbacks({
      exec,
      surfaces,
      giSettle,
      getView: () => view,
      getState: () => state,
      draw,
    }),
    syncBaked,
    draw,
    requestRedraw,
    replaceHash,
  });
  globalThis.__simbiguityStepFrame = () => drawSync();
  await finishInitialFlagshipBoot({
    doc: document, exec, view, state, canvas, lockedScale, forceProbes: isForceProbes(), govReplay,
    allowStillRtGi: tierInfo?.tier === "phone" && tierInfo?.source !== "override" && exec.backend === "webgpu",
    motionReplay,
    getLastFrameMs: () => lastFrameMs,
    setLastFrameMs: (ms) => { lastFrameMs = ms; },
    drawSync, draw, settleStep: drawSettlingFrame, surfaces,
    onSettleHandle: giSettle.replace,
    onStage: setStage,
  });
  void tourCtrl.autoStartIfRequested();
}

boot(main);
