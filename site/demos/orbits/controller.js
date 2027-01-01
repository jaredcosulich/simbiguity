// controller.js — scene lifecycle, WebGL upload orchestration, and UI control
// wiring for the 3D Solar System & Orbital Dynamics demo.

import { canvasSize } from "../circuit-3d/pointer.js";
import { drawChart } from "./charts.js";
import { syncUiMeta, writeReadouts } from "./readouts.js";
import {
  currentRateDaysPerSec,
  formatRateLabel,
  LIVE_INTERVAL_MS,
  parseHash,
  PRESET_META,
} from "./state.js";

const DEG_TO_RAD = Math.PI / 180;

export function uploadSceneTextures(sim, exec) {
  for (const t of sim.textures()) {
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  }
}

export function syncSceneMeshes(sim, exec, uploadedVersion) {
  const v = sim.meshVersion();
  if (v !== uploadedVersion) {
    for (const m of sim.meshes()) {
      exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    }
    return v;
  }
  return uploadedVersion;
}

function queryElements(doc) {
  return {
    tabs: [...doc.querySelectorAll(".tabs button[data-preset]")],
    title: doc.getElementById("scene-title"),
    blurb: doc.getElementById("scene-blurb"),
    caption: doc.getElementById("scene-caption"),
    chartTitle: doc.getElementById("chart-title"),
    stepBtn: doc.getElementById("step-btn"),
    pauseBtn: doc.getElementById("pause-btn"),
    restartBtn: doc.getElementById("restart-btn"),
    scaleBtn: doc.getElementById("scale-btn"),
    scaleSelect: doc.getElementById("scale-select"),
    scaleVal: doc.getElementById("scale-val"),
    integratorSelect: doc.getElementById("integrator-select"),
    rateSlider: doc.getElementById("rate-slider"),
    rateVal: doc.getElementById("rate-val"),
    hohmannActions: doc.getElementById("hohmann-actions"),
    trojanActions: doc.getElementById("trojan-actions"),
    kozaiActions: doc.getElementById("kozai-actions"),
    kozaiIncSlider: doc.getElementById("kozai-inc-slider"),
    kozaiIncVal: doc.getElementById("kozai-inc-val"),
    launchMars: doc.getElementById("launch-mars"),
    launchVenus: doc.getElementById("launch-venus"),
    reseedTrojans: doc.getElementById("reseed-trojans"),
    boxes: {
      inner: doc.getElementById("box-inner"),
      hohmann: doc.getElementById("box-hohmann"),
      trojans: doc.getElementById("box-trojans"),
      resonance: doc.getElementById("box-resonance"),
      showdown: doc.getElementById("box-showdown"),
      kozai: doc.getElementById("box-kozai"),
    },
  };
}

function bindControlListeners(els, handlers) {
  for (const b of els.tabs) {
    b.addEventListener("click", () => handlers.onPreset(b.dataset.preset));
  }
  els.stepBtn?.addEventListener("click", () => handlers.onStep());
  els.pauseBtn?.addEventListener("click", () => handlers.onTogglePause());
  els.restartBtn?.addEventListener("click", () => handlers.onRestart());
  els.scaleBtn?.addEventListener("click", () => handlers.onToggleScale());
  els.scaleSelect?.addEventListener("change", () => handlers.onScale(els.scaleSelect.value));
  els.integratorSelect?.addEventListener("change", () =>
    handlers.onIntegrator(els.integratorSelect.value),
  );
  els.rateSlider?.addEventListener("input", () => handlers.onRate(Number(els.rateSlider.value)));
  els.launchMars?.addEventListener("click", () => handlers.onLaunchHohmann("mars"));
  els.launchVenus?.addEventListener("click", () => handlers.onLaunchHohmann("venus"));
  els.reseedTrojans?.addEventListener("click", () => handlers.onAddTrojans(48));
  els.kozaiIncSlider?.addEventListener("input", () =>
    handlers.onKozaiInclination(Number(els.kozaiIncSlider.value)),
  );
}

