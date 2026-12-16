// controls.js — DOM control synchronization and event wiring for site/demos/gaits/.

import {
  DOG_PRESETS,
  FLY_PRESETS,
  HORSE_PRESETS,
  HUMAN_PRESETS,
  SWIM_PRESETS,
  defaultStateForPanel,
  parseHash,
} from "./state.js";

function syncPaddockControls(prefix, state) {
  const sl = document.getElementById(`${prefix}-speed`);
  const vl = document.getElementById(`${prefix}-speed-val`);
  if (sl) sl.value = String(state.speed);
  if (vl) vl.textContent = `${Number(state.speed).toFixed(2)} m/s`;

  const bumpy = document.getElementById(`${prefix}-bumpy`);
  if (bumpy) bumpy.checked = state.terrain === "bumpy";

  const slowmo = document.getElementById(`${prefix}-slowmo`);
  if (slowmo) slowmo.checked = Boolean(state.slowmo);

  const follow = document.getElementById(`${prefix}-follow`);
  if (follow) follow.checked = state.follow !== false;

  const activeCam = state.cam ?? "side";
  document
    .querySelectorAll(`[data-panel="${prefix}"] [data-cam-preset]`)
    .forEach((btn) => {
      btn.setAttribute("aria-pressed", String(btn.dataset.camPreset === activeCam));
    });
}

/** Synchronises tab selection, panel visibility, and active slider/select values from state. */
export function syncTabsAndControls(state, tabButtons, sections) {
  tabButtons.forEach((btn) => {
    btn.setAttribute("aria-selected", String(btn.dataset.panel === state.panel));
  });
  sections.forEach((sec) => {
    sec.hidden = sec.dataset.panel !== state.panel;
  });

  if (state.panel === "horse") {
    syncPaddockControls("horse", state);
    const gSel = document.getElementById("horse-gait");
    if (gSel) gSel.value = state.gait;
  } else if (state.panel === "human") {
    syncPaddockControls("human", state);
  } else if (state.panel === "dog") {
    syncPaddockControls("dog", state);
  } else if (state.panel === "swim") {
    const fSl = document.getElementById("swim-freq");
    const fVl = document.getElementById("swim-freq-val");
    if (fSl) fSl.value = String(state.freq ?? 4.0);
    if (fVl) fVl.textContent = `${Number(state.freq ?? 4.0).toFixed(1)} Hz`;
    const aSl = document.getElementById("swim-amp");
    const aVl = document.getElementById("swim-amp-val");
    if (aSl) aSl.value = String(state.amp ?? 0.06);
    if (aVl) aVl.textContent = `${(Number(state.amp ?? 0.06) * 100).toFixed(1)} cm`;
  } else if (state.panel === "fly") {
    const spSel = document.getElementById("fly-species");
    if (spSel) spSel.value = state.species ?? "pigeon";
    const sSl = document.getElementById("fly-speed");
    const sVl = document.getElementById("fly-speed-val");
    if (sSl) sSl.value = String(state.speed ?? 13.5);
    if (sVl) sVl.textContent = `${Number(state.speed ?? 13.5).toFixed(1)} m/s`;
    const tSl = document.getElementById("fly-throttle");
    const tVl = document.getElementById("fly-throttle-val");
    if (tSl) tSl.value = String(state.throttle ?? 1.0);
    if (tVl) tVl.textContent = Number(state.throttle ?? 1.0).toFixed(2);
  }
}

