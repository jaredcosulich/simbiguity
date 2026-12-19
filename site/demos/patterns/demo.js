import { loadMorphogenesis } from "../../js/engines/morphogenesis.js";
import { acquireGpuSimContext, exposeSimPath } from "../../js/gpu-sim.js";
import {
  COAT_PRESETS,
  mapPointToGrayScott,
  parseHash,
  resolveSceneConfig,
} from "./config.js";
import { buildRdGpuParams, initPatternsGpu, seedRdGpuState } from "./gpu-compute.js";
import {
  drawAnimalSilhouette,
  drawDispersion,
  drawGrayScottMap,
  drawGridToCanvas,
  drawTailStrip,
} from "./render.js";
import {
  syncControlsFromSnap,
  updateControlsVisibility,
  updateReadouts,
} from "./readouts.js";

function collectElements(doc) {
  return {
    statusEl: doc.getElementById("status"),
    titleEl: doc.getElementById("scene-title"),
    blurbEl: doc.getElementById("scene-blurb"),
    bodyCanvas: doc.getElementById("body-canvas"),
    bodyGpuCanvas: doc.getElementById("body-gpu-canvas"),
    bodyMeta: doc.getElementById("body-meta"),
    animalCanvas: doc.getElementById("animal-canvas"),
    tailCanvas: doc.getElementById("tail-canvas"),
    dispCanvas: doc.getElementById("dispersion-canvas"),
    mapCanvas: doc.getElementById("map-canvas"),
    playBtn: doc.getElementById("play-btn"),
    stepBtn: doc.getElementById("step-btn"),
    resetBtn: doc.getElementById("reset-btn"),
    ratioSlider: doc.getElementById("ratio-slider"),
    ratioVal: doc.getElementById("ratio-val"),
    ratioWrap: doc.getElementById("ratio-wrap"),
    feedSlider: doc.getElementById("feed-slider"),
    feedVal: doc.getElementById("feed-val"),
    feedWrap: doc.getElementById("feed-wrap"),
    killSlider: doc.getElementById("kill-slider"),
    killVal: doc.getElementById("kill-val"),
    killWrap: doc.getElementById("kill-wrap"),
    growthSlider: doc.getElementById("growth-slider"),
    growthVal: doc.getElementById("growth-val"),
    bandBadge: doc.getElementById("band-badge"),
  };
}

function renderFrame(doc, els, state, snap) {
  state.snap = snap;
  drawGridToCanvas(els.bodyCanvas, snap.activator, snap.width, snap.height, state.palette, state.isGrayScott);
  drawTailStrip(els.tailCanvas, snap.tailActivator, snap.tailWidth, snap.tailHeight, state.palette, state.isGrayScott);
  drawAnimalSilhouette(
    els.animalCanvas,
    els.bodyCanvas,
    snap.tailActivator,
    snap.tailWidth,
    snap.tailHeight,
    state.palette,
    state.isGrayScott,
  );
  drawDispersion(els.dispCanvas, snap.dispersion, snap.dispersionCount, snap.readouts);
  drawGrayScottMap(els.mapCanvas, snap.readouts.paramA, snap.readouts.paramB, state.isGrayScott);
  updateReadouts(doc, els, state, snap);
  if (state.gpuRd && state.gpuPresenter) {
    els.bodyCanvas.hidden = true;
    els.bodyGpuCanvas.hidden = false;
    if (els.bodyMeta) els.bodyMeta.textContent = `${state.gpuRes}×${state.gpuRes} WebGPU periodic`;
    state.gpuPresenter.present(state.gpuRd.coatTex.view);
  } else {
    els.bodyCanvas.hidden = false;
    if (els.bodyGpuCanvas) els.bodyGpuCanvas.hidden = true;
    if (els.bodyMeta) els.bodyMeta.textContent = `${snap.width}×${snap.height} periodic`;
  }
  exposeSimPath(doc, {
    backend: state.gpuRd ? "gpu" : "cpu",
    resolution: state.gpuRd ? `${state.gpuRes}²` : `${snap.width}×${snap.height}`,
    software: Boolean(state.gpuCtx?.software),
    sharedDevice: false,
    fallbackReason: state.gpuRd ? null : (state.gpuCtx?.fallbackReason || "WebGPU unavailable"),
    stepMs: state.lastStepMs,
  });
}

