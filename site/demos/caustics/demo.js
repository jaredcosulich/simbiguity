import { loadOptics } from "../../js/engines/optics.js";
import {
  CELL_SIZE,
  MAX_DEPTH,
  MIN_DEPTH,
  N_WATER,
  NX,
  NY,
  POOL_SPAN,
  applyPresetState,
  createInitialState,
  lensApertureForRadius,
  parseHash,
  pointerToPoolCoords,
} from "./state.js";
import { formatControlLabels, formatReadouts } from "./readouts.js";
import { drawDepthProfile } from "./depth-chart.js";

const $ = (id) => document.getElementById(id);

const surfaceCanvas = $("surface-canvas");
const floorCanvas = $("floor-canvas");
const depthCanvas = $("depth-canvas");
const surfaceCtx = surfaceCanvas.getContext("2d");
const floorCtx = floorCanvas.getContext("2d");

const summaryBar = $("summary-bar");
const statusMsg = $("status-msg");
const presetButtons = Array.from(document.querySelectorAll(".preset-tabs button[data-preset]"));

const sliderDepth = $("slider-depth");
const sliderSun = $("slider-sun");
const sliderRadius = $("slider-radius");
const rowRadius = $("row-radius");
const valDepth = $("val-depth");
const valSun = $("val-sun");
const valRadius = $("val-radius");
const btnDrop = $("btn-drop");
const btnPlay = $("btn-play");

const roTransmittance = $("ro-transmittance");
const roMean = $("ro-mean");
const roPeak = $("ro-peak");
const roEnergy = $("ro-energy");
const roFocus = $("ro-focus");

let state = createInitialState();
let pool = null;
let frameCounter = 0;
let cachedProfile = [];

function syncControls() {
  const labels = formatControlLabels(state);
  sliderDepth.value = state.depth.toFixed(2);
  valDepth.textContent = labels.depth;
  sliderSun.value = String(Math.round(state.sunAltDeg));
  valSun.textContent = labels.sun;
  sliderRadius.value = state.lensRadius.toFixed(2);
  valRadius.textContent = labels.radius;
  rowRadius.hidden = !labels.showRadius;
  for (const btn of presetButtons) {
    btn.setAttribute("aria-selected", String(btn.dataset.preset === state.preset));
  }
  summaryBar.textContent = labels.summary;
  btnPlay.textContent = labels.playLabel;
  btnPlay.disabled = labels.playDisabled;
}

