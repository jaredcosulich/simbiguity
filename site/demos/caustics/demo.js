import { pickExecutor } from "../../js/engines/bridge.js";
import { loadOptics } from "../../js/engines/optics.js";
import { acquireGpuSimContext } from "../../js/gpu-sim.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { createDemoTourController } from "../../js/tour-player.js";
import { FramePacer } from "../../js/webgl2-executor.js";
import { canvasPixel, canvasSize, CLICK_SLOP } from "../circuit-3d/pointer.js";
import { drawOrExplainPaced } from "../camera/unsupported.js";
import {
  CELL_SIZE,
  DEFAULT_CAMERA,
  MAX_DEPTH,
  MIN_DEPTH,
  N_WATER,
  NX,
  NY,
  POOL_SPAN,
  applyPresetState,
  createInitialState,
  lensApertureForRadius,
} from "./state.js";
import { formatReadouts } from "./readouts.js";
import {
  bindControlEvents,
  mergeHashState,
  presetRippleSources,
  resolvePokeTransition,
  syncControlsDom,
} from "./controls.js";
import { drawDepthProfile } from "./depth-chart.js";
import { createCausticsGpuBridge } from "./gpu-compute.js";

const $ = (id) => document.getElementById(id);
const yieldTask = () => new Promise((r) => setTimeout(r, 0));

const viewCanvas = $("view-3d");
const unsupported = $("unsupported");
const depthCanvas = $("depth-canvas");
const basinCaption = $("basin-caption");
const modeHint = $("mode-hint");

const summaryBar = $("summary-bar");
const statusMsg = $("status-msg");
const basinButtons = Array.from(document.querySelectorAll("button[data-basin]"));
const presetButtons = Array.from(document.querySelectorAll(".preset-tabs button[data-preset]"));
const modeButtons = Array.from(document.querySelectorAll("button[data-mode]"));

const sliderDepth = $("slider-depth");
const sliderSun = $("slider-sun");
const sliderDispersion = $("slider-dispersion");
const sliderRadius = $("slider-radius");
const rowRadius = $("row-radius");
const valDepth = $("val-depth");
const valSun = $("val-sun");
const valDispersion = $("val-dispersion");
const valRadius = $("val-radius");
const btnDrop = $("btn-drop");
const btnPlay = $("btn-play");
const btnReset = $("btn-reset");

const roNRgb = $("ro-nrgb");
const roTransmittance = $("ro-transmittance");
const roMean = $("ro-mean");
const roPeak = $("ro-peak");
const roEnergy = $("ro-energy");
const roFocus = $("ro-focus");
const roFsep = $("ro-fsep");

let state = createInitialState();
let pool = null;
let exec = null;
const gpuBridge = createCausticsGpuBridge({ doc: document, poolSpan: POOL_SPAN, nx: NX, ny: NY, nWater: N_WATER });
const pacer = new FramePacer();
let cachedProfile = [];
let meshesUploaded = false;
let texturesUploaded = false;
let texturesDirty = true;
let drawing = false;
let redrawQueued = false;
let firstFrameDrawn = false;
let lastFrameMs = performance.now();

function measureCanvas() {
  const dpr = Math.min(window.devicePixelRatio || 1, 1.5) * pacer.scale;
  return canvasSize(viewCanvas.clientWidth || 960, viewCanvas.clientHeight || 600, dpr);
}

const dom = {
  viewCanvas,
  basinCaption,
  modeHint,
  summaryBar,
  basinButtons,
  presetButtons,
  modeButtons,
  sliderDepth,
  sliderSun,
  sliderDispersion,
  sliderRadius,
  rowRadius,
  valDepth,
  valSun,
  valDispersion,
  valRadius,
  btnDrop,
  btnPlay,
  btnReset,
};

function syncControls() {
  syncControlsDom(dom, state, firstFrameDrawn);
}

async function applyPreset(preset, fixedSteps = null, explicitPlay = null) {
  state = applyPresetState(state, preset, { fixedSteps, explicitPlay });
  pool.calm();
  gpuBridge.resetField(preset, state.lensRadius);
  if (preset === "ripples") {
    for (const [x, y, freq, amp] of presetRippleSources(POOL_SPAN)) {
      pool.addSource(x, y, freq, amp);
    }
    pool.step(fixedSteps ?? 170);
    gpuBridge.sync(state, Math.min(120, fixedSteps ?? 120));
  } else if (preset === "drop") {
    pool.drop(POOL_SPAN * 0.5, POOL_SPAN * 0.5, 0.13, 0.032);
    pool.step(fixedSteps ?? 34);
    const res = gpuBridge.resolution;
    gpuBridge.sync(state, Math.min(34, fixedSteps ?? 34), [res * 0.5, res * 0.5, res * 0.07, 0.032]);
  } else if (preset === "lens") {
    const aperture = lensApertureForRadius(state.lensRadius, POOL_SPAN);
    pool.setLens(state.lensRadius, aperture);
    gpuBridge.sync(state, 0);
  } else {
    gpuBridge.sync(state, 0);
  }
  texturesDirty = true;
  syncControls();
  await yieldTask();
  refreshDepthProfile();
  await yieldTask();
  await renderOnce();
}

