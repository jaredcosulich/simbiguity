import { formatControlLabels } from "./readouts.js";
import { parseHash } from "./state.js";

export function basinCaptionFor(basin) {
  return basin === "creek"
    ? "Sunlit pebble creek · 3D river cobbles · Beer–Lambert turquoise tint"
    : "Sunlit ceramic pool · Fresnel water · HDR spectral caustics";
}

export function presetRippleSources(poolSpan) {
  return [
    [poolSpan * 0.16, poolSpan * 0.22, 1.2, 0.011],
    [poolSpan * 0.84, poolSpan * 0.24, 1.08, 0.01],
    [poolSpan * 0.22, poolSpan * 0.84, 1.32, 0.01],
    [poolSpan * 0.82, poolSpan * 0.78, 0.96, 0.011],
    [poolSpan * 0.5, poolSpan * 0.14, 1.44, 0.009],
    [poolSpan * 0.14, poolSpan * 0.54, 1.14, 0.009],
  ];
}

export function resolvePokeTransition(state) {
  if (state.preset === "lens" || state.preset === "still") {
    return { ...state, preset: "drop", playing: true };
  }
  return state;
}

export function mergeHashState(state, hashStr) {
  const init = parseHash(hashStr);
  const nextState = {
    ...state,
    basin: init.basin,
    depth: init.depth,
    sunAltDeg: init.sun,
    sunAzDeg: init.az,
    dispersion: init.dispersion,
    lensRadius: init.radius,
    mode: init.mode,
    yaw: init.yaw,
    pitch: init.pitch,
    dist: init.dist,
    lens: init.lens ?? null,
  };
  return { nextState, init };
}

export function syncControlsDom(dom, state, firstFrameDrawn) {
  const labels = formatControlLabels(state);
  dom.sliderDepth.value = state.depth.toFixed(2);
  dom.valDepth.textContent = labels.depth;
  dom.sliderSun.value = String(Math.round(state.sunAltDeg));
  dom.valSun.textContent = labels.sun;
  dom.sliderDispersion.value = state.dispersion.toFixed(1);
  dom.valDispersion.textContent = labels.dispersion;
  dom.sliderRadius.value = state.lensRadius.toFixed(2);
  dom.valRadius.textContent = labels.radius;
  dom.rowRadius.hidden = !labels.showRadius;
  for (const btn of dom.basinButtons) {
    btn.setAttribute("aria-selected", String(btn.dataset.basin === state.basin));
  }
  for (const btn of dom.presetButtons) {
    btn.setAttribute("aria-selected", String(btn.dataset.preset === state.preset));
  }
  for (const btn of dom.modeButtons) {
    btn.setAttribute("aria-selected", String(btn.dataset.mode === state.mode));
  }
  dom.viewCanvas.classList.toggle("orbit-cursor", state.mode === "orbit");
  dom.basinCaption.textContent = basinCaptionFor(state.basin);
  dom.modeHint.textContent = labels.modeHint;
  dom.summaryBar.textContent = firstFrameDrawn ? labels.summary : "Loading…";
  dom.btnPlay.textContent = labels.playLabel;
  dom.btnPlay.disabled = labels.playDisabled;
}

export function bindControlEvents(dom, handlers) {
  for (const btn of dom.basinButtons) {
    btn.addEventListener("click", () => handlers.onBasin(btn.dataset.basin));
  }
  for (const btn of dom.modeButtons) {
    btn.addEventListener("click", () => handlers.onMode(btn.dataset.mode));
  }
  for (const btn of dom.presetButtons) {
    btn.addEventListener("click", () => handlers.onPreset(btn.dataset.preset));
  }
  dom.sliderDepth.addEventListener("input", () => {
    handlers.onDepth(parseFloat(dom.sliderDepth.value));
  });
  dom.sliderSun.addEventListener("input", () => {
    handlers.onSun(parseFloat(dom.sliderSun.value));
  });
  dom.sliderDispersion.addEventListener("input", () => {
    handlers.onDispersion(parseFloat(dom.sliderDispersion.value));
  });
  dom.sliderRadius.addEventListener("input", () => {
    handlers.onRadius(parseFloat(dom.sliderRadius.value));
  });
  dom.btnDrop.addEventListener("click", () => handlers.onDrop());
  dom.btnPlay.addEventListener("click", () => handlers.onTogglePlay());
  dom.btnReset.addEventListener("click", () => handlers.onResetView());
}
