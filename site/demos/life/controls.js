// controls.js — scene tabs, Lotka–Volterra/garden presets, sliders and Mendelian
// cross controls for the Living Things demo.

import {
  DAISYWORLD_PRESETS,
  GARDEN_PRESETS,
  SCENE_META,
  SCENE_SLUGS,
} from "./state.js";
import {
  bindSpatialControls,
  spatialControlView,
  syncSpatialControls,
} from "./spatial-controls.js";

/** Preset initial populations for the two-species Lotka–Volterra tab. */
export const LV_PRESETS = Object.freeze({
  classic: { prey: 6.0, predators: 1.8 },
  small: { prey: 4.2, predators: 2.75 },
  equilibrium: { prey: 4.0, predators: 2.75 },
});

/** Resolves a Lotka–Volterra preset slug to `{ prey, predators }`. Pure. */
export function lvPresetValues(key) {
  return Object.hasOwn(LV_PRESETS, key) ? LV_PRESETS[key] : LV_PRESETS.classic;
}

/** Returns `[value, label]` options for the parent-genotype `<select>` menus. Pure. */
export function parentOptions(isVines) {
  return isVines
    ? [
        ["0", "BB (crimson)"],
        ["1", "Bb (violet-pink carrier)"],
        ["2", "bb (cerulean blue)"],
      ]
    : [
        ["0", "RR (homozygous round)"],
        ["1", "Rr (heterozygous round)"],
        ["2", "rr (wrinkled)"],
      ];
}

/**
 * Computes tab selection, plot metadata, control visibility, and formatted
 * slider labels for `state`. Pure.
 * @param {Record<string, any>} state
 */
export function controlStates(state) {
  const scene = Object.hasOwn(SCENE_META, state.scene) ? state.scene : "cycles";
  const meta = SCENE_META[scene];
  const scenes = {};
  for (const slug of SCENE_SLUGS) scenes[slug] = slug === scene;

  const isVines = scene === "vines";
  const isCross = isVines || scene === "mendel";
  const hideParents = !isVines && state.crossMode >= 2;

  const gardenPressed = {};
  for (const key of Object.keys(GARDEN_PRESETS)) {
    gardenPressed[key] = state.preset === key;
  }

  const daisyPressed = {};
  for (const key of Object.keys(DAISYWORLD_PRESETS)) {
    daisyPressed[key] = state.daisyPreset === key;
  }

  const spatialView = spatialControlView(state);
  const spatialSec = spatialView.chartMeta;

  return {
    scene,
    scenes,
    title: meta.title,
    blurb: meta.blurb,
    primaryPlotTitle: meta.primaryPlotTitle,
    primaryPlotCaption: meta.primaryPlotCaption,
    primaryLegendA: meta.primaryLegendA,
    primaryLegendB: meta.primaryLegendB,
    primaryLegendC: meta.primaryLegendC,
    secondaryPlotTitle: spatialSec ? spatialSec.secondaryPlotTitle : meta.secondaryPlotTitle,
    secondaryPlotCaption: spatialSec ? spatialSec.secondaryPlotCaption : meta.secondaryPlotCaption,
    secondaryLegendA: spatialSec ? spatialSec.secondaryLegendA : meta.secondaryLegendA,
    secondaryLegendB: spatialSec ? spatialSec.secondaryLegendB : meta.secondaryLegendB,
    secondaryLegendC: meta.secondaryLegendC || "",
    secondarySwatchA:
      scene === "daisyworld" ? "#242933" : scene === "spatial" ? "#248a52" : "#2970c2",
    secondarySwatchB:
      scene === "daisyworld"
        ? "#2970c2"
        : scene === "spatial" && state.spatialPreset !== "migration"
          ? "#2368a8"
          : "#d45527",
    showCycles: scene === "cycles",
    showGarden: scene === "garden",
    showCross: isCross,
    showDaisyworld: scene === "daisyworld",
    showSpatial: scene === "spatial",
    showMendelModes: scene === "mendel",
    hideParents,
    preyValue: String(state.prey),
    preyText: Number(state.prey).toFixed(2),
    predatorsValue: String(state.predators),
    predatorsText: Number(state.predators).toFixed(2),
    aphidsValue: String(state.aphids),
    aphidsText: String(Math.round(state.aphids)),
    ladybirdsValue: String(state.ladybirds),
    ladybirdsText: String(Math.round(state.ladybirds)),
    birdsValue: String(state.birds),
    birdsText: String(Math.round(state.birds)),
    gardenPressed,
    daisyPressed,
    spatialPressed: spatialView.spatialPressed,
    spatialTools: spatialView.spatialTools,
    diffusionValue: spatialView.diffusionValue,
    diffusionText: spatialView.diffusionText,
    advectionValue: spatialView.advectionValue,
    advectionText: spatialView.advectionText,
    stochasticPressed: spatialView.stochasticPressed,
    luminosityValue: String(state.luminosity ?? 1.0),
    luminosityText: Number(state.luminosity ?? 1.0).toFixed(2),
    daisyAlivePressed: !state.lifeless,
    daisyLifelessPressed: Boolean(state.lifeless),
    parentChoices: parentOptions(isVines),
    parentAValue: String(state.parentA),
    parentBValue: String(state.parentB),
    crossMode: Number(state.crossMode),
    batch20Pressed: state.count === 20,
    batch1000Pressed: state.count === 1000,
  };
}

