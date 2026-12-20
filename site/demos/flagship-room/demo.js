import { boot } from "../../js/boot.js";
import { createSurfaceController, surfaceOptionsChanged } from "../../js/surface-controller.js";
import { surfaceOptionsFromHash } from "../../js/texture-assets.js";
import { readGiOptsFromLocation, settleDemoRtGi, syncDemoRtGi } from "../../js/wgpu-gi-demo.js";
import { fetchBakeBytes, syncBakedState } from "./baked.js";
import { initComparePanel, syncButtons } from "./controls.js";
import { createDrawQueue } from "./draw-queue.js";
import { createFlagshipLoop } from "./loop.js";
import { createFlagshipPhotoController } from "./photo.js";
import {
  finishInitialFlagshipBoot,
  syncQualityToExecutor,
} from "./quality.js";
import {
  createFlagshipRebuilder,
  initializeFlagshipSession,
  wantBakeForState,
  yieldTask,
} from "./room-lifecycle.js";
import { wireFlagshipInteractions } from "./session.js";
import { governorReplayFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const photoCanvas = document.getElementById("photo-view");
  const unsupported = document.getElementById("unsupported");
  const wasmUrl = new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url);
  const initialSurface = surfaceOptionsFromHash(location.hash, location.search);

  const session = await initializeFlagshipSession({
    canvas,
    wasmUrl,
    initialSurface,
    baseUrl: import.meta.url,
  });
  let { state, view } = session;
  const { exec, Flagship, scannedModels, lockedScale } = session;

  const syncBaked = async () => {
    if (view.isWorker) {
      const bakeBytes = wantBakeForState(state)
        ? await fetchBakeBytes(state.preset, import.meta.url)
        : null;
      await view.setBaked(state, bakeBytes);
      return;
    }
    await syncBakedState(view, state, { baseUrl: import.meta.url, yieldTask });
  };
  const replaceHash = (nextHash) => {
    if (location.hash !== nextHash) {
      history.replaceState(null, "", nextHash || location.pathname + location.search);
    }
  };
  await yieldTask();
  syncButtons(document, { ...state, textures: initialSurface.textures }, exec, view.readouts?.());
  initComparePanel(document, import.meta.url, state.compare, (compare) => {
    state = { ...state, compare };
  });

  const isForceProbes = () => readGiOptsFromLocation(location.search, location.hash).forceProbes;
  const govReplay = governorReplayFromHash(location.hash, location.search);
  let lastFrameMs = 0;
  let loop = null;
  const keys = new Set();
  const { resizeCanvas, draw, requestRedraw, drawSync } = createDrawQueue(
    canvas,
    exec,
    unsupported,
    () => view,
    (ms) => { lastFrameMs = ms; },
    async () => {
      if (loop?.isBreezeActive() && exec.backend === "webgpu" && exec.isRtGiFrameActive?.()) {
        await syncDemoRtGi(exec, view, "refit", { enabled: !state.baked });
      }
    },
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
  loop = createFlagshipLoop({
    getView: () => view,
    getState: () => state,
    getLastFrameMs: () => lastFrameMs,
    keys,
    draw: requestRedraw,
  });
  const photo = createFlagshipPhotoController({
    doc: document,
    photoCanvas,
    getView: () => view,
    getCanvasSize: resizeCanvas,
  });
  const rebuild = createFlagshipRebuilder({
    doc: document,
    exec,
    Flagship,
    scannedModels,
    getState: () => state,
    setState: (next) => { state = next; },
    getView: () => view,
    setView: (next) => { view = next; },
    surfaces,
    photo,
    loop,
    syncBaked,
    draw,
    replaceHash,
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
    onSetTextures: (mode) => void surfaces.applyMode(mode),
    onSurfaceHashChange: (nextSurface, applyNow) => {
      if (!surfaceOptionsChanged(surfaces.getOptions(), nextSurface)) return;
      surfaces.setOptions(nextSurface);
      if (applyNow) void surfaces.applyMode(nextSurface);
    },
    onGiModeChange: async () => {
      const rtActive = await syncDemoRtGi(exec, view, "full", { enabled: !state.baked });
      syncButtons(document, { ...state, textures: surfaces.getOptions().textures }, exec, view.readouts?.());
      await draw();
      if (rtActive) {
        await settleDemoRtGi(exec, draw, { skip: state.baked, softwareFrames: 4, hardwareFrames: 12 });
      }
    },
    onAfterBakeToggle: async (baked) => {
      if (baked) {
        exec.setRtGiEnabled?.(false);
        return;
      }
      const rtActive = await syncDemoRtGi(exec, view, "full", { enabled: true });
      if (rtActive) {
        await settleDemoRtGi(exec, draw, { softwareFrames: 4, hardwareFrames: 12 });
      }
    },
    syncBaked,
    draw,
    requestRedraw,
    replaceHash,
  });
  globalThis.__simbiguityStepFrame = () => drawSync();
  await finishInitialFlagshipBoot({
    doc: document, exec, view, state, canvas, lockedScale, forceProbes: isForceProbes(), govReplay,
    getLastFrameMs: () => lastFrameMs,
    setLastFrameMs: (ms) => { lastFrameMs = ms; },
    drawSync, draw, surfaces,
  });
}

boot(main);
