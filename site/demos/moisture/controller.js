// controller.js — stateful GPU/WASM lifecycle, rendering helpers, and input
// orchestration for the interactive 3D moisture showcase.

import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncAirSliders, syncControls } from "./controls.js";
import { bindCanvasPointer } from "./pointer.js";
import { writeReadouts } from "./readouts.js";
import { runInitialBoot } from "./startup.js";
import {
  frameStepSeconds,
  hashFromState,
  SCENE_INFO,
  stateFromHash,
  warmUpSimulation,
} from "./state.js";

/** Uploads all dynamic wet-material textures owned by `sim` to `exec`. */
export function uploadMoistureTextures(sim, exec) {
  const textures = sim.textures();
  for (const t of textures) {
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  }
  return textures.length;
}

/** Uploads meshes and textures for the active moisture scene into `exec`. */
export function uploadMoistureAssets(sim, exec) {
  const meshes = sim.meshes();
  for (const m of meshes) {
    exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
  }
  const textureCount = uploadMoistureTextures(sim, exec);
  return { meshCount: meshes.length, textureCount };
}

/** Resizes `canvas` backing store to match its CSS size times `dpr`, returning `[w, h]`. */
export function resizeMoistureCanvas(canvas, dpr) {
  const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  return [w, h];
}

/** Resizes `canvas`, encodes one 3D frame from `sim`, and optionally records `timing.encodeMs`. */
export function encodeMoistureFrame(sim, canvas, dpr, timing = null) {
  const [w, h] = resizeMoistureCanvas(canvas, dpr);
  const encStart = timing ? performance.now() : 0;
  const cmds = sim.frame(w, h);
  if (timing) timing.encodeMs = performance.now() - encStart;
  return cmds;
}

/** Executes encoded frame commands on `exec` and updates the DOM physical readouts. */
export function presentMoistureFrame(exec, doc, sim, sceneSlug, cmds) {
  exec.execute(cmds);
  writeReadouts(doc, sim.readouts(), sceneSlug);
}

/**
 * Advances one frame-loop tick when live or dirty, uploading updated textures
 * and drawing. Returns `{ drew, dirty }`.
 */
export function stepMoistureFrame({
  sim,
  paused,
  dirty,
  dt,
  speed,
  scale,
  timing = null,
  uploadTextures,
  draw,
}) {
  if (!sim) return { drew: false, dirty };
  if (paused) {
    if (!dirty) return { drew: false, dirty: false };
    draw(scale, timing);
    return { drew: true, dirty: false };
  }
  const simDt = frameStepSeconds(dt, speed);
  if (simDt > 0) {
    const stepStart = timing ? performance.now() : 0;
    sim.advance(simDt);
    if (timing) timing.stepMs = performance.now() - stepStart;
    uploadTextures();
  } else if (!dirty) {
    return { drew: false, dirty: false };
  }
  draw(scale, timing);
  return { drew: true, dirty: false };
}

/** Builds DOM control callbacks for the moisture showcase controller. */
export function buildMoistureControlHandlers(ctx) {
  return {
    onScene: (scene) => {
      const info = SCENE_INFO[scene];
      ctx.go({ scene, liquid: info.defaultLiquid, speed: info.defaultSpeed, t: 0, still: false });
    },
    onLiquid: (liquid) => ctx.setLiquid(liquid),
    onDripCentre: () => ctx.dripCentre(),
    onSpeed: (speed) => ctx.setSpeed(speed),
    onTogglePause: () => ctx.togglePause(),
    onRestart: () => ctx.go({ t: 0, still: false }),
    onAir: (temp, rh) => ctx.setAir(temp, rh),
  };
}

/** Builds canvas pointer callbacks (orbit, zoom, click-to-drip) for the moisture controller. */
export function buildMoisturePointerHandlers(ctx) {
  return {
    onOrbit: (dYaw, dPitch) => ctx.orbit(dYaw, dPitch),
    onZoom: (factor) => ctx.zoom(factor),
    onDripAt: (px, py) => ctx.dripAt(px, py),
  };
}