function runScenario(doc, els, engine, state, spec) {
  const cfg = resolveSceneConfig(spec);
  state.tab = cfg.tab;
  state.preset = cfg.preset;
  state.palette = cfg.palette;
  state.isGrayScott = cfg.isGrayScott;
  state.dt = cfg.dt;
  state.stepsPerFrame = cfg.stepsPerFrame;
  if (spec.seed != null) state.seed = spec.seed;

  els.titleEl.textContent = cfg.title;
  els.blurbEl.textContent = cfg.blurb;

  let snap;
  if (cfg.tab === "vanish" && !spec.coat && cfg.preGrowRatio) {
    engine.createScene({
      preset: "vanish",
      seed: state.seed,
      diffusionRatio: cfg.preGrowRatio,
      growthRate: cfg.targetGrowth,
    });
    engine.step(cfg.preGrowSteps, state.dt);
    engine.setDiffusionRatio(cfg.targetRatio);
    snap = engine.step(cfg.warmupSteps, state.dt);
  } else {
    engine.createScene({
      preset: state.preset,
      seed: state.seed,
      diffusionRatio: cfg.targetRatio,
      feed: cfg.targetFeed,
      kill: cfg.targetKill,
      growthRate: cfg.targetGrowth,
    });
    snap = engine.step(cfg.warmupSteps, state.dt);
  }

  syncControlsFromSnap(doc, els, state, snap, cfg.targetGrowth);
  if (state.gpuRd) {
    const res = state.gpuRes;
    state.gpuRd.uploadState(seedRdGpuState(res, res, state.isGrayScott, state.seed));
    state.gpuRd.step(Math.min(240, cfg.warmupSteps), buildRdGpuParams(state, snap));
  }
  renderFrame(doc, els, state, snap);
}

function wireControls(doc, els, engine, state, loadScenario, render) {
  doc.querySelectorAll(".tabs button").forEach((btn) => {
    btn.addEventListener("click", () => {
      loadScenario({ tab: btn.dataset.tab, coat: null, growth: 0 });
    });
  });

  doc.querySelectorAll(".coat-pills button").forEach((btn) => {
    btn.addEventListener("click", () => {
      loadScenario({ tab: state.tab, coat: btn.dataset.coat, growth: Number(els.growthSlider.value) });
    });
  });

  els.playBtn.addEventListener("click", () => {
    state.playing = !state.playing;
    els.playBtn.textContent = state.playing ? "Pause" : "Play";
  });

  els.stepBtn.addEventListener("click", () => render(engine.step(20, state.dt)));

  els.resetBtn.addEventListener("click", () => {
    state.seed = (state.seed + 7) >>> 0;
    loadScenario({
      tab: state.tab,
      coat: COAT_PRESETS[state.preset] ? state.preset : null,
      ratio: Number(els.ratioSlider.value),
      feed: state.isGrayScott ? Number(els.feedSlider.value) : null,
      kill: state.isGrayScott ? Number(els.killSlider.value) : null,
      growth: Number(els.growthSlider.value),
      steps: 10,
      seed: state.seed,
    });
  });

  els.ratioSlider.addEventListener("input", () => {
    const val = Number(els.ratioSlider.value);
    els.ratioVal.textContent = val.toFixed(1);
    render(engine.setDiffusionRatio(val));
  });

  const applyGrayScottSliders = () => {
    const f = Number(els.feedSlider.value);
    const k = Number(els.killSlider.value);
    els.feedVal.textContent = f.toFixed(3);
    els.killVal.textContent = k.toFixed(4);
    state.isGrayScott = true;
    state.dt = 1.0;
    state.stepsPerFrame = 22;
    const snap = engine.setGrayScott(f, k);
    updateControlsVisibility(doc, els, state);
    render(snap);
  };
  els.feedSlider.addEventListener("input", applyGrayScottSliders);
  els.killSlider.addEventListener("input", applyGrayScottSliders);

  els.growthSlider.addEventListener("input", () => {
    const rate = Number(els.growthSlider.value);
    els.growthVal.textContent = rate.toFixed(3);
    render(engine.setGrowth(rate));
  });

  wireCanvasInteractions(els, engine, state, loadScenario, render);
}

