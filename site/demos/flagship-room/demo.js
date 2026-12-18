import { boot } from "../../js/boot.js";
import { loadCircuit3D } from "../../js/simbiguity-render.js";
import { pickExecutor } from "../../js/engines/bridge.js";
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
import { cameraPoseFromHash, hashFromState, renderScaleFromHash, stateFromHash } from "./state.js";

const yieldTask = () => new Promise((r) => setTimeout(r, 0));

function uploadSceneMeshes(exec, view) {
  for (const m of view.meshes()) {
    exec.uploadMesh(m.id, m.vertices, m.indices, m.surface, m.lightmapUvs);
  }
}

function uploadSceneAssets(exec, view) {
  uploadSceneMeshes(exec, view);
  for (const t of view.textures()) {
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  }
}

function advanceInitialCurtain(view, state) {
  if (state.t <= 0 || (state.mode !== "room" && state.mode !== "reflections")) return;
  let rem = state.t;
  while (rem > 0) {
    const dt = Math.min(rem, 0.05);
    view.step(0, 0, dt);
    rem -= dt;
  }
}

function applyInitialCameraPose(view, state, pose) {
  if (state.mode !== "room" && state.mode !== "reflections") return;
  if (pose.fwd !== 0 || pose.str !== 0) {
    const walkSpeed = 2.6;
    const dist = Math.hypot(pose.fwd, pose.str);
    const totalT = dist / walkSpeed;
    const fwdAxis = pose.fwd / dist;
    const strAxis = pose.str / dist;
    let rem = totalT;
    while (rem > 0) {
      const dt = Math.min(rem, 0.05);
      view.step(fwdAxis, strAxis, dt);
      rem -= dt;
    }
  }
  if (pose.yaw !== 0 || pose.pitch !== 0) {
    view.look((pose.yaw * Math.PI) / 180, (pose.pitch * Math.PI) / 180);
  }
}

function warmUpscalerHistory(exec, view, canvas, lockedScale, onDone) {
  if (lockedScale === null) return;
  // Accumulate jittered temporal-upscaler frames into native-resolution history
  // so deep-linked `#scale=0.67` captures demonstrate full reconstructed detail.
  for (let i = 0; i < 16; i++) {
    exec.execute(view.frame(canvas.width, canvas.height));
  }
  onDone();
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

  const mod = await loadCircuit3D(
    new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url),
  );
  const Flagship = mod.Flagship;
  const exec = await pickExecutor(canvas, {});
  await yieldTask();

  let view = new Flagship(state);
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

  async function rebuild(patch) {
    photo.stop();
    const prev = state;
    const presetReset =
      patch.preset !== undefined && patch.preset !== prev.preset
        ? { lampOnly: false, lamp: 1 }
        : {};
    state = { ...state, ...presetReset, ...patch, to: null, adapt: 0 };
    replaceHash(hashFromState(state));
    const presetOnly =
      prev.mode === "room" &&
      state.mode === "room" &&
      prev.seed === state.seed &&
      prev.preset !== state.preset;
    if (presetOnly) {
      view.setPreset(state.preset);
    } else {
      surfaces.cancel();
      view.free();
      view = new Flagship(state);
      view.setSurfaceDetail(surfaces.isDetailEnabled());
    }
    await syncBaked();
    if (presetOnly) uploadSceneMeshes(exec, view);
    else uploadSceneAssets(exec, view);
    await syncDemoRtGi(exec, view, presetOnly ? "refit" : "full");
    await yieldTask();
    syncButtons(document, { ...state, textures: surfaces.getOptions().textures }, exec);
    await draw();
    await settleDemoRtGi(exec, draw, { skip: state.baked, softwareFrames: 4, hardwareFrames: 12 });
    if (!presetOnly) surfaces.start();
    loop.setAdapting(presetOnly && !state.lampOnly);
  }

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
