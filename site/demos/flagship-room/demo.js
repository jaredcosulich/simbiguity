import { boot } from "../../js/boot.js";
import { readPhotoUrlFlags } from "../../js/photo-mode.js";
import { createSurfaceController, surfaceOptionsChanged } from "../../js/surface-controller.js";
import { surfaceOptionsFromHash } from "../../js/texture-assets.js";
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
    onStage: setStage,
  });
  let { state, view } = session;
  const { exec, Flagship, scannedModels, lockedScale } = session;

  const syncBaked = () => syncFlagshipBakedState(view, state, { baseUrl: import.meta.url });
  await yieldTask();
  syncButtons(document, { ...state, textures: initialSurface.textures }, exec, view.readouts?.());
  initComparePanel(document, import.meta.url, state.compare, (compare) => {
    state = { ...state, compare };
  });

  const isForceProbes = () => readGiOptsFromLocation(location.search, location.hash).forceProbes;
  const govReplay = governorReplayFromHash(location.hash, location.search);
  const motionReplay = motionReplayFromHash(location.hash, location.search);
  let lastFrameMs = 0;
  let loop = null;
  const keys = new Set();
  const { resizeCanvas, draw, drawSettlingFrame, requestRedraw, drawSync } = createDrawQueue(
    canvas,
    exec,
    unsupported,
    () => view,
    (ms) => { lastFrameMs = ms; },
    null,
    {
      onSyncQuality: () => syncQualityToExecutor(document, exec, view, state, isForceProbes()),
    },
  );
  const surfaces = createSurfaceController({
    doc: document,
    exec,
    getView: () => view,
    initialOptions: initialSurface,
    assetsBaseUrl: new URL("../../assets/materials/", import.meta.url),
    wasmUrl,
    onSyncUi: (opts) => syncButtons(document, { ...state, textures: opts.textures }, exec, view.readouts?.()),
    onRedraw: requestRedraw,
    onImmediateRedraw: draw,
  });
  syncGpuErrorsReadout(document, 0);
  loop = createFlagshipLoop({
    getView: () => view,
    getState: () => state,
    getLastFrameMs: () => lastFrameMs,
    keys,
    draw: requestRedraw,
    device: exec.device ?? null,
    onGpuError: (count) => {
      syncGpuErrorsReadout(document, count);
    },
    onBreezeRefit: () => {
      if (exec.backend === "webgpu" && exec.isRtGiFrameActive?.()) {
        void syncDemoRtGi(exec, view, "refit", { enabled: !state.baked });
      }
    },
    onSyncGiTelemetry: () => syncQualityToExecutor(document, exec, view, state, isForceProbes()),
  });
  const photoFlags = readPhotoUrlFlags(location);
  const photo = createFlagshipPhotoController({
    doc: document,
    photoCanvas,
    liveCanvas: canvas,
    getView: () => view,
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
    getState: () => state, setState: (next) => { state = next; },
    getView: () => view, setView: (next) => { view = next; },
    surfaces, photo, loop, syncBaked, draw,
    settleStep: drawSettlingFrame, replaceHash,
    cancelSettle: giSettle.cancel, onSettleHandle: giSettle.replace, onStage: setStage,
    baseUrl: import.meta.url,
  });
  wireFlagshipInteractions({
    doc: document,
    win: window,
    canvas,
    keys,
    getState: () => ({ ...state, textures: surfaces.getOptions().textures }),
    setState: (next) => { state = next; },
    getView: () => view,
    exec,
    loop,
    photo,
    rebuild,
    onUserInput: () => {
      giSettle.cancel();
      photo.notifyMotion();
    },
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
    motionReplay,
    getLastFrameMs: () => lastFrameMs,
    setLastFrameMs: (ms) => { lastFrameMs = ms; },
    drawSync, draw, settleStep: drawSettlingFrame, surfaces,
    onSettleHandle: giSettle.replace,
    onStage: setStage,
  });
}

boot(main);