function wireCanvasInteractions(els, engine, state, loadScenario, render) {
  let painting = false;
  const paintAt = (ev, target, canvas) => {
    const rect = canvas.getBoundingClientRect();
    const u = Math.max(0, Math.min(1, (ev.clientX - rect.left) / rect.width));
    const v = Math.max(0, Math.min(1, (ev.clientY - rect.top) / rect.height));
    render(engine.paintSpot(target, u, v, 0.065));
  };

  els.bodyCanvas.addEventListener("pointerdown", (ev) => {
    painting = true;
    paintAt(ev, 0, els.bodyCanvas);
  });
  els.bodyCanvas.addEventListener("pointermove", (ev) => {
    if (painting) paintAt(ev, 0, els.bodyCanvas);
  });
  if (els.bodyGpuCanvas) {
    const paintGpuAt = (ev) => {
      const rect = els.bodyGpuCanvas.getBoundingClientRect();
      const u = Math.max(0, Math.min(1, (ev.clientX - rect.left) / rect.width));
      const v = Math.max(0, Math.min(1, (ev.clientY - rect.top) / rect.height));
      const snap = engine.paintSpot(0, u, v, 0.065);
      if (state.gpuRd) {
        state.gpuRd.paintSpot({
          ...buildRdGpuParams(state, snap),
          paintU: u,
          paintV: v,
          paintRadius: 0.05,
          paintValU: state.isGrayScott ? 0.5 : 1.8,
          paintValV: state.isGrayScott ? 0.25 : 0.4,
        });
      }
      render(snap);
    };
    els.bodyGpuCanvas.addEventListener("pointerdown", (ev) => {
      painting = true;
      paintGpuAt(ev);
    });
    els.bodyGpuCanvas.addEventListener("pointermove", (ev) => {
      if (painting) paintGpuAt(ev);
    });
  }
  window.addEventListener("pointerup", () => {
    painting = false;
  });
  els.tailCanvas.addEventListener("pointerdown", (ev) => paintAt(ev, 1, els.tailCanvas));

  els.mapCanvas.addEventListener("pointerdown", (ev) => {
    const rect = els.mapCanvas.getBoundingClientRect();
    const px = ((ev.clientX - rect.left) / rect.width) * els.mapCanvas.width;
    const py = ((ev.clientY - rect.top) / rect.height) * els.mapCanvas.height;
    const { feed, kill } = mapPointToGrayScott(px, py, els.mapCanvas.width, els.mapCanvas.height);
    loadScenario({
      tab: "mitosis",
      coat: null,
      ratio: 2.0,
      feed,
      kill,
      growth: Number(els.growthSlider.value),
      steps: 1000,
    });
  });
}

async function main() {
  const els = collectElements(document);
  const [engine, gpuCtx] = await Promise.all([
    loadMorphogenesis(),
    acquireGpuSimContext({ hash: window.location.hash }),
  ]);
  const initial = parseHash(window.location.hash);
  const cfg = resolveSceneConfig(initial);
  const { gpuRes, gpuRd, gpuPresenter } = await initPatternsGpu({ gpuCtx, canvas: els.bodyGpuCanvas });
  const state = {
    tab: cfg.tab,
    preset: cfg.preset,
    palette: cfg.palette,
    isGrayScott: cfg.isGrayScott,
    dt: cfg.dt,
    stepsPerFrame: cfg.stepsPerFrame,
    seed: initial.seed,
    playing: initial.play,
    snap: null,
    gpuCtx,
    gpuRes,
    gpuRd,
    gpuPresenter,
    lastStepMs: null,
  };

  const render = (snap) => renderFrame(document, els, state, snap);
  const loadScenario = (spec) => runScenario(document, els, engine, state, spec);
  wireControls(document, els, engine, state, loadScenario, render);
  loadScenario(initial);
  document.body.dataset.ready = "true";

  function tick() {
    if (state.playing) {
      const t0 = performance.now();
      const snap = engine.step(state.stepsPerFrame, state.dt);
      if (state.gpuRd) {
        state.gpuRd.step(state.stepsPerFrame, buildRdGpuParams(state, snap));
      }
      state.lastStepMs = performance.now() - t0;
      render(snap);
    }
    requestAnimationFrame(tick);
  }
  requestAnimationFrame(tick);
}

main().catch((err) => {
  const statusEl = document.getElementById("status");
  if (statusEl) statusEl.textContent = `Error: ${err.message}`;
});
