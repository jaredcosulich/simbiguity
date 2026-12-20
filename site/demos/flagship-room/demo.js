import { boot } from "../../js/boot.js";
import { loadRender } from "../../js/engines/render.js";
import { pickExecutor } from "../../js/engines/bridge.js";
import { fetchScannedModels } from "../../js/scanned-models.js";
import { createSurfaceController, surfaceOptionsChanged } from "../../js/surface-controller.js";
import { surfaceOptionsFromHash } from "../../js/texture-assets.js";
import { readGiOptsFromLocation, syncDemoRtGi } from "../../js/wgpu-gi-demo.js";
import { fetchBakeBytes, syncBakedState } from "./baked.js";
import { initComparePanel, syncButtons } from "./controls.js";
import { advanceInitialAdaptation, createFlagshipLoop } from "./loop.js";
import { createFlagshipPhotoController } from "./photo.js";
import {
  finishInitialFlagshipBoot,
  syncQualityToExecutor,
} from "./quality.js";
import {
  advanceInitialCurtain,
  applyInitialCameraPose,
  uploadSceneAssets,
} from "./scene-assets.js";
import {
  FLAGSHIP_MODEL_IDS,
  createDrawQueue,
  createFlagshipRebuilder,
  installFlagshipModels,
  wireFlagshipInteractions,
  yieldTask,
} from "./session.js";
import {
  cameraPoseFromHash,
  governorReplayFromHash,
  renderScaleFromHash,
  stateFromHash,
} from "./state.js";

function initFlagshipView(Flagship, state, scannedModels, hash, search) {
  const view = new Flagship(state);
  installFlagshipModels(view, state, scannedModels);
  const lockedScale = renderScaleFromHash(hash, search);
  if (lockedScale !== null) view.setRenderScale(lockedScale);
  return { view, lockedScale };
}

async function main() {
  const canvas = document.getElementById("view");
  const photoCanvas = document.getElementById("photo-view");
  const unsupported = document.getElementById("unsupported");

  let state = stateFromHash(location.hash, location.search);
  const initialSurface = surfaceOptionsFromHash(location.hash, location.search);
  const wantInitialBake =
    state.mode === "room" &&
    state.baked &&
    (state.preset === "noon" || state.preset === "lamplight");
  if (wantInitialBake) void fetchBakeBytes(state.preset, import.meta.url);

  const [mod, exec, scannedModels] = await Promise.all([
    loadRender(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url)),
    pickExecutor(canvas, {}),
    fetchScannedModels(FLAGSHIP_MODEL_IDS, new URL("../../models/", import.meta.url)),
  ]);
  const Flagship = mod.Flagship;
  await yieldTask();

  let { view, lockedScale } = initFlagshipView(Flagship, state, scannedModels, location.hash, location.search);
  await yieldTask();
  advanceInitialCurtain(view, state);
  applyInitialCameraPose(view, state, cameraPoseFromHash(location.hash, location.search));
  advanceInitialAdaptation(view, state);
  const syncBaked = () =>
    syncBakedState(view, state, { baseUrl: import.meta.url, yieldTask });
  const replaceHash = (nextHash) => {
    if (location.hash !== nextHash) {
      history.replaceState(null, "", nextHash || location.pathname + location.search);
    }
  };
  await syncBaked();
  view.setSurfaceDetail(initialSurface.textures !== "legacy");
  uploadSceneAssets(exec, view);
  await syncDemoRtGi(exec, view, "full");
  await yieldTask();
  syncButtons(document, { ...state, textures: initialSurface.textures }, exec);
  initComparePanel(document, import.meta.url, state.compare, (compare) => {
    state = { ...state, compare };
  });

  const { forceProbes } = readGiOptsFromLocation(location.search, location.hash);
  const govReplay = governorReplayFromHash(location.hash, location.search);
  let lastFrameMs = 0;
  let loop = null;
  const keys = new Set();
  const { resizeCanvas, draw, requestRedraw, scheduleDraw, drawSync } = createDrawQueue(
    canvas,
    exec,
    unsupported,
    () => view,
    (ms) => { lastFrameMs = ms; },
    async () => {
      if (loop?.isBreezeActive() && exec.backend === "webgpu" && exec.isRtGiFrameActive?.()) {
        await syncDemoRtGi(exec, view, "refit");
      }
    },
    {
      onSyncQuality: () => syncQualityToExecutor(document, exec, view, state, forceProbes),
    },
  );

  const surfaces = createSurfaceController({
    doc: document,
    exec,
    getView: () => view,
    initialOptions: initialSurface,
    assetsBaseUrl: new URL("../../assets/materials/", import.meta.url),
    wasmUrl: new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url),
    onSyncUi: (opts) => syncButtons(document, { ...state, textures: opts.textures }, exec),
    onRedraw: scheduleDraw,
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
    syncBaked,
    draw,
    requestRedraw,
    replaceHash,
  });
  globalThis.__simbiguityStepFrame = () => drawSync();
  await finishInitialFlagshipBoot({
    doc: document, exec, view, state, canvas, lockedScale, forceProbes, govReplay,
    getLastFrameMs: () => lastFrameMs,
    setLastFrameMs: (ms) => { lastFrameMs = ms; },
    drawSync, draw, surfaces,
  });
}

boot(main);