/** Synchronizes tabs, legends, sliders, parent selectors and aria attributes in `doc`. */
export function syncControls(doc, state) {
  const view = controlStates(state);
  doc.getElementById("scene-title").textContent = view.title;
  doc.getElementById("scene-blurb").textContent = view.blurb;

  for (const tab of doc.querySelectorAll("[data-scene]")) {
    tab.setAttribute("aria-selected", String(view.scenes[tab.dataset.scene] === true));
  }

  doc.getElementById("primary-plot-title").textContent = view.primaryPlotTitle;
  doc.getElementById("primary-plot-caption").textContent = view.primaryPlotCaption;
  doc.querySelector("#primary-legend-a .lbl").textContent = view.primaryLegendA;
  doc.querySelector("#primary-legend-b .lbl").textContent = view.primaryLegendB;
  const legC = doc.getElementById("primary-legend-c");
  legC.hidden = !view.primaryLegendC;
  if (view.primaryLegendC) {
    legC.querySelector(".lbl").textContent = view.primaryLegendC;
  }

  doc.getElementById("secondary-plot-title").textContent = view.secondaryPlotTitle;
  doc.getElementById("secondary-plot-caption").textContent = view.secondaryPlotCaption;
  doc.querySelector("#secondary-legend-a .lbl").textContent = view.secondaryLegendA;
  const secLegB = doc.getElementById("secondary-legend-b");
  if (secLegB) {
    secLegB.hidden = !view.secondaryLegendB;
    if (view.secondaryLegendB) {
      secLegB.querySelector(".lbl").textContent = view.secondaryLegendB;
    }
  }
  const secSwatchA = doc.querySelector("#secondary-legend-a .swatch");
  if (secSwatchA) secSwatchA.style.background = view.secondarySwatchA;
  const secSwatchB = doc.querySelector("#secondary-legend-b .swatch");
  if (secSwatchB) secSwatchB.style.background = view.secondarySwatchB;
  const secLegC = doc.getElementById("secondary-legend-c");
  if (secLegC) {
    secLegC.hidden = !view.secondaryLegendC;
    if (view.secondaryLegendC) {
      secLegC.querySelector(".lbl").textContent = view.secondaryLegendC;
    }
  }

  doc.getElementById("controls-cycles").hidden = !view.showCycles;
  doc.getElementById("controls-garden").hidden = !view.showGarden;
  doc.getElementById("controls-cross").hidden = !view.showCross;
  const daisyControls = doc.getElementById("controls-daisyworld");
  if (daisyControls) daisyControls.hidden = !view.showDaisyworld;
  const globeBox = doc.getElementById("daisyworld-globe-box");
  if (globeBox) globeBox.hidden = !view.showDaisyworld;
  const spatialControls = doc.getElementById("controls-spatial");
  if (spatialControls) spatialControls.hidden = !view.showSpatial;
  const spatialMapCard = doc.getElementById("spatial-map-card");
  if (spatialMapCard) spatialMapCard.hidden = !view.showSpatial;

  if (view.showCycles) {
    doc.getElementById("slider-prey").value = view.preyValue;
    doc.getElementById("val-prey").textContent = view.preyText;
    doc.getElementById("slider-predators").value = view.predatorsValue;
    doc.getElementById("val-predators").textContent = view.predatorsText;
  } else if (view.showGarden) {
    doc.getElementById("slider-aphids").value = view.aphidsValue;
    doc.getElementById("val-aphids").textContent = view.aphidsText;
    doc.getElementById("slider-ladybirds").value = view.ladybirdsValue;
    doc.getElementById("val-ladybirds").textContent = view.ladybirdsText;
    doc.getElementById("slider-birds").value = view.birdsValue;
    doc.getElementById("val-birds").textContent = view.birdsText;
    for (const btn of doc.querySelectorAll("[data-garden-preset]")) {
      btn.setAttribute("aria-pressed", String(view.gardenPressed[btn.dataset.gardenPreset] === true));
    }
  } else if (view.showDaisyworld) {
    const sliderLum = doc.getElementById("slider-luminosity");
    if (sliderLum) sliderLum.value = view.luminosityValue;
    const valLum = doc.getElementById("val-luminosity");
    if (valLum) valLum.textContent = view.luminosityText;
    for (const btn of doc.querySelectorAll("[data-daisy-preset]")) {
      btn.setAttribute("aria-pressed", String(view.daisyPressed[btn.dataset.daisyPreset] === true));
    }
    const aliveBtn = doc.getElementById("daisy-mode-alive");
    if (aliveBtn) aliveBtn.setAttribute("aria-pressed", String(view.daisyAlivePressed));
    const lifelessBtn = doc.getElementById("daisy-mode-lifeless");
    if (lifelessBtn) lifelessBtn.setAttribute("aria-pressed", String(view.daisyLifelessPressed));
  } else if (view.showSpatial) {
    syncSpatialControls(doc, view);
  } else {
    doc.getElementById("mendel-mode-row").hidden = !view.showMendelModes;
    const optionsHtml = view.parentChoices
      .map(([v, label]) => `<option value="${v}">${label}</option>`)
      .join("");
    const selA = doc.getElementById("select-parent-a");
    const selB = doc.getElementById("select-parent-b");
    selA.innerHTML = optionsHtml;
    selB.innerHTML = optionsHtml;
    selA.value = view.parentAValue;
    selB.value = view.parentBValue;

    doc.getElementById("parent-a-wrap").hidden = view.hideParents;
    doc.getElementById("parent-b-wrap").hidden = view.hideParents;

    for (const btn of doc.querySelectorAll("[data-mendel-mode]")) {
      btn.setAttribute("aria-pressed", String(Number(btn.dataset.mendelMode) === view.crossMode));
    }
    doc.getElementById("batch-20").setAttribute("aria-pressed", String(view.batch20Pressed));
    doc.getElementById("batch-1000").setAttribute("aria-pressed", String(view.batch1000Pressed));
  }
}

