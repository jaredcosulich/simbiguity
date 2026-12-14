import { loadMorphogenesis } from "../../js/engines/morphogenesis.js";
import {
  COAT_PRESETS,
  mapPointToGrayScott,
  parseHash,
  resolveSceneConfig,
} from "./config.js";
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

  wireCanvasInteractions(els, engine, loadScenario, render);
}

function wireCanvasInteractions(els, engine, loadScenario, render) {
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
  const engine = await loadMorphogenesis();
  const initial = parseHash(window.location.hash);
  const cfg = resolveSceneConfig(initial);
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
  };

  const render = (snap) => renderFrame(document, els, state, snap);
  const loadScenario = (spec) => runScenario(document, els, engine, state, spec);
  wireControls(document, els, engine, state, loadScenario, render);
  loadScenario(initial);

  function tick() {
    if (state.playing) render(engine.step(state.stepsPerFrame, state.dt));
    requestAnimationFrame(tick);
  }
  requestAnimationFrame(tick);
}

main().catch((err) => {
  const statusEl = document.getElementById("status");
  if (statusEl) statusEl.textContent = `Error: ${err.message}`;
});
