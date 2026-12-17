import { boot } from "../../js/boot.js";
import { loadCircuit3D } from "../../js/simbiguity-render.js";
import { pickExecutor } from "../../js/engines/bridge.js";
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

function uploadSceneAssets(exec, view) {
  for (const m of view.meshes()) {
    exec.uploadMesh(m.id, m.vertices, m.indices, m.surface, m.lightmapUvs);
  }
  for (const t of view.textures()) {
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  }
}

function advanceInitialCurtain(view, state) {
  if (state.t <= 0 || state.mode !== "room") return;
  let rem = state.t;
  while (rem > 0) {
    const dt = Math.min(rem, 0.05);
    view.step(0, 0, dt);
    rem -= dt;
  }
}

function applyInitialCameraPose(view, state, pose) {
  if (state.mode !== "room") return;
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
      uploadAssets: () => uploadSceneAssets(exec, getView()),
      syncUi: () => syncButtons(doc, getState()),
      draw,
      drawSync,
      loop,
      replaceHash,
    }),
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
    const next = stateFromHash(location.hash);
    if (stateChangedForRebuild(getState(), next)) void rebuild(next);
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

async function main() {
  const canvas = document.getElementById("view");
  const photoCanvas = document.getElementById("photo-view");
  const unsupported = document.getElementById("unsupported");

  let state = stateFromHash(location.hash, location.search);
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
  uploadSceneAssets(exec, view);
  await yieldTask();
  syncButtons(document, state);
  initComparePanel(document, import.meta.url, state.compare, (compare) => {
    state = { ...state, compare };
  });

  let lastFrameMs = 0;
  let drawing = false;
  const keys = new Set();

  const resizeCanvas = createCanvasResizer(canvas, exec);

  async function draw() {
    if (drawing) return;
    drawing = true;
    try {
      const [w, h] = resizeCanvas();
      const t0 = performance.now();
      await drawOrExplainPaced(exec, view.frame(w, h), unsupported);
      lastFrameMs = performance.now() - t0;
      writeReadouts(document, view.readouts(), lastFrameMs);
    } finally {
      drawing = false;
    }
  }

  function drawSync() {
    const [w, h] = resizeCanvas();
    const t0 = performance.now();
    drawOrExplain(exec, view.frame(w, h), unsupported);
    lastFrameMs = performance.now() - t0;
    writeReadouts(document, view.readouts(), lastFrameMs);
  }

  const loop = createFlagshipLoop({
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
    const nextHash = hashFromState(state);
    replaceHash(nextHash);
    const presetOnly =
      prev.mode === "room" &&
      state.mode === "room" &&
      prev.seed === state.seed &&
      prev.preset !== state.preset;
    if (presetOnly) {
      view.setPreset(state.preset);
    } else {
      view.free();
      view = new Flagship(state);
    }
    await syncBaked();
    uploadSceneAssets(exec, view);
    await yieldTask();
    syncButtons(document, state);
    await draw();
    loop.setAdapting(presetOnly && !state.lampOnly);
  }

  wireFlagshipInteractions({
    doc: document,
    win: window,
    canvas,
    keys,
    getState: () => state,
    setState: (next) => {
      state = next;
    },
    getView: () => view,
    exec,
    loop,
    photo,
    rebuild,
    syncBaked,
    draw,
    drawSync,
    replaceHash,
  });
  drawSync();
  warmUpscalerHistory(exec, view, canvas, lockedScale, () =>
    writeReadouts(document, view.readouts(), lastFrameMs),
  );
  document.body.dataset.ready = "true";
}

boot(main);
