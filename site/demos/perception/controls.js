// Tab visibility and DOM event wiring for the Perception demo.

import { canvasToCortex } from "./canvas.js";
import { GRID_RADIUS_DEG, PRESETS, defaultState, parseHash } from "./state.js";
import { handlePatchChoice, renderUserPatches } from "./staircase-view.js";
import { handleLampTap, startUserRtTrial, updateUserRtReadout } from "./reaction-view.js";

const byId = (id) => document.getElementById(id);

/** Updates active tab ARIA states, visible view container and preset summary copy. */
export function syncTabsAndVisibility(state) {
  const tabs = document.querySelectorAll('.tabs button[role="tab"]');
  for (const btn of tabs) {
    const active = btn.dataset.preset === state.preset;
    btn.setAttribute("aria-selected", active ? "true" : "false");
  }
  byId("view-detection").hidden = state.view !== "detection";
  byId("view-staircase").hidden = state.view !== "staircase";
  byId("view-reaction").hidden = state.view !== "reaction";
  byId("view-retinotopy").hidden = state.view !== "retinotopy";

  const preset = PRESETS[state.preset];
  byId("preset-summary").textContent = preset ? preset.summary : "";
}

function wireSdtControls(ctx) {
  byId("sdt-dprime").addEventListener("input", (e) => {
    ctx.getState().dPrime = Number(e.target.value);
    ctx.render();
  });
  byId("sdt-crit-a").addEventListener("input", (e) => {
    ctx.getState().criterionA = Number(e.target.value);
    ctx.render();
  });
  byId("sdt-crit-b").addEventListener("input", (e) => {
    ctx.getState().criterionB = Number(e.target.value);
    ctx.render();
  });
}

function wireStaircaseControls(ctx) {
  byId("staircase-reseed").addEventListener("click", () => {
    const s = ctx.getState();
    s.seed = (s.seed + 17) % 9973;
    ctx.render();
  });
  byId("patch-left").addEventListener("click", () => {
    const api = ctx.getApi();
    if (api) handlePatchChoice(api, ctx.userStaircase, "left");
  });
  byId("patch-right").addEventListener("click", () => {
    const api = ctx.getApi();
    if (api) handlePatchChoice(api, ctx.userStaircase, "right");
  });
  byId("patch-reset").addEventListener("click", () => {
    ctx.userStaircase.responses = [];
    ctx.userStaircase.seed += 1;
    const api = ctx.getApi();
    if (api) renderUserPatches(api, ctx.userStaircase);
  });
}

function wireReactionControls(ctx) {
  byId("rt-reseed").addEventListener("click", () => {
    const s = ctx.getState();
    s.seed = (s.seed + 13) % 9973;
    ctx.render();
  });
  byId("rt-try-simple").addEventListener("click", () => startUserRtTrial(ctx.userRt, "simple"));
  byId("rt-try-choice").addEventListener("click", () => startUserRtTrial(ctx.userRt, "choice"));
  byId("rt-try-clear").addEventListener("click", () => {
    ctx.userRt.simpleSamples = [];
    ctx.userRt.choiceSamples = [];
    updateUserRtReadout(ctx.getApi(), ctx.userRt);
  });
  byId("rt-lamp-left").addEventListener("click", () => handleLampTap(ctx.getApi(), ctx.userRt, "left"));
  byId("rt-lamp-right").addEventListener("click", () => handleLampTap(ctx.getApi(), ctx.userRt, "right"));
}

function wireRetinotopyControls(ctx) {
  const inter = ctx.retinotopy;
  byId("ret-radius").addEventListener("input", (e) => {
    ctx.getState().lesionRadius = Number(e.target.value);
    ctx.render();
  });
  byId("ret-mode-single").addEventListener("click", () => {
    const s = ctx.getState();
    s.lesionMode = "single";
    s.preset = "occipital-pole";
    inter.inverseCandidates = [];
    ctx.render();
  });
  byId("ret-mode-compare").addEventListener("click", () => {
    ctx.setState(defaultState("two-lesions"));
    inter.inverseCandidates = [];
    ctx.render();
  });
  byId("ret-mode-draw").addEventListener("click", () => {
    ctx.getState().lesionMode = "draw";
    inter.drawnBlindPoints = [];
    inter.inverseCandidates = [];
    ctx.render();
  });
  byId("ret-toggle-eye").addEventListener("click", () => {
    const s = ctx.getState();
    s.monocularEye =
      s.monocularEye === "none" ? "right" : s.monocularEye === "right" ? "left" : "none";
    ctx.render();
  });

  wireRetinotopyPointerEvents(ctx);
}

