import { boot } from "../../js/boot.js";
import { loadCircuit3D } from "../../js/simbiguity-render.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain, drawOrExplainPaced } from "../camera/unsupported.js";
import {
  bindFlagshipControls,
  bindPointerLook,
  bindWalkKeys,
  initComparePanel,
  syncButtons,
  writeReadouts,
} from "./controls.js";
import { advanceInitialAdaptation, createFlagshipLoop } from "./loop.js";
import { cameraPoseFromHash, hashFromState, stateFromHash } from "./state.js";

const yieldTask = () => new Promise((r) => setTimeout(r, 0));

function uploadSceneAssets(exec, view) {
  for (const m of view.meshes()) {
    exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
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

async function main() {
  const canvas = document.getElementById("view");
  const unsupported = document.getElementById("unsupported");
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });

  const mod = await loadCircuit3D(
    new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url),
  );
  const Flagship = mod.Flagship;
  const exec = await WebGL2Executor.create(gl, {});
  await yieldTask();

  let state = stateFromHash(location.hash, location.search);
  let view = new Flagship(state);
  advanceInitialCurtain(view, state);
  applyInitialCameraPose(view, state, cameraPoseFromHash(location.hash, location.search));
  advanceInitialAdaptation(view, state);
  uploadSceneAssets(exec, view);
  await yieldTask();
  syncButtons(document, state);
  initComparePanel(document, import.meta.url, state.compare, (compare) => {
    state = { ...state, compare };
  });

  let lastFrameMs = 0;
  let drawing = false;
  const keys = new Set();

  const resizeCanvas = () => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    return [w, h];
  };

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

  async function rebuild(patch) {
    const prev = state;
    state = { ...state, ...patch, to: null, adapt: 0 };
    const nextHash = hashFromState(state);
    if (location.hash !== nextHash) {
      history.replaceState(null, "", nextHash || location.pathname + location.search);
    }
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
    uploadSceneAssets(exec, view);
    await yieldTask();
    syncButtons(document, state);
    await draw();
    loop.setAdapting(presetOnly);
  }

  bindFlagshipControls(document, {
    onRebuild: (patch) => {
      void rebuild(patch);
    },
    onToggleBreeze: () => loop.toggleBreeze(),
    onReset: () => {
      view.reset();
      uploadSceneAssets(exec, view);
      void draw();
    },
  });
  bindPointerLook(canvas, (dyaw, dpitch) => {
    view.look(dyaw, dpitch);
    drawSync();
  });
  bindWalkKeys(window, keys, () => {
    if (!loop.isBreezeActive()) loop.startLoop();
  });

  window.addEventListener("hashchange", () => {
    const next = stateFromHash(location.hash);
    if (next.preset !== state.preset || next.mode !== state.mode || next.seed !== state.seed) {
      void rebuild(next);
    }
  });
  new ResizeObserver(() => {
    void draw();
  }).observe(canvas);

  await draw();
  document.body.dataset.ready = "true";
}

boot(main);
