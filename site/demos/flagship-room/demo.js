import { boot } from "../../js/boot.js";
import { loadRender } from "../../js/engines/render.js";
import { pickExecutor } from "../../js/engines/bridge.js";
import { fetchScannedModels } from "../../js/scanned-models.js";
import { createSurfaceController, surfaceOptionsChanged } from "../../js/surface-controller.js";
import { surfaceOptionsFromHash } from "../../js/texture-assets.js";
import { settleDemoRtGi, syncDemoRtGi } from "../../js/wgpu-gi-demo.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain, drawOrExplainPaced } from "../camera/unsupported.js";
import {
  applyLightMixing,
  createFlagshipHandlers,
  effectiveDpr,
  fetchBakeBytes,
  stateChangedForRebuild,
  syncBakedState,
} from "./baked.js";
import {
  bindFlagshipControls,
  bindPointerLook,
  bindWalkKeys,
  initComparePanel,
  syncButtons,
  writeReadouts,
} from "./controls.js";
import { advanceInitialAdaptation, createFlagshipLoop } from "./loop.js";
import { createFlagshipPhotoController } from "./photo.js";
import {
  advanceInitialCurtain,
  applyInitialCameraPose,
  uploadSceneAssets,
  uploadSceneMeshes,
  warmUpscalerHistory,
} from "./scene-assets.js";
import { cameraPoseFromHash, hashFromState, renderScaleFromHash, stateFromHash } from "./state.js";

const yieldTask = () => new Promise((r) => setTimeout(r, 0));

const FLAGSHIP_MODEL_IDS = ["ceramic_vase", "brass_vase", "alarm_clock", "brass_lantern"];

function installFlagshipModels(view, state, scannedModels) {
  if (state.mode !== "room") return;
  for (const [id, bytes] of scannedModels) {
    view.loadModel(id, bytes);
  }
}
function createCanvasResizer(canvas, exec) {
  return () => {
    const [w, h] = canvasSize(
      canvas.clientWidth,
      canvas.clientHeight,
      effectiveDpr(exec, window.devicePixelRatio),
    );
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    return [w, h];
  };
}

function wireFlagshipInteractions({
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
  drawSync,
  replaceHash,
}) {
  bindFlagshipControls(doc, {
    ...createFlagshipHandlers({
      getState,
      setState,
      getView,
      rebuild,
      syncBaked,
      uploadAssets: () => uploadSceneMeshes(exec, getView()),
      onSceneRefit: () => syncDemoRtGi(exec, getView(), "refit"),
      syncUi: () => syncButtons(doc, getState(), exec),
      draw,
      drawSync,
      loop,
      replaceHash,
    }),
    onSetTextures,
    onTogglePhoto: () => photo.toggle(),
  });
  bindPointerLook(canvas, (dyaw, dpitch) => {
    photo.stop();
    getView().look(dyaw, dpitch);
    drawSync();
  });
  bindWalkKeys(win, keys, () => {
    photo.stop();
    if (!loop.isBreezeActive()) loop.startLoop();
  });
  win.addEventListener("hashchange", () => {
    const next = stateFromHash(location.hash, location.search);
    const nextSurface = surfaceOptionsFromHash(location.hash, location.search);
    if (stateChangedForRebuild(getState(), next)) {
      onSurfaceHashChange?.(nextSurface, false);
      void rebuild(next);
    } else {
      onSurfaceHashChange?.(nextSurface, true);
    }
  });
  new ResizeObserver(() => {
    const [w, h] = canvasSize(
      canvas.clientWidth,
      canvas.clientHeight,
      effectiveDpr(exec, win.devicePixelRatio),
    );
    if (canvas.width !== w || canvas.height !== h) void draw();
  }).observe(canvas);
}

function createDrawQueue(canvas, exec, unsupported, getView, onFrameMs, onBeforeDraw = null) {
  const resizeCanvas = createCanvasResizer(canvas, exec);
  let drawing = false;
  let redrawQueued = false;

  async function draw() {
    if (drawing) return;
    drawing = true;
    try {
      const [w, h] = resizeCanvas();
      const t0 = performance.now();
      if (onBeforeDraw) await onBeforeDraw();
      await drawOrExplainPaced(exec, getView().frame(w, h), unsupported);
      const ms = performance.now() - t0;
      onFrameMs(ms);
      writeReadouts(document, getView().readouts(), ms);
    } finally {
      drawing = false;
      if (redrawQueued) {
        redrawQueued = false;
        void draw();
      }
    }
  }

  function scheduleDraw() {
    if (drawing) {
      redrawQueued = true;
      return;
    }
    void draw();
  }

  function drawSync() {
    const [w, h] = resizeCanvas();
    const t0 = performance.now();
    drawOrExplain(exec, getView().frame(w, h), unsupported);
    const ms = performance.now() - t0;
    onFrameMs(ms);
    writeReadouts(document, getView().readouts(), ms);
  }

  return { resizeCanvas, draw, scheduleDraw, drawSync };
}

function createFlagshipRebuilder({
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

  let view = new Flagship(state);
  installFlagshipModels(view, state, scannedModels);
  const lockedScale = renderScaleFromHash(location.hash, location.search);
  if (lockedScale !== null) view.setRenderScale(lockedScale);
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

  let lastFrameMs = 0;
  let loop = null;
  const keys = new Set();
  const { resizeCanvas, draw, scheduleDraw, drawSync } = createDrawQueue(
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
    draw,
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
    drawSync,
    replaceHash,
  });
  globalThis.__simbiguityStepFrame = () => drawSync();
  drawSync();
  await settleDemoRtGi(exec, draw, { skip: state.baked, alreadyRendered: true });
  warmUpscalerHistory(exec, view, canvas, lockedScale, () =>
    writeReadouts(document, view.readouts(), lastFrameMs),
  );
  document.body.dataset.ready = "true";
  surfaces.start();
}

boot(main);