function buildControllerContext({
  moisture,
  exec,
  canvas,
  doc,
  getState,
  setState,
  getSim,
  getPaused,
  setPaused,
  markDirty,
  clearDirty,
  draw,
  go,
}) {
  const liquidCode = () => moisture.LIQUIDS[getState().liquid] ?? moisture.LIQUIDS.tea;
  return {
    go,
    setLiquid: (liquid) => {
      setState({ ...getState(), liquid });
      syncControls(doc, getState(), getPaused());
    },
    dripCentre: () => {
      const s = getState();
      getSim().drip(s.scene === "plaster" ? 0.25 : 0.5, 0.5, liquidCode());
      uploadMoistureTextures(getSim(), exec);
      markDirty();
      if (getPaused()) {
        draw();
        clearDirty();
      }
    },
    setSpeed: (speed) => setState({ ...getState(), speed }),
    togglePause: () => {
      setPaused(!getPaused());
      syncControls(doc, getState(), getPaused());
    },
    setAir: (temp, rh) => {
      getSim().setAir(temp, rh / 100);
      writeReadouts(doc, getSim().readouts(), getState().scene);
    },
    orbit: (dYaw, dPitch) => {
      getSim().orbit(dYaw, dPitch);
      markDirty();
    },
    zoom: (factor) => {
      getSim().zoom(factor);
      markDirty();
    },
    dripAt: (px, py) => {
      if (getSim().dripScreen(px, py, canvas.width, canvas.height, liquidCode())) {
        uploadMoistureTextures(getSim(), exec);
        markDirty();
      }
    },
  };
}

/**
 * Creates the stateful moisture showcase controller managing WASM scene
 * lifecycle, GPU uploads, initial boot, controls, pointer input, and frame steps.
 */
export function createMoistureController({
  moisture,
  exec,
  canvas,
  pacer,
  doc = document,
  win = window,
  bindDom = true,
}) {
  let state = stateFromHash(win.location.hash);
  let sim = null;
  let paused = state.still;
  let dirty = true;

  const currentDpr = (scale = pacer.scale) => (win.devicePixelRatio || 1) * scale;
  const uploadTextures = () => uploadMoistureTextures(sim, exec);
  const encodeFrame = (scale = pacer.scale, timing = null) =>
    encodeMoistureFrame(sim, canvas, currentDpr(scale), timing);
  const presentFrame = (cmds) => presentMoistureFrame(exec, doc, sim, state.scene, cmds);
  const draw = (scale = pacer.scale, timing = null) => presentFrame(encodeFrame(scale, timing));

  const buildSceneState = () => {
    sim?.free();
    sim = moisture.scene(state.scene);
    if (state.t > 0) warmUpSimulation(sim, state.t);
  };
  const uploadSceneAssets = () => uploadMoistureAssets(sim, exec);
  const syncSceneUi = () => {
    syncControls(doc, state, paused);
    const r = sim.readouts();
    syncAirSliders(doc, r.temp_c, r.rh_pct);
  };
  const markReady = (timer = null) => {
    dirty = false;
    if (timer && typeof win === "object" && win) win.__moistureBootTimings = timer.timings;
    if (doc?.body?.dataset) doc.body.dataset.ready = "true";
  };
  const rebuild = () => {
    buildSceneState();
    uploadSceneAssets();
    syncSceneUi();
    draw();
    markReady();
  };
  const go = (next) => {
    state = { ...state, ...next };
    paused = state.still;
    const url = hashFromState(state) || win.location.pathname + win.location.search;
    win.history.replaceState(null, "", url);
    rebuild();
  };

  if (bindDom) {
    const ctx = buildControllerContext({
      moisture,
      exec,
      canvas,
      doc,
      getState: () => state,
      setState: (s) => { state = s; },
      getSim: () => sim,
      getPaused: () => paused,
      setPaused: (p) => { paused = p; },
      markDirty: () => { dirty = true; },
      clearDirty: () => { dirty = false; },
      draw,
      go,
    });
    bindControls(doc, buildMoistureControlHandlers(ctx));
    bindCanvasPointer(canvas, buildMoisturePointerHandlers(ctx), () => currentDpr());
  }

  return {
    bootInitial: (timer = null) =>
      runInitialBoot({
        buildScene: buildSceneState,
        uploadAssets: uploadSceneAssets,
        syncUi: syncSceneUi,
        encodeFirstFrame: () => encodeFrame(),
        executeFirstFrame: presentFrame,
        exec,
        markReady: () => markReady(timer),
        timer,
      }),
    rebuild,
    draw,
    markDirty: () => { dirty = true; },
    applyHash: (hash) => {
      state = stateFromHash(hash);
      paused = state.still;
      rebuild();
    },
    stepFrame: (dt, scale, timing) => {
      const result = stepMoistureFrame({
        sim,
        paused,
        dirty,
        dt,
        speed: state.speed,
        scale,
        timing,
        uploadTextures,
        draw,
      });
      dirty = result.dirty;
      return result.drew;
    },
    getSim: () => sim,
    getState: () => ({ ...state, paused, dirty }),
    dispose: () => {
      sim?.free();
      sim = null;
    },
  };
}
