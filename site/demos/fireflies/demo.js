// Interactive photorealistic 3D Firefly Meadow at Night demo.
// Driven by simbiguity-fireflies-wasm (Mirollo–Strogatz + Ermentrout Swarm,
// Krisciunas–Schaefer moonlight + star dome, 562 nm Gaussian spectrum,
// GrassLayer meadow, HDR bloom, and CIE mesopic night vision) rendered on WebGL2.

import { preferWorker } from "../../js/engines/bridge.js";
import { loadFireflies } from "../../js/engines/fireflies.js";
import { FramePacer, publishPacerProbe } from "../../js/frame-pacer.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawChart } from "./chart-view.js";
import { showStatus, syncControls, wireControls } from "./controls.js";
import { normalizeBridgeSnapshot } from "./meadow-view.js";
import { createFirefliesPlayback } from "./playback.js";
import { renderReadouts } from "./readouts.js";
import {
  NIGHT_MODES,
  effectiveRadius,
  formatHash,
  nightModeFor,
  parseHash,
  stateForScene,
} from "./state.js";

const DEG_TO_RAD = Math.PI / 180;
const byId = (id) => document.getElementById(id);
const yieldTask = () => new Promise((r) => setTimeout(r, 0));

const pacer = new FramePacer();
let firefliesApi = null;
let exec = null;
let sim = null;
let state = parseHash(window.location.hash);
let backingScale = 1;
let unsubWorkerState = null;

function measureCanvas() {
  const canvas = byId("meadow-canvas");
  const [w, h] = canvasSize(
    canvas.clientWidth || 720,
    canvas.clientHeight || 450,
    backingScale,
  );
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  return [w, h];
}

function currentControlPayload() {
  const mode = NIGHT_MODES[nightModeFor(state.night)];
  return {
    controls: {
      epsilon: state.epsilon,
      radius: effectiveRadius(state.radius),
      adapt: state.adapt,
      torchOn: state.torch,
      torchPeriod: state.torchPeriod,
      wallOn: state.occluder,
    },
    eyeLevel: state.eyeLevel,
    nightJd: mode.jd,
  };
}

function drawHudFromReadouts(raw) {
  if (!raw) return;
  const { snap, nightSky } = normalizeBridgeSnapshot(raw);
  drawChart(byId("chart-canvas"), snap, state);
  renderReadouts(document, snap, state, nightSky);
}

const playback = createFirefliesPlayback({
  pacer,
  getSim: () => sim,
  getExec: () => exec,
  getState: () => state,
  measureCanvas,
  drawHudFromReadouts,
});
const drawFrame = (cmds, readouts) => playback.drawFrame(cmds, readouts);
const startLoop = () => playback.startLoop();
const stopLoop = () => playback.stopLoop();

function applyLiveControls() {
  if (!sim) return;
  const payload = currentControlPayload();
  if (sim.isWorker) {
    const [width, height] = measureCanvas();
    sim.sendInput({ ...payload, width, height }, { encode: !state.play });
    return;
  }
  sim.setControls(payload.controls);
  sim.setEyeLevel(payload.eyeLevel);
  sim.setNight(payload.nightJd);
}

function updateHash() {
  const next = formatHash(state);
  if (window.location.hash !== next) {
    history.replaceState(null, "", next);
  }
}

async function rebuildScene(useFrozenSeek) {
  document.body.dataset.ready = "false";
  stopLoop();
  syncControls(document, state);
  updateHash();
  if (!firefliesApi || !exec) return;

  if (unsubWorkerState) { unsubWorkerState(); unsubWorkerState = null; }
  if (sim) {
    sim.free();
    sim = null;
  }
  playback.resetUploads();

  sim = firefliesApi.scene(state.scene, state.seed);
  if (sim.isWorker) {
    const [width, height] = measureCanvas();
    const payload = currentControlPayload();
    const snap = await sim.init({
      ...payload,
      seekT: useFrozenSeek && state.t > 0 ? state.t : 0,
      initialAdvance: useFrozenSeek && state.t > 0 ? 0 : 0.15,
      width,
      height,
    });
    unsubWorkerState = sim.onState((entry) => {
      if (!state.play && entry?.commands?.length) {
        void drawFrame(entry.commands, entry.readouts);
      }
    });
    await drawFrame(snap.commands, snap.readouts);
  } else {
    applyLiveControls();
    if (useFrozenSeek && state.t > 0) {
      // Advance in 1/120 s-aligned chunks so frozen snapshots match exact crest timing.
      const totalTicks = Math.round(state.t * 120);
      const samples = Math.max(1, Math.min(120, Math.round(state.t * 2)));
      let done = 0;
      for (let i = 1; i <= samples; i++) {
        const target = Math.round((totalTicks * i) / samples);
        const ticks = target - done;
        if (ticks > 0) {
          sim.advance(ticks / 120);
          done = target;
        }
      }
    } else {
      // Advance briefly so initial dusk flicker is immediately visible.
      sim.advance(0.15);
    }
    await drawFrame();
  }

  showStatus(document, "");
  document.body.dataset.ready = "true";
  if (state.play) startLoop();
}

