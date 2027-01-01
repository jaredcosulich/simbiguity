// paddock-controller.js — WebGL2 3D paddock viewport lifecycle, mesh/texture upload,
// orbit/zoom binding, soft-change stepping, and paced frame execution for horse/human/dog.

import { FramePacer, publishPacerProbe } from "../../js/frame-pacer.js";
import { PaddockScene } from "../../js/engines/locomotion.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { isSoftwareExecutor, pickExecutor } from "../../js/renderer-select.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawFootfallChart } from "./footfall-view.js";
import {
  applyWorkerPaddockSoftChange,
  rebuildWorkerPaddock,
  startWorkerPaddockLoop,
  stepWorkerPaddock,
} from "./paddock-worker.js";
import { syncPaddockHud } from "./scene-view.js";

const DEG_TO_RAD = Math.PI / 180;
const defaultYieldTask = () => new Promise((r) => setTimeout(r, 0));

/** Panel slugs rendered by the 3D WebGL2 paddock viewport. */
export const PADDOCK_PANELS = new Set(["horse", "human", "dog"]);

/**
 * Resolves the backing-store pixel scale, dropping to 0.6 on software renderers
 * (SwiftShader/llvmpipe/WebGPU fallback adapters) to keep frame pacing smooth.
 */
export function resolveBackingScale(exec, dpr = 1) {
  return isSoftwareExecutor(exec) ? 0.6 : Math.min(dpr || 1, 2);
}

/**
 * Uploads any pending textures and rebuilt dynamic terrain meshes for `sim` into `entry.exec`.
 */
export function syncSceneResources(entry, sim) {
  if (sim?.isWorker) {
    sim.flushGpuAssets(entry.exec);
    return;
  }
  if (!entry.texturesUploaded) {
    for (const t of sim.textures()) {
      entry.exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    }
    entry.texturesUploaded = true;
  }
  const ver = sim.meshVersion();
  if (ver !== entry.uploadedMeshVersion) {
    for (const m of sim.meshes()) {
      entry.exec.uploadMesh(m.id, m.vertices, m.indices, m.surface, null, m.skin ?? null);
    }
    entry.uploadedMeshVersion = ver;
  }
}

async function initPanelExecutor(panel, deps, getActive, onOrbitRedraw) {
  const canvas = deps.doc.getElementById(`${panel}-scene`);
  if (!canvas) return null;
  let exec;
  try {
    exec = await deps.createExecutor(canvas);
  } catch (err) {
    if (/WebGL2 is not available/i.test(String(err?.message ?? err))) {
      throw new Error("WebGPU or WebGL2 is required for the 3D paddock viewport.");
    }
    throw err;
  }
  if (!exec) throw new Error("WebGPU or WebGL2 is required for the 3D paddock viewport.");
  const backingScale = resolveBackingScale(exec, deps.win?.devicePixelRatio || 1);
  await deps.yieldTask();
  const entry = {
    canvas,
    gl: exec.gl ?? null,
    exec,
    backingScale,
    uploadedMeshVersion: -1,
    texturesUploaded: false,
  };
  deps.bindOrbit(
    canvas,
    () => ({
      orbit: (dYawDeg, dPitchDeg) => {
        const cur = getActive();
        if (cur.sim && cur.panel === panel) {
          const [width, height] = canvasSize(canvas.clientWidth || 960, canvas.clientHeight || 410, backingScale);
          cur.sim.orbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD, { width, height });
        }
      },
      zoom: (factor) => {
        const cur = getActive();
        if (cur.sim && cur.panel === panel) {
          const [width, height] = canvasSize(canvas.clientWidth || 960, canvas.clientHeight || 410, backingScale);
          cur.sim.zoom(factor, { width, height });
        }
      },
    }),
    () => {
      const cur = getActive();
      if (!cur.sim?.isWorker) onOrbitRedraw();
    },
  );
  return entry;
}

function syncPaddockReadouts(panel, snap, deps) {
  if (!snap) return;
  deps.syncHud(panel, snap, deps.doc);
  const chartCanvas = deps.doc.getElementById(`${panel}-chart`);
  if (chartCanvas) deps.drawFootfall(chartCanvas, snap);
  deps.onReadouts(panel, snap);
  if (deps.doc.body?.dataset) deps.doc.body.dataset.ready = "true";
}

async function executePaddockFrame(entry, sim, panel, deps, isStillActive, overrideCmds = null, overrideSnap = null) {
  syncSceneResources(entry, sim);
  const { canvas, exec, backingScale } = entry;
  const [w, h] = canvasSize(canvas.clientWidth || 960, canvas.clientHeight || 410, backingScale);
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  let words = overrideCmds;
  if (!words) {
    if (sim.isWorker) {
      words = sim.frame();
      if (!words || words.length === 0) {
        await sim.encode(w, h);
        syncSceneResources(entry, sim);
        words = sim.frame();
      }
    } else {
      words = sim.frame(w, h);
    }
  }
  if (words && words.length > 0) await exec.executePaced(words);
  if (!isStillActive(sim)) return;
  const snap = overrideSnap ?? sim.readouts();
  syncPaddockReadouts(panel, snap, deps);
}

async function buildMainThreadPaddock(sceneFactory, api, panel, state, warmup, yieldTask) {
  const sim = sceneFactory(api.bridge.exports, { species: panel, terrain: state.terrain, seed: state.seed });
  sim.setSpeed(state.speed);
  sim.setGaitOverride(state.gait);
  sim.setFollow(state.follow !== false);
  sim.setCameraPreset(state.cam ?? "side");
  if (warmup > 0) sim.advance(warmup);
  await yieldTask();
  return sim;
}