function refreshDepthProfile() {
  if (!pool) return;
  cachedProfile = pool.depthProfile({
    sunAltDeg: state.sunAltDeg,
    sunAzDeg: state.sunAzDeg,
    nWater: N_WATER,
    minDepth: MIN_DEPTH,
    maxDepth: MAX_DEPTH,
    samples: 26,
  });
}

async function draw3dOnly(intervalMs = null) {
  if (!pool || !exec) return;
  if (drawing) {
    redrawQueued = true;
    return;
  }
  drawing = true;
  try {
    const t0 = performance.now();
    const [w, h] = measureCanvas();
    if (viewCanvas.width !== w) viewCanvas.width = w;
    if (viewCanvas.height !== h) viewCanvas.height = h;
    if (!meshesUploaded) {
      pool.uploadMeshes(exec);
      meshesUploaded = true;
      await yieldTask();
    }
    if (!texturesUploaded || texturesDirty) {
      pool.uploadTextures(exec, texturesUploaded);
      texturesUploaded = true;
      texturesDirty = false;
    }
    const words = pool.renderFrame(w, h);
    await drawOrExplainPaced(exec, words, unsupported);
    if (!firstFrameDrawn) {
      firstFrameDrawn = true;
      syncControls();
    }
    if (intervalMs !== null) {
      pacer.frame(performance.now() - t0, intervalMs, exec.lastGpuMs());
    }
  } finally {
    drawing = false;
    if (redrawQueued) {
      redrawQueued = false;
      void draw3dOnly();
    }
  }
}

async function renderOnce(intervalMs = null) {
  if (!pool) return;
  const metrics = pool.evalSpectral({
    sunAltDeg: state.sunAltDeg,
    sunAzDeg: state.sunAzDeg,
    depth: state.depth,
    dispersion: state.dispersion,
  });

  const readouts = formatReadouts(metrics, state.lensRadius, N_WATER);
  roNRgb.textContent = readouts.nRgb;
  roTransmittance.textContent = readouts.transmittance;
  roMean.textContent = readouts.meanRatio;
  roPeak.textContent = readouts.peakRatio;
  roEnergy.textContent = readouts.energyError;
  roFocus.textContent = readouts.focusDepth;
  roFsep.textContent = readouts.focalSeparation;

  drawDepthProfile(depthCanvas, cachedProfile, state.depth, metrics.lensFocalDepth);
  gpuBridge.sync(state, 0);
  gpuBridge.updateBadge();
  await draw3dOnly(intervalMs);
}

let pokeActive = false;
let pointerOrigin = null;
let shiftOrbiting = false;

function pokeAtEvent(ev) {
  if (!pool) return false;
  const rect = viewCanvas.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return false;
  const [px, py] = canvasPixel(rect, viewCanvas.width, viewCanvas.height, ev.clientX, ev.clientY);
  const hit = pool.pokeAt(px, py, viewCanvas.width, viewCanvas.height, 0.13, 0.022);
  if (hit) {
    texturesDirty = true;
    const next = resolvePokeTransition(state);
    if (next !== state) {
      state = next;
      syncControls();
    }
    refreshDepthProfile();
    void renderOnce();
  }
  return hit;
}