function wireTerrestrialControls(ctx) {
  document.querySelectorAll("[data-horse-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const p = HORSE_PRESETS[btn.dataset.horsePreset];
      if (!p) return;
      const state = ctx.getState();
      state.speed = p.speed;
      state.gait = p.gait;
      state.slowmo = Boolean(p.slowmo);
      state.cam = p.cam ?? "side";
      state.preset = btn.dataset.horsePreset;
      ctx.onSoftChange();
    });
  });

  document.querySelectorAll("[data-human-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const p = HUMAN_PRESETS[btn.dataset.humanPreset];
      if (!p) return;
      const state = ctx.getState();
      state.speed = p.speed;
      state.gait = p.gait;
      state.preset = btn.dataset.humanPreset;
      ctx.onSoftChange();
    });
  });

  document.querySelectorAll("[data-dog-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const p = DOG_PRESETS[btn.dataset.dogPreset];
      if (!p) return;
      const state = ctx.getState();
      state.speed = p.speed;
      state.terrain = p.terrain;
      state.gait = p.gait;
      state.preset = btn.dataset.dogPreset;
      ctx.onHardChange();
    });
  });

  for (const prefix of ["horse", "human", "dog"]) {
    const sl = document.getElementById(`${prefix}-speed`);
    sl?.addEventListener("input", () => {
      const state = ctx.getState();
      state.speed = Number(sl.value);
      state.preset = "custom";
      ctx.onSoftChange();
    });

    const bumpy = document.getElementById(`${prefix}-bumpy`);
    bumpy?.addEventListener("change", () => {
      ctx.getState().terrain = bumpy.checked ? "bumpy" : "flat";
      ctx.onSoftChange({ terrainChanged: true });
    });

    const slowmo = document.getElementById(`${prefix}-slowmo`);
    slowmo?.addEventListener("change", () => {
      ctx.getState().slowmo = slowmo.checked;
      ctx.onSoftChange();
    });

    const follow = document.getElementById(`${prefix}-follow`);
    follow?.addEventListener("change", () => {
      ctx.getState().follow = follow.checked;
      ctx.onSoftChange({ followChanged: true });
    });
  }

  document.querySelectorAll("[data-cam-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const state = ctx.getState();
      state.cam = btn.dataset.camPreset ?? "side";
      ctx.onSoftChange({ camChanged: true });
    });
  });

  const horseGait = document.getElementById("horse-gait");
  horseGait?.addEventListener("change", () => {
    ctx.getState().gait = horseGait.value;
    ctx.onSoftChange();
  });
}

function wireSwimFlyControls(ctx) {
  document.querySelectorAll("[data-swim-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const p = SWIM_PRESETS[btn.dataset.swimPreset];
      if (!p) return;
      Object.assign(ctx.getState(), p, { preset: btn.dataset.swimPreset });
      ctx.onHardChange();
    });
  });

  document.querySelectorAll("[data-fly-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const p = FLY_PRESETS[btn.dataset.flyPreset];
      if (!p) return;
      Object.assign(ctx.getState(), p, { preset: btn.dataset.flyPreset });
      ctx.onHardChange();
    });
  });

  const swimFreq = document.getElementById("swim-freq");
  swimFreq?.addEventListener("input", () => {
    ctx.getState().freq = Number(swimFreq.value);
    ctx.onSoftChange();
  });

  const swimAmp = document.getElementById("swim-amp");
  swimAmp?.addEventListener("input", () => {
    ctx.getState().amp = Number(swimAmp.value);
    ctx.onSoftChange();
  });

  const flySpecies = document.getElementById("fly-species");
  flySpecies?.addEventListener("change", () => {
    const state = ctx.getState();
    state.species = flySpecies.value;
    state.flyMode = "normal";
    state.preset = "custom";
    state.throttle = 1.0;
    state.speed =
      state.species === "hummingbird" ? 0.0 : state.species === "gull" ? 12.0 : 13.5;
    ctx.onHardChange();
  });

  const flySpeed = document.getElementById("fly-speed");
  flySpeed?.addEventListener("input", () => {
    const state = ctx.getState();
    state.speed = Number(flySpeed.value);
    state.flyMode = "normal";
    state.preset = "custom";
    ctx.onSoftChange();
  });

  const flyThrottle = document.getElementById("fly-throttle");
  flyThrottle?.addEventListener("input", () => {
    const state = ctx.getState();
    state.throttle = Number(flyThrottle.value);
    state.flyMode = "normal";
    state.preset = "custom";
    ctx.onSoftChange();
  });
}

/** Wires all tab switches, presets, sliders, playback toggles, hashchange, and resize handlers. */
export function wireControls(ctx) {
  ctx.tabButtons.forEach((btn) => {
    btn.addEventListener("click", () => {
      ctx.stopLive();
      ctx.setState(defaultStateForPanel(btn.dataset.panel));
      ctx.pushHash();
      ctx.renderCurrentStatic();
    });
  });

  wireTerrestrialControls(ctx);
  wireSwimFlyControls(ctx);

  document.querySelectorAll(".play-toggle").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (ctx.isPlaying()) ctx.stopLive();
      else ctx.startLive();
    });
  });

  window.addEventListener("hashchange", () => {
    ctx.stopLive();
    ctx.setState(parseHash(window.location.hash));
    ctx.renderCurrentStatic();
  });

  window.addEventListener("resize", () => {
    ctx.onResize();
  });
}
