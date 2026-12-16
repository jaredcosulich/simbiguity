// Interactive photorealistic 3D Firefly Meadow at Night demo.
// Driven by simbiguity-fireflies-wasm (Mirollo–Strogatz + Ermentrout Swarm,
// Krisciunas–Schaefer moonlight + star dome, 562 nm Gaussian spectrum,
// GrassLayer meadow, HDR bloom, and CIE mesopic night vision) rendered on WebGL2.

import { loadFireflies } from "../../js/engines/fireflies.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawChart } from "./chart-view.js";
import { showStatus, syncControls, wireControls } from "./controls.js";
import { normalizeBridgeSnapshot } from "./meadow-view.js";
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

let firefliesApi = null;
let exec = null;
let sim = null;
let uploadedMeshVersion = -1;
let uploadedTextures = false;
let state = parseHash(window.location.hash);
let rafId = 0;
let lastFrameMs = 0;
let backingScale = 1;
let drawInFlight = false;
let drawQueued = false;

function syncSceneResources() {
  if (!sim || !exec) return;
  const ver = sim.meshVersion();
  if (ver !== uploadedMeshVersion) {
    for (const m of sim.meshes()) {
      exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    }
    uploadedMeshVersion = ver;
  }
  if (!uploadedTextures) {
    for (const t of sim.textures()) {
      exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    }
    uploadedTextures = true;
  }
}

async function drawFrame() {
  if (!sim || !exec) return;
  if (drawInFlight) {
    drawQueued = true;
    return;
  }
  drawInFlight = true;
  try {
    do {
      drawQueued = false;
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
      syncSceneResources();
      const words = sim.frame(w, h);
      await exec.executePaced(words);

      if (!sim) return;
      const raw = sim.readouts();
      const { snap, nightSky } = normalizeBridgeSnapshot(raw);
      drawChart(byId("chart-canvas"), snap, state);
      renderReadouts(document, snap, state, nightSky);
    } while (drawQueued && sim && exec);
  } finally {
    drawInFlight = false;
  }
}

function applyLiveControls() {
  if (!sim) return;
  sim.setControls({
    epsilon: state.epsilon,
    radius: effectiveRadius(state.radius),
    adapt: state.adapt,
    torchOn: state.torch,
    torchPeriod: state.torchPeriod,
    wallOn: state.occluder,
  });
  sim.setEyeLevel(state.eyeLevel);
  const mode = NIGHT_MODES[nightModeFor(state.night)];
  sim.setNight(mode.jd);
}

function updateHash() {
  const next = formatHash(state);
  if (window.location.hash !== next) {
    history.replaceState(null, "", next);
  }
}

function stopLoop() {
  if (rafId) {
    cancelAnimationFrame(rafId);
    rafId = 0;
  }
  lastFrameMs = 0;
}

async function rebuildScene(useFrozenSeek) {
  document.body.dataset.ready = "false";
  stopLoop();
  syncControls(document, state);
  updateHash();
  if (!firefliesApi || !exec) return;

  if (sim) {
    sim.free();
    sim = null;
  }
  uploadedMeshVersion = -1;
  uploadedTextures = false;

  sim = firefliesApi.scene(state.scene, state.seed);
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
  showStatus(document, "");
  document.body.dataset.ready = "true";
  if (state.play) startLoop();
}

function startLoop() {
  stopLoop();
  const tick = async (nowMs) => {
    if (!state.play || !sim) return;
    const dt = lastFrameMs > 0 ? Math.min(0.05, Math.max(0.008, (nowMs - lastFrameMs) / 1000)) : 1 / 60;
    lastFrameMs = nowMs;
    sim.advance(dt);
    state.t = sim.readouts().time;
    await drawFrame();
    if (state.play && sim) {
      rafId = requestAnimationFrame(tick);
    }
  };
  rafId = requestAnimationFrame(tick);
}

function triggerManualTorch() {
  if (!sim) return;
  sim.torchPulse(0.14);
  drawFrame();
  if (!state.play) {
    state.play = true;
    syncControls(document, state);
    updateHash();
    startLoop();
  }
}

function handleCanvasPick(evt) {
  if (!sim) return;
  const canvas = byId("meadow-canvas");
  const rect = canvas.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return;
  const px = ((evt.clientX - rect.left) / rect.width) * canvas.width;
  const py = ((evt.clientY - rect.top) / rect.height) * canvas.height;
  const hit = sim.pickTorch(px, py, canvas.width, canvas.height);
  if (hit) {
    state.torch = true;
    syncControls(document, state);
    updateHash();
    drawFrame();
  } else {
    triggerManualTorch();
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
    rebuildScene(false);
    return;
  }
  startLoop();
}

async function boot() {
  document.body.dataset.ready = "false";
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
      handleCanvasPick(e);
    }
  });

  wireControls(document, window, {
    skipCanvasClick: true,
    onSelectScene: (sceneKey) => {
      state = stateForScene(sceneKey);
      rebuildScene(false);
    },
    onTogglePlay: togglePlay,
    onManualTorch: triggerManualTorch,
    onReset: () => rebuildScene(!state.play),
    onParamChange: (key, value) => {
      state[key] = value;
      syncControls(document, state);
      updateHash();
      if (!sim) return;
      applyLiveControls();
      drawFrame();
    },
    onHashChange: () => {
      state = parseHash(window.location.hash);
      rebuildScene(!state.play);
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
      loadFireflies(new URL("../../pkg/simbiguity_fireflies_wasm.wasm", import.meta.url)),
      WebGL2Executor.create(gl),
    ]);
    await yieldTask();
    firefliesApi = api;
    exec = executor;

    bindOrbitZoom(
      canvas,
      () => ({
        orbit: (dYawDeg, dPitchDeg) => sim?.orbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD),
        zoom: (factor) => sim?.zoom(factor),
      }),
      drawFrame,
    );

    if (typeof ResizeObserver !== "undefined") {
      new ResizeObserver(() => {
        const [w, h] = canvasSize(
          canvas.clientWidth || 720,
          canvas.clientHeight || 450,
          backingScale,
        );
        if (sim && (canvas.width !== w || canvas.height !== h)) drawFrame();
      }).observe(canvas);
    }

    await rebuildScene(!state.play);
  } catch (err) {
    showStatus(document, `Failed to load 3D firefly meadow: ${err.message}`, true);
    document.body.dataset.ready = "true";
  }
}

boot();