function applyPreset(preset, fixedSteps = null, explicitPlay = null) {
  state = applyPresetState(state, preset, { fixedSteps, explicitPlay });
  pool.calm();
  if (preset === "ripples") {
    pool.addSource(POOL_SPAN * 0.16, POOL_SPAN * 0.22, 1.20, 0.011);
    pool.addSource(POOL_SPAN * 0.84, POOL_SPAN * 0.24, 1.08, 0.010);
    pool.addSource(POOL_SPAN * 0.22, POOL_SPAN * 0.84, 1.32, 0.010);
    pool.addSource(POOL_SPAN * 0.82, POOL_SPAN * 0.78, 0.96, 0.011);
    pool.addSource(POOL_SPAN * 0.50, POOL_SPAN * 0.14, 1.44, 0.009);
    pool.addSource(POOL_SPAN * 0.14, POOL_SPAN * 0.54, 1.14, 0.009);
    pool.step(fixedSteps ?? 170);
  } else if (preset === "drop") {
    pool.drop(POOL_SPAN * 0.5, POOL_SPAN * 0.5, 0.13, 0.032);
    pool.step(fixedSteps ?? 34);
  } else if (preset === "lens") {
    const aperture = lensApertureForRadius(state.lensRadius, POOL_SPAN);
    pool.setLens(state.lensRadius, aperture);
  }
  syncControls();
  refreshDepthProfile();
  renderOnce();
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

function renderOnce() {
  if (!pool) return;
  const { metrics, surfaceRgba, floorRgba } = pool.eval({
    sunAltDeg: state.sunAltDeg,
    sunAzDeg: state.sunAzDeg,
    depth: state.depth,
    nWater: N_WATER,
  });

  surfaceCtx.putImageData(new ImageData(surfaceRgba, metrics.nx, metrics.ny), 0, 0);
  floorCtx.putImageData(new ImageData(floorRgba, metrics.nx, metrics.ny), 0, 0);

  const readouts = formatReadouts(metrics, state.lensRadius, N_WATER);
  roTransmittance.textContent = readouts.transmittance;
  roMean.textContent = readouts.meanRatio;
  roPeak.textContent = readouts.peakRatio;
  roEnergy.textContent = readouts.energyError;
  roFocus.textContent = readouts.focusDepth;

  drawDepthProfile(depthCanvas, cachedProfile, state.depth, metrics.lensFocalDepth);
}

let pointerDown = false;
function dropAtPointer(canvas, ev) {
  if (!pool) return;
  const { x, y } = pointerToPoolCoords(ev.clientX, ev.clientY, canvas.getBoundingClientRect(), POOL_SPAN);
  if (state.preset === "lens" || state.preset === "still") {
    state = { ...state, preset: "drop", playing: true };
    pool.calm();
    syncControls();
  }
  pool.drop(x, y, 0.12, 0.018);
  refreshDepthProfile();
  renderOnce();
}

function bindEvents() {
  for (const canvas of [surfaceCanvas, floorCanvas]) {
    canvas.addEventListener("pointerdown", (ev) => {
      pointerDown = true;
      dropAtPointer(canvas, ev);
    });
    canvas.addEventListener("pointermove", (ev) => {
      if (pointerDown) dropAtPointer(canvas, ev);
    });
  }
  window.addEventListener("pointerup", () => {
    pointerDown = false;
  });

  for (const btn of presetButtons) {
    btn.addEventListener("click", () => {
      if (btn.dataset.preset === "lens") {
        state = { ...state, sunAltDeg: 90 };
      }
      applyPreset(btn.dataset.preset);
    });
  }

  sliderDepth.addEventListener("input", () => {
    state = { ...state, depth: parseFloat(sliderDepth.value) };
    syncControls();
    renderOnce();
  });

  sliderSun.addEventListener("input", () => {
    state = { ...state, sunAltDeg: parseFloat(sliderSun.value) };
    syncControls();
    refreshDepthProfile();
    renderOnce();
  });

  sliderRadius.addEventListener("input", () => {
    state = { ...state, lensRadius: parseFloat(sliderRadius.value) };
    if (state.preset === "lens") {
      pool.setLens(state.lensRadius, lensApertureForRadius(state.lensRadius, POOL_SPAN));
      refreshDepthProfile();
    }
    syncControls();
    renderOnce();
  });

  btnDrop.addEventListener("click", () => {
    if (state.preset === "lens" || state.preset === "still") {
      state = { ...state, preset: "drop", playing: true };
      pool.calm();
      syncControls();
    }
    pool.drop(POOL_SPAN * 0.5, POOL_SPAN * 0.5, 0.14, 0.020);
    refreshDepthProfile();
    renderOnce();
  });

  btnPlay.addEventListener("click", () => {
    state = { ...state, playing: !state.playing };
    syncControls();
  });
}

function tick() {
  if (pool && state.playing) {
    pool.step(1);
    frameCounter += 1;
    if (frameCounter % 15 === 0) {
      refreshDepthProfile();
    }
    renderOnce();
  }
  requestAnimationFrame(tick);
}

async function boot() {
  bindEvents();
  try {
    const optics = await loadOptics();
    pool = new optics.CausticPool(NX, NY, CELL_SIZE);
    const init = parseHash(window.location.hash);
    state = { ...state, depth: init.depth, sunAltDeg: init.sun, lensRadius: init.radius };
    applyPreset(init.preset, init.steps, init.play);
    window.addEventListener("hashchange", () => {
      const next = parseHash(window.location.hash);
      state = { ...state, depth: next.depth, sunAltDeg: next.sun, lensRadius: next.radius };
      applyPreset(next.preset, next.steps, next.play);
    });
    requestAnimationFrame(tick);
  } catch (err) {
    statusMsg.hidden = false;
    statusMsg.className = "error";
    statusMsg.textContent = `Could not load optics WASM bridge: ${err?.message ?? err}`;
    summaryBar.textContent = "Failed to initialize the optics engine.";
  }
}

boot();