/** Attaches click, input and change listeners for all demo controls in `doc`. */
export function bindControls(doc, handlers) {
  for (const tab of doc.querySelectorAll("[data-scene]")) {
    tab.addEventListener("click", () => handlers.onScene(tab.dataset.scene));
  }

  for (const btn of doc.querySelectorAll("[data-lv-preset]")) {
    btn.addEventListener("click", () => handlers.onLvPreset(btn.dataset.lvPreset));
  }

  doc.getElementById("slider-prey").addEventListener("input", (e) => {
    handlers.onPrey(Number(e.target.value));
  });
  doc.getElementById("slider-predators").addEventListener("input", (e) => {
    handlers.onPredators(Number(e.target.value));
  });

  for (const btn of doc.querySelectorAll("[data-garden-preset]")) {
    btn.addEventListener("click", () => handlers.onGardenPreset(btn.dataset.gardenPreset));
  }

  for (const [id, key] of [
    ["slider-aphids", "aphids"],
    ["slider-ladybirds", "ladybirds"],
    ["slider-birds", "birds"],
  ]) {
    doc.getElementById(id).addEventListener("input", (e) => {
      handlers.onGardenSlider(key, Number(e.target.value));
    });
  }

  for (const btn of doc.querySelectorAll("[data-mendel-mode]")) {
    btn.addEventListener("click", () => handlers.onMendelMode(Number(btn.dataset.mendelMode)));
  }

  doc.getElementById("select-parent-a").addEventListener("change", (e) => {
    handlers.onParentA(Number(e.target.value));
  });
  doc.getElementById("select-parent-b").addEventListener("change", (e) => {
    handlers.onParentB(Number(e.target.value));
  });

  doc.getElementById("batch-20").addEventListener("click", () => handlers.onBatchCount(20));
  doc.getElementById("batch-1000").addEventListener("click", () => handlers.onBatchCount(1000));
  doc.getElementById("new-seed").addEventListener("click", () => handlers.onNewSeed());

  for (const btn of doc.querySelectorAll("[data-daisy-preset]")) {
    btn.addEventListener("click", () => handlers.onDaisyPreset?.(btn.dataset.daisyPreset));
  }
  const lumSlider = doc.getElementById("slider-luminosity");
  if (lumSlider) {
    lumSlider.addEventListener("input", (e) => {
      handlers.onLuminosity?.(Number(e.target.value));
    });
  }
  const aliveBtn = doc.getElementById("daisy-mode-alive");
  if (aliveBtn) {
    aliveBtn.addEventListener("click", () => handlers.onDaisyLifeless?.(false));
  }
  const lifelessBtn = doc.getElementById("daisy-mode-lifeless");
  if (lifelessBtn) {
    lifelessBtn.addEventListener("click", () => handlers.onDaisyLifeless?.(true));
  }

  bindSpatialControls(doc, handlers);
}