async function triggerManualTorch() {
  if (!sim) return;
  const [width, height] = measureCanvas();
  await sim.torchPulse(0.14, { width, height });
  await drawFrame();
  if (!state.play) {
    state.play = true;
    syncControls(document, state);
    updateHash();
    startLoop();
  }
}

async function handleCanvasPick(evt) {
  if (!sim) return;
  const canvas = byId("meadow-canvas");
  const rect = canvas.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return;
  const px = ((evt.clientX - rect.left) / rect.width) * canvas.width;
  const py = ((evt.clientY - rect.top) / rect.height) * canvas.height;
  const hit = await sim.pickTorch(px, py, canvas.width, canvas.height);
  if (hit) {
    state.torch = true;
    syncControls(document, state);
    updateHash();
    await drawFrame();
  } else {
    await triggerManualTorch();
  }
}

function togglePlay() {
  state.play = !state.play;
  syncControls(document, state);
  updateHash();
  if (!state.play) {
    stopLoop();
    return;
  }
  if (!sim) {
    void rebuildScene(false);
    return;
  }
  startLoop();
}

async function boot() {
  document.body.dataset.ready = "false";
  publishPacerProbe(pacer);
  const canvas = byId("meadow-canvas");
  let downPos = null;
  canvas.addEventListener("pointerdown", (e) => {
    if (e.button === 0) downPos = { x: e.clientX, y: e.clientY };
  });
  canvas.addEventListener("pointerup", (e) => {
    if (!downPos || e.button !== 0) return;
    const dx = e.clientX - downPos.x;
    const dy = e.clientY - downPos.y;
    downPos = null;
    if (dx * dx + dy * dy < 36) {
      void handleCanvasPick(e);
    }
  });

  wireControls(document, window, {
    skipCanvasClick: true,
    onSelectScene: (sceneKey) => {
      state = stateForScene(sceneKey);
      void rebuildScene(false);
    },
    onTogglePlay: togglePlay,
    onManualTorch: () => { void triggerManualTorch(); },
    onReset: () => { void rebuildScene(!state.play); },
    onParamChange: (key, value) => {
      state[key] = value;
      syncControls(document, state);
      updateHash();
      if (!sim) return;
      applyLiveControls();
      if (!sim.isWorker) void drawFrame();
    },
    onHashChange: () => {
      state = parseHash(window.location.hash);
      void rebuildScene(!state.play);
    },
  });
  syncControls(document, state);

  try {
    const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
    if (!gl) {
      throw new Error("WebGL2 context unavailable");
    }
    const dbg = gl.getExtension?.("WEBGL_debug_renderer_info");
    const renderer = String(
      (dbg && gl.getParameter?.(dbg.UNMASKED_RENDERER_WEBGL)) || gl.getParameter?.(gl.RENDERER) || "",
    );
    backingScale = /swiftshader|llvmpipe|software/i.test(renderer) ? 0.6 : 1;
    const [api, executor] = await Promise.all([
      loadFireflies(
        new URL("../../pkg/simbiguity_fireflies_wasm.wasm", import.meta.url),
        { worker: preferWorker() },
      ),
      WebGL2Executor.create(gl),
    ]);
    await yieldTask();
    firefliesApi = api;
    exec = executor;
    if (document.body?.dataset) {
      document.body.dataset.simThread = api.isWorker ? "worker" : "main";
    }

    bindOrbitZoom(
      canvas,
      () => ({
        orbit: (dYawDeg, dPitchDeg) => {
          const [width, height] = measureCanvas();
          sim?.orbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD, { width, height });
        },
        zoom: (factor) => {
          const [width, height] = measureCanvas();
          sim?.zoom(factor, { width, height });
        },
      }),
      () => { if (!sim?.isWorker) void drawFrame(); },
    );

    if (typeof ResizeObserver !== "undefined") {
      new ResizeObserver(() => {
        const [w, h] = canvasSize(
          canvas.clientWidth || 720,
          canvas.clientHeight || 450,
          backingScale,
        );
        if (sim && (canvas.width !== w || canvas.height !== h)) {
          if (sim.isWorker) {
            void sim.encode(w, h).then(() => drawFrame());
          } else {
            void drawFrame();
          }
        }
      }).observe(canvas);
    }

    await rebuildScene(!state.play);
  } catch (err) {
    showStatus(document, `Failed to load 3D firefly meadow: ${err.message}`, true);
    document.body.dataset.ready = "true";
  }
}

boot();