function wireRetinotopyPointerEvents(ctx) {
  const inter = ctx.retinotopy;
  const cortexCanvas = byId("cortex-canvas");
  const moveLesion = (evt) => {
    const rect = cortexCanvas.getBoundingClientRect();
    const { u, v } = canvasToCortex(evt.clientX - rect.left, evt.clientY - rect.top, rect.width, rect.height);
    const s = ctx.getState();
    s.lesionU = Math.max(0, Math.min(62, u));
    s.lesionV = Math.max(-32, Math.min(32, v));
    ctx.render();
  };
  cortexCanvas.addEventListener("pointerdown", (e) => {
    inter.isDraggingCortex = true;
    moveLesion(e);
  });
  window.addEventListener("pointermove", (e) => {
    if (inter.isDraggingCortex) moveLesion(e);
  });
  window.addEventListener("pointerup", () => {
    inter.isDraggingCortex = false;
    inter.isDrawingVisual = false;
  });

  const visualCanvas = byId("visual-canvas");
  const addVisualPoint = (evt) => {
    const s = ctx.getState();
    const api = ctx.getApi();
    if (s.lesionMode !== "draw" || !api) return;
    const rect = visualCanvas.getBoundingClientRect();
    const radiusPx = Math.min(rect.width, rect.height) * 0.43;
    const degPerPx = GRID_RADIUS_DEG / radiusPx;
    const x = (evt.clientX - rect.left - rect.width * 0.5) * degPerPx;
    const y = -(evt.clientY - rect.top - rect.height * 0.5) * degPerPx;
    if (x * x + y * y > GRID_RADIUS_DEG * GRID_RADIUS_DEG) return;
    inter.drawnBlindPoints.push({ x, y });
    if (inter.drawnBlindPoints.length >= 3) {
      const cands = api.retinotopyInverse(inter.drawnBlindPoints, {
        monocularEye: s.monocularEye,
        gridRadiusDeg: GRID_RADIUS_DEG,
        gridStepDeg: 1.0,
      });
      if (cands.length > 0) {
        inter.inverseCandidates = cands;
        s.hemisphere = cands[0].hemisphere;
        s.lesionU = cands[0].uMm;
        s.lesionV = cands[0].vMm;
        s.lesionRadius = Math.max(3, Math.min(14, cands[0].radiusMm));
      }
    }
    ctx.render();
  };
  visualCanvas.addEventListener("pointerdown", (e) => {
    if (ctx.getState().lesionMode !== "draw") return;
    inter.isDrawingVisual = true;
    inter.drawnBlindPoints = [];
    inter.inverseCandidates = [];
    addVisualPoint(e);
  });
  visualCanvas.addEventListener("pointermove", (e) => {
    if (inter.isDrawingVisual) addVisualPoint(e);
  });
}

/** Attaches tab, slider, button, pointer, hashchange and resize listeners. */
export function wireControls(ctx) {
  document.querySelectorAll('.tabs button[role="tab"]').forEach((btn) => {
    btn.addEventListener("click", () => {
      ctx.setState(defaultState(btn.dataset.preset));
      ctx.retinotopy.inverseCandidates = [];
      ctx.retinotopy.drawnBlindPoints = [];
      ctx.render();
    });
  });

  wireSdtControls(ctx);
  wireStaircaseControls(ctx);
  wireReactionControls(ctx);
  wireRetinotopyControls(ctx);

  window.addEventListener("hashchange", () => {
    ctx.setState(parseHash(window.location.hash));
    ctx.render();
  });
  window.addEventListener("resize", () => ctx.render());
}