function bindEvents() {
  // Orbit & zoom via shared bindOrbitZoom: active in Orbit mode, or Shift+drag in Poke mode
  const orbitProxy = {
    orbit(dYawDeg, dPitchDeg) {
      if (!pool) return;
      if (state.mode === "orbit" || shiftOrbiting) {
        pool.orbit(dYawDeg, dPitchDeg);
      }
    },
    zoom(factor) {
      if (!pool) return;
      pool.zoom(factor);
    },
  };
  bindOrbitZoom(viewCanvas, () => orbitProxy, () => {
    if (state.mode === "orbit" || shiftOrbiting || !pokeActive) {
      void draw3dOnly();
    }
  });

  viewCanvas.addEventListener("pointerdown", (ev) => {
    shiftOrbiting = ev.shiftKey || ev.button === 2;
    pointerOrigin = { x: ev.clientX, y: ev.clientY };
    if (state.mode === "poke" && !shiftOrbiting) {
      pokeActive = true;
      pokeAtEvent(ev);
    }
  });
  viewCanvas.addEventListener("pointermove", (ev) => {
    if (pokeActive && state.mode === "poke" && !shiftOrbiting) {
      pokeAtEvent(ev);
    }
  });
  window.addEventListener("pointerup", (ev) => {
    if (pointerOrigin && state.mode === "orbit" && !shiftOrbiting) {
      const dist = Math.hypot(ev.clientX - pointerOrigin.x, ev.clientY - pointerOrigin.y);
      if (dist < CLICK_SLOP) {
        pokeAtEvent(ev);
      }
    }
    pokeActive = false;
    shiftOrbiting = false;
    pointerOrigin = null;
  });

  bindControlEvents(dom, {
    onBasin(basin) {
      state = { ...state, basin };
      if (pool) pool.setBasin(state.basin);
      texturesDirty = true;
      syncControls();
      void renderOnce();
    },
    onMode(mode) {
      state = { ...state, mode };
      syncControls();
    },
    onPreset(preset) {
      if (preset === "lens") state = { ...state, sunAltDeg: 90 };
      void applyPreset(preset);
    },
    onDepth(depth) {
      state = { ...state, depth };
      texturesDirty = true;
      syncControls();
      void renderOnce();
    },
    onSun(sunAltDeg) {
      state = { ...state, sunAltDeg };
      texturesDirty = true;
      syncControls();
      refreshDepthProfile();
      void renderOnce();
    },
    onDispersion(dispersion) {
      state = { ...state, dispersion };
      if (pool) pool.setDispersion(state.dispersion);
      texturesDirty = true;
      syncControls();
      void renderOnce();
    },
    onRadius(lensRadius) {
      state = { ...state, lensRadius };
      if (state.preset === "lens") {
        pool.setLens(state.lensRadius, lensApertureForRadius(state.lensRadius, POOL_SPAN));
        texturesDirty = true;
        refreshDepthProfile();
      }
      syncControls();
      void renderOnce();
    },
    onDrop() {
      if (state.preset === "lens" || state.preset === "still") {
        state = resolvePokeTransition(state);
        pool.calm();
        syncControls();
      }
      pool.drop(POOL_SPAN * 0.5, POOL_SPAN * 0.5, 0.14, 0.024);
      texturesDirty = true;
      refreshDepthProfile();
      void renderOnce();
    },
    onTogglePlay() {
      state = { ...state, playing: !state.playing };
      syncControls();
    },
    onResetView() {
      state = { ...state, yaw: DEFAULT_CAMERA.yaw, pitch: DEFAULT_CAMERA.pitch, dist: DEFAULT_CAMERA.dist };
      if (pool) {
        pool.setCamera({ yaw: state.yaw, pitch: state.pitch, distance: state.dist });
        void draw3dOnly();
      }
    },
  });
}

async function applyHashState(hashStr) {
  const { nextState, init } = mergeHashState(state, hashStr);
  state = nextState;
  pool.setBasin(state.basin);
  pool.setDispersion(state.dispersion);
  pool.setCamera({ yaw: state.yaw, pitch: state.pitch, distance: state.dist });
  if (state.lens && typeof pool.setCameraLens === "function") {
    pool.setCameraLens(state.lens.focal35mm, state.lens.ev100);
  }
  await applyPreset(init.preset, init.steps, init.play);
}

function tick(now) {
  if (pool && exec && state.playing && !drawing && !exec.gpuTimer?.busy?.()) {
    const intervalMs = Math.max(1, now - lastFrameMs);
    lastFrameMs = now;
    const t0 = performance.now();
    pool.step(1);
    if (state.preset !== "lens" && state.preset !== "still") {
      texturesDirty = true;
    }
    if (gpuBridge.isActive()) {
      gpuBridge.sync(state, 1);
    } else {
      gpuBridge.setLastCpuStepMs(performance.now() - t0);
    }
    void renderOnce(intervalMs);
  }
  requestAnimationFrame(tick);
}

async function boot() {
  bindEvents();
  try {
    const [optics, selectedExec] = await Promise.all([
      loadOptics(),
      pickExecutor(viewCanvas, { webglAttributes: { antialias: false, preserveDrawingBuffer: true } }),
    ]);
    exec = selectedExec;
    const gpuCtx = await acquireGpuSimContext({ exec, hash: window.location.hash });
    await gpuBridge.init(exec, gpuCtx);
    await yieldTask();
    pool = new optics.CausticPool(NX, NY, CELL_SIZE);
    await yieldTask();
    await applyHashState(window.location.hash);
    gpuBridge.updateBadge();
    const RAD = Math.PI / 180;
    const tourCtrl = createDemoTourController({
      tourUrl: new URL("./tour.json", import.meta.url),
      button: $("tour"),
      cancelTarget: window,
      doc: document,
      search: window.location.search,
      applyPose: ([yawDeg, pitchDeg, distance]) => {
        if (!pool) return;
        const yaw = yawDeg * RAD;
        const pitch = pitchDeg * RAD;
        state = { ...state, yaw, pitch, dist: distance };
        pool.setCamera({ yaw, pitch, distance });
      },
      renderFrame: () => draw3dOnly(),
    });
    document.body.dataset.ready = "true";
    void tourCtrl.autoStartIfRequested();
    window.addEventListener("hashchange", () => { void applyHashState(window.location.hash); });
    new ResizeObserver(() => {
      if (!firstFrameDrawn) return;
      const [w, h] = measureCanvas();
      if (viewCanvas.width !== w || viewCanvas.height !== h) void draw3dOnly();
    }).observe(viewCanvas);
    lastFrameMs = performance.now();
    requestAnimationFrame(tick);
  } catch (err) {
    statusMsg.hidden = false;
    statusMsg.className = "error";
    statusMsg.textContent = `Could not initialize 3D optics engine: ${err?.message ?? err}`;
    summaryBar.textContent = "Failed to initialize the 3D optics engine.";
  }
}

boot();
