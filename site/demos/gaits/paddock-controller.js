// paddock-controller.js — WebGL2 3D paddock viewport lifecycle, mesh/texture upload,
// orbit/zoom binding, soft-change stepping, and paced frame execution for horse/human/dog.

import { PaddockScene } from "../../js/gaits-bridge.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawFootfallChart } from "./footfall-view.js";
import { syncPaddockHud } from "./scene-view.js";

const DEG_TO_RAD = Math.PI / 180;
const defaultYieldTask = () => new Promise((r) => setTimeout(r, 0));

/** Panel slugs rendered by the 3D WebGL2 paddock viewport. */
export const PADDOCK_PANELS = new Set(["horse", "human", "dog"]);

/**
 * Resolves the backing-store pixel scale, dropping to 0.6 on software renderers
 * (SwiftShader/llvmpipe) to keep frame pacing smooth under headless Chrome.
 */
export function resolveBackingScale(gl, dpr = 1) {
  const dbg = gl.getExtension?.("WEBGL_debug_renderer_info");
  const renderer = String(
    (dbg && gl.getParameter?.(dbg.UNMASKED_RENDERER_WEBGL)) || gl.getParameter?.(gl.RENDERER) || "",
  );
  return /swiftshader|llvmpipe|software/i.test(renderer) ? 0.6 : Math.min(dpr || 1, 2);
}

/**
 * Uploads any pending textures and rebuilt dynamic terrain meshes for `sim` into `entry.exec`.
 */
export function syncSceneResources(entry, sim) {
  if (!entry.texturesUploaded) {
    for (const t of sim.textures()) {
      entry.exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    }
    entry.texturesUploaded = true;
  }
  const ver = sim.meshVersion();
  if (ver !== entry.uploadedMeshVersion) {
    for (const m of sim.meshes()) {
      entry.exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    }
    entry.uploadedMeshVersion = ver;
  }
}

async function initPanelExecutor(panel, deps, getActive, onOrbitRedraw) {
  const canvas = deps.doc.getElementById(`${panel}-scene`);
  if (!canvas) return null;
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  if (!gl) throw new Error("WebGL2 is required for the 3D paddock viewport.");
  const backingScale = resolveBackingScale(gl, deps.win?.devicePixelRatio || 1);
  const exec = await deps.createExecutor(gl);
  await deps.yieldTask();
  const entry = {
    canvas,
    gl,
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
          cur.sim.orbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD);
        }
      },
      zoom: (factor) => {
        const cur = getActive();
        if (cur.sim && cur.panel === panel) cur.sim.zoom(factor);
      },
    }),
    onOrbitRedraw,
  );
  return entry;
}

async function executePaddockFrame(entry, sim, panel, deps, isStillActive) {
  syncSceneResources(entry, sim);
  const { canvas, exec, backingScale } = entry;
  const [w, h] = canvasSize(canvas.clientWidth || 960, canvas.clientHeight || 410, backingScale);
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  const words = sim.frame(w, h);
  await exec.executePaced(words);
  if (!isStillActive(sim)) return;
  const snap = sim.readouts();
  deps.syncHud(panel, snap, deps.doc);
  const chartCanvas = deps.doc.getElementById(`${panel}-chart`);
  if (chartCanvas) deps.drawFootfall(chartCanvas, snap);
  deps.onReadouts(panel, snap);
  if (deps.doc.body?.dataset) deps.doc.body.dataset.ready = "true";
}

/**
 * Creates the stateful 3D paddock controller coordinating WebGL2 executors,
 * `PaddockScene` handles, HUD/footfall synchronization, and live animation.
 */
export function createPaddockController({
  doc = typeof document !== "undefined" ? document : null,
  win = typeof window !== "undefined" ? window : null,
  createExecutor = (gl) => WebGL2Executor.create(gl),
  createScene = (exports, opts) => new PaddockScene(exports, opts),
  bindOrbit = bindOrbitZoom,
  drawFootfall = drawFootfallChart,
  syncHud = syncPaddockHud,
  onReadouts = () => {},
  yieldTask = defaultYieldTask,
} = {}) {
  const deps = { doc, win, createExecutor, createScene, bindOrbit, drawFootfall, syncHud, onReadouts, yieldTask };
  const executors = new Map();
  let active = null;
  let activePanel = null;
  let drawInFlight = false;
  let drawQueued = false;

  const dispose = () => {
    if (active) {
      active.free();
      active = null;
      activePanel = null;
    }
  };

  async function drawActive() {
    if (!active || !activePanel) return;
    if (drawInFlight) {
      drawQueued = true;
      return;
    }
    drawInFlight = true;
    try {
      do {
        drawQueued = false;
        const sim = active;
        const panel = activePanel;
        const entry = panel ? executors.get(panel) : null;
        if (!sim || !entry) return;
        await executePaddockFrame(entry, sim, panel, deps, (s) => active === s);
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

    const sim = createScene(api.bridge.exports, {
      species: panel,
      terrain: state.terrain,
      seed: state.seed,
    });
    sim.setSpeed(state.speed);
    sim.setGaitOverride(state.gait);
    sim.setFollow(state.follow !== false);
    sim.setCameraPreset(state.cam ?? "side");
    const warmup = state.t !== null ? state.t : 2.6;
    if (warmup > 0) sim.advance(warmup);
    await yieldTask();

    active = sim;
    activePanel = panel;
    await drawActive();
  }

  function applySoftChange(state, opts = {}, playing = false) {
    if (!PADDOCK_PANELS.has(state.panel) || !active || activePanel !== state.panel) return false;
    active.setSpeed(state.speed);
    active.setGaitOverride(state.gait);
    if (opts.terrainChanged) active.setTerrain(state.terrain);
    if (opts.followChanged) active.setFollow(state.follow !== false);
    if (opts.camChanged) active.setCameraPreset(state.cam ?? "side");
    if (!playing) {
      if (!opts.camChanged && !opts.followChanged) active.advance(0.9);
      drawActive();
    }
    return true;
  }

  async function stepLive(state, elapsedSec) {
    if (!active) return;
    const scale = state.slowmo ? 0.25 : 1.0;
    active.setSpeed(state.speed);
    active.setGaitOverride(state.gait);
    active.advance(elapsedSec * scale);
    await drawActive();
  }

  return {
    isActiveFor: (panel) => Boolean(active && activePanel === panel),
    hasActive: () => Boolean(active),
    dispose,
    rebuild,
    drawActive,
    applySoftChange,
    stepLive,
  };
}