function buildHandlers(ctx) {
  return {
    onPreset(preset) {
      ctx.setState({ ...ctx.getState(), preset, days: 0, cam: null, inclination: null });
      ctx.rebuild();
    },
    onStep() {
      const sim = ctx.getSim();
      if (!sim) return;
      const meta = PRESET_META[ctx.getState().preset] || PRESET_META.inner;
      sim.step(meta.stepDays);
      ctx.draw();
    },
    onTogglePause() {
      ctx.togglePause();
    },
    onRestart() {
      ctx.setState({ ...ctx.getState(), days: 0 });
      ctx.rebuild();
    },
    onScale(mode) {
      const next = mode === "true" ? "true" : "orrery";
      ctx.setState({ ...ctx.getState(), scale: next });
      ctx.getSim()?.setScaleMode(next);
      ctx.syncMeta();
      ctx.draw();
    },
    onToggleScale() {
      this.onScale(ctx.getState().scale === "true" ? "orrery" : "true");
    },
    onIntegrator(integrator) {
      ctx.setState({ ...ctx.getState(), integrator });
      ctx.getSim()?.setIntegrator(integrator);
      ctx.draw();
    },
    onRate(sliderValue) {
      ctx.updateRate(sliderValue);
    },
    onLaunchHohmann(target) {
      const sim = ctx.getSim();
      if (!sim) return;
      sim.launchHohmann(target);
      ctx.draw();
    },
    onAddTrojans(count) {
      const sim = ctx.getSim();
      if (!sim) return;
      sim.addTrojans(count);
      ctx.draw();
    },
    onKozaiInclination(inclinationDeg) {
      if (!Number.isFinite(inclinationDeg)) return;
      const clamped = Math.max(0, Math.min(180, inclinationDeg));
      ctx.setState({ ...ctx.getState(), inclination: clamped });
      ctx.getSim()?.setKozaiInclination(clamped);
      ctx.syncMeta();
      ctx.draw();
    },
  };
}

export function createOrbitsController({
  canvas,
  chartCanvas,
  orbits,
  exec,
  doc = document,
  win = window,
}) {
  const els = queryElements(doc);
  let state = parseHash(win.location.hash);
  let sim = null;
  let paused = state.still;
  let uploadedVersion = -1;
  let stepTimer = null;

  function stopLoop() {
    if (stepTimer !== null) {
      win.clearInterval(stepTimer);
      stepTimer = null;
    }
  }

  function rateNow() {
    return currentRateDaysPerSec(state.preset, els.rateSlider ? els.rateSlider.value : 35);
  }

  function updateRateLabel() {
    if (els.rateVal) els.rateVal.textContent = formatRateLabel(rateNow());
  }

  function draw() {
    if (!sim) return;
    uploadedVersion = syncSceneMeshes(sim, exec, uploadedVersion);
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, win.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(sim.frame(w, h));
    const ro = sim.readouts();
    writeReadouts(doc, ro);
    drawChart(chartCanvas, ro);
  }

  function startLoop() {
    stopLoop();
    if (paused) return;
    stepTimer = win.setInterval(() => {
      if (!sim || paused) return;
      sim.step(rateNow() * (LIVE_INTERVAL_MS / 1000));
      draw();
    }, LIVE_INTERVAL_MS);
  }

  function rebuild() {
    stopLoop();
    if (sim) sim.free();
    sim = orbits.scene(state.preset, state.seed);
    if (state.scale === "true") sim.setScaleMode("true");
    if (state.integrator) {
      sim.setIntegrator(state.integrator);
      if (els.integratorSelect) els.integratorSelect.value = state.integrator;
    } else if (els.integratorSelect) {
      els.integratorSelect.value =
        state.preset === "resonance" || state.preset === "kozai" ? "wisdom-holman" : "yoshida4";
    }
    if (state.preset === "kozai" && state.inclination !== null) {
      sim.setKozaiInclination(state.inclination);
    }
    if (state.days > 0) sim.step(state.days);
    if (state.cam) {
      sim.setCamera(state.cam[0] * DEG_TO_RAD, state.cam[1] * DEG_TO_RAD, state.cam[2]);
    }
    paused = state.still;
    uploadSceneTextures(sim, exec);
    uploadedVersion = -1;
    syncUiMeta(els, state, paused);
    updateRateLabel();
    draw();
    startLoop();
    if (doc.body?.dataset) doc.body.dataset.ready = "true";
  }

  const handlers = buildHandlers({
    getSim: () => sim,
    getState: () => state,
    setState: (next) => {
      state = next;
    },
    rebuild,
    draw,
    syncMeta: () => syncUiMeta(els, state, paused),
    togglePause: () => {
      paused = !paused;
      state.still = paused;
      syncUiMeta(els, state, paused);
      startLoop();
    },
    updateRate: (sliderValue) => {
      if (els.rateSlider) els.rateSlider.value = String(sliderValue);
      updateRateLabel();
      if (sim) sim.setTimeRate(currentRateDaysPerSec(state.preset, sliderValue));
    },
  });

  bindControlListeners(els, handlers);

  return {
    rebuild,
    draw,
    handlers,
    getSim: () => sim,
    getState: () => ({ ...state }),
    applyHash(hash) {
      state = parseHash(hash);
      rebuild();
    },
    dispose() {
      stopLoop();
      if (sim) {
        sim.free();
        sim = null;
      }
    },
  };
}