function applyMainThreadSoftChange(active, state, opts, playing, drawActive) {
  active.setSpeed(state.speed);
  active.setGaitOverride(state.gait);
  if (opts.terrainChanged) active.setTerrain(state.terrain);
  if (opts.followChanged) active.setFollow(state.follow !== false);
  if (opts.camChanged) active.setCameraPreset(state.cam ?? "side");
  if (!playing) {
    if (!opts.camChanged && !opts.followChanged) active.advance(0.9);
    drawActive();
  }
}

/**
 * Creates the stateful 3D paddock controller coordinating WebGL2 executors,
 * `PaddockScene` handles, HUD/footfall synchronization, and live animation.
 */
export function createPaddockController({
  doc = typeof document !== "undefined" ? document : null,
  win = typeof window !== "undefined" ? window : null,
  createExecutor = (canvas) => pickExecutor(canvas, { webglAttributes: { antialias: false, preserveDrawingBuffer: true } }),
  createScene = null,
  bindOrbit = bindOrbitZoom,
  drawFootfall = drawFootfallChart,
  syncHud = syncPaddockHud,
  onReadouts = () => {},
  yieldTask = defaultYieldTask,
} = {}) {
  const sceneFactory = createScene ?? ((exports, opts) => new PaddockScene(exports, opts));
  const deps = { doc, win, createExecutor, createScene: sceneFactory, bindOrbit, drawFootfall, syncHud, onReadouts, yieldTask };
  const executors = new Map();
  const pacer = new FramePacer();
  if (win) publishPacerProbe(pacer, win);

  let active = null;
  let activePanel = null;
  let drawInFlight = false;
  let drawQueued = false;
  let unsubWorkerState = null;
  let workerLoop = null;
  let workerPlaying = false;

  const stopWorkerLive = () => {
    workerPlaying = false;
    if (workerLoop) { workerLoop.stop(); workerLoop = null; }
    if (active?.isWorker) void active.stopLoop().catch(() => {});
  };

  const dispose = () => {
    stopWorkerLive();
    if (unsubWorkerState) { unsubWorkerState(); unsubWorkerState = null; }
    if (active) { active.free(); active = null; activePanel = null; }
  };

  async function drawActive(overrideCmds = null, overrideSnap = null) {
    if (!active || !activePanel) return;
    if (drawInFlight) { drawQueued = true; return; }
    drawInFlight = true;
    try {
      do {
        drawQueued = false;
        const sim = active;
        const panel = activePanel;
        const entry = panel ? executors.get(panel) : null;
        if (!sim || !entry) return;
        await executePaddockFrame(entry, sim, panel, deps, (s) => active === s, overrideCmds, overrideSnap);
        overrideCmds = null;
        overrideSnap = null;
      } while (drawQueued);
    } finally {
      drawInFlight = false;
    }
  }

  async function rebuild(api, state) {
    if (!api || !PADDOCK_PANELS.has(state.panel)) return;
    const panel = state.panel;
    let entry = executors.get(panel);
    if (!entry) {
      entry = await initPanelExecutor(panel, deps, () => ({ sim: active, panel: activePanel }), () => drawActive());
      if (!entry) return;
      executors.set(panel, entry);
    }
    dispose();
    entry.uploadedMeshVersion = -1;
    entry.texturesUploaded = false;
    const warmup = state.t !== null ? state.t : 2.6;
    if (api.isWorker && !createScene && typeof api.paddock === "function") {
      const built = await rebuildWorkerPaddock({
        api, entry, panel, state, warmup,
        onPassiveState: (item) => {
          if (!workerPlaying && item?.commands?.length) void drawActive(item.commands, item.readouts);
        },
      });
      active = built.sim;
      activePanel = panel;
      unsubWorkerState = built.unsub;
      await drawActive(built.snap.commands, built.snap.readouts);
      return;
    }
    active = await buildMainThreadPaddock(sceneFactory, api, panel, state, warmup, yieldTask);
    activePanel = panel;
    await drawActive();
  }

  function applySoftChange(state, opts = {}, playing = false) {
    if (!PADDOCK_PANELS.has(state.panel) || !active || activePanel !== state.panel) return false;
    if (active.isWorker) {
      applyWorkerPaddockSoftChange({ active, entry: executors.get(activePanel), state, opts, playing, drawActive });
      return true;
    }
    applyMainThreadSoftChange(active, state, opts, playing, drawActive);
    return true;
  }

  function startWorkerLive(state) {
    if (!active?.isWorker || !activePanel) return false;
    stopWorkerLive();
    const entry = executors.get(activePanel);
    if (!entry) return false;
    workerPlaying = true;
    workerLoop = startWorkerPaddockLoop({
      active, activePanel, entry, state, pacer,
      syncResources: syncSceneResources,
      syncReadouts: (panel, snap) => syncPaddockReadouts(panel, snap, deps),
      isPlaying: () => workerPlaying,
      isDrawInFlight: () => drawInFlight,
      setDrawInFlight: (v) => { drawInFlight = v; },
    });
    return true;
  }

  async function stepLive(state, elapsedSec) {
    if (!active) return;
    if (active.isWorker) {
      await stepWorkerPaddock({ active, entry: executors.get(activePanel), state, elapsedSec, drawActive });
      return;
    }
    active.setSpeed(state.speed);
    active.setGaitOverride(state.gait);
    active.advance(elapsedSec * (state.slowmo ? 0.25 : 1.0));
    await drawActive();
  }

  return {
    isActiveFor: (panel) => Boolean(active && activePanel === panel),
    hasActive: () => Boolean(active),
    isWorkerActive: () => Boolean(active?.isWorker),
    dispose, rebuild, drawActive, applySoftChange, stepLive, startWorkerLive, stopWorkerLive,
  };
}
