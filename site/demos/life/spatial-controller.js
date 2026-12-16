// spatial-controller.js — interactive playback timer, brush painting, and
// control handler wiring for the Spatial Landscape tab.

import { clientToLandscapeUv } from "./spatial-map.js";
import { hashFromState, SPATIAL_PRESETS } from "./state.js";

/**
 * Creates spatial playback state and `bindControls` handler callbacks for the
 * Spatial Landscape tab.
 * @param {Document} doc
 * @param {{ getState: () => any, getSim: () => any, applyStateToSim: () => void, syncOnly: () => void, draw: () => void, replaceHash: (hash: string) => void, setIntervalFn?: typeof setInterval, clearIntervalFn?: typeof clearInterval }} hooks
 */
export function createSpatialController(doc, hooks) {
  const setIntervalFn = hooks.setIntervalFn || setInterval;
  const clearIntervalFn = hooks.clearIntervalFn || clearInterval;
  let timer = null;

  const stopPlay = () => {
    if (timer !== null) {
      clearIntervalFn(timer);
      timer = null;
    }
    const playBtn = doc.getElementById("spatial-play");
    if (playBtn) {
      playBtn.setAttribute("aria-pressed", "false");
      playBtn.textContent = "Play waves";
    }
  };

  const togglePlay = () => {
    const state = hooks.getState();
    if (state.scene !== "spatial") return;
    if (timer !== null) {
      stopPlay();
      return;
    }
    const playBtn = doc.getElementById("spatial-play");
    if (playBtn) {
      playBtn.setAttribute("aria-pressed", "true");
      playBtn.textContent = "Pause waves";
    }
    timer = setIntervalFn(() => {
      const curState = hooks.getState();
      const sim = hooks.getSim();
      if (!sim || curState.scene !== "spatial") {
        stopPlay();
        return;
      }
      sim.step(0.35);
      hooks.draw();
    }, 65);
  };

  const handlers = {
    onSpatialPreset: (key) => {
      stopPlay();
      const state = hooks.getState();
      const preset = SPATIAL_PRESETS[key] || SPATIAL_PRESETS.invasion;
      state.spatialPreset = key;
      state.diffusion = preset.diffusion;
      state.advection = preset.advection;
      state.stochastic = preset.stochastic;
      state.spatialTool = preset.tool;
      hooks.replaceHash(hashFromState(state));
      hooks.applyStateToSim();
    },
    onSpatialTool: (tool) => {
      const state = hooks.getState();
      state.spatialTool = tool;
      hooks.syncOnly();
    },
    onSpatialDiffusion: (d) => {
      stopPlay();
      hooks.getState().diffusion = d;
      hooks.applyStateToSim();
    },
    onSpatialAdvection: (adv) => {
      stopPlay();
      hooks.getState().advection = adv;
      hooks.applyStateToSim();
    },
    onSpatialStochastic: () => {
      stopPlay();
      const state = hooks.getState();
      state.stochastic = !state.stochastic;
      hooks.replaceHash(hashFromState(state));
      hooks.applyStateToSim();
    },
    onSpatialStep: () => {
      const sim = hooks.getSim();
      if (!sim || hooks.getState().scene !== "spatial") return;
      sim.step(0.6);
      hooks.draw();
    },
    onSpatialReset: () => {
      stopPlay();
      hooks.applyStateToSim();
    },
    onSpatialTogglePlay: togglePlay,
  };

  return { stopPlay, togglePlay, handlers };
}

/**
 * Binds pointerdown/pointermove/pointerup painting on the 2D landscape canvas
 * so clicks and drags release rabbits/foxes or paint/erase refuges.
 * @param {HTMLCanvasElement | null} canvas
 * @param {{ getState: () => any, getSim: () => any, draw: () => void }} hooks
 */
export function bindSpatialCanvasBrush(canvas, hooks) {
  if (!canvas) return;
  let painting = false;
  const applyBrush = (e) => {
    const sim = hooks.getSim();
    const state = hooks.getState();
    if (!sim || state.scene !== "spatial") return;
    const uv = clientToLandscapeUv(e.clientX, e.clientY, canvas.getBoundingClientRect());
    if (!uv) return;
    sim.spatialAction(state.spatialTool, uv.u, uv.v, 0.1);
    hooks.draw();
  };
  canvas.addEventListener("pointerdown", (e) => {
    painting = true;
    canvas.setPointerCapture?.(e.pointerId);
    applyBrush(e);
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!painting) return;
    applyBrush(e);
  });
  const stopPaint = () => {
    painting = false;
  };
  canvas.addEventListener("pointerup", stopPaint);
  canvas.addEventListener("pointercancel", stopPaint);
}
