// The heat demo: loads the engine, runs the chosen scene at the chosen speed,
// and copies the chart and readouts the bridge builds onto the page.

import { boot } from "../../js/boot.js";
import { drawChart, makeChart } from "../../js/chart-canvas.js";
import { fillTable } from "../../js/table.js";
import { loadThermal } from "../../js/engines/thermal.js";
import {
  circuitRows,
  finRows,
  finStripGradient,
  gaugeRows,
  heaterLabel,
  probeRows,
} from "./readouts.js";
import {
  FIN_DEFAULTS,
  FIN_MATERIALS,
  PRE_RUN_SLICE,
  chooseScene,
  frameAdvance,
  hashFromState,
  preRunSlices,
  sceneCode,
  speedOptions,
  stateFromHash,
} from "./state.js";

// Updates the cooling-fin temperature strip and network-vs-formula table.
function showFinReadouts(r) {
  const finPanel = document.getElementById("fin-panel");
  const finStripWrap = document.getElementById("fin-strip-wrap");
  const hasFin = Boolean(r.fin);
  finPanel.hidden = !hasFin;
  finStripWrap.hidden = !hasFin;
  if (!hasFin) return;
  fillTable(document.getElementById("fin-compare"), finRows(r));
  document.getElementById("fin-strip").style.background = finStripGradient(r.fin.profile);
  document.getElementById("fin-base-c").textContent = r.probes[0]?.celsius ?? "–";
  document.getElementById("fin-mid-c").textContent = r.probes[1]?.celsius ?? "–";
  document.getElementById("fin-tip-c").textContent = r.probes[2]?.celsius ?? "–";
}

// Copies the bridge's readouts into the page's text, tables and heater button.
function showReadouts(r, heater) {
  document.getElementById("time").textContent = r.time;
  document.getElementById("axes").textContent = r.axes;
  fillTable(document.getElementById("probes"), probeRows(r), true);
  fillTable(document.getElementById("gauges"), gaugeRows(r));
  fillTable(document.getElementById("circuit"), circuitRows(r));
  const label = heaterLabel(r);
  heater.hidden = label === null;
  if (label !== null) {
    heater.textContent = label;
    heater.setAttribute("aria-pressed", String(r.heater === "on"));
  }
  showFinReadouts(r);
}

// Marks the chosen scene's tab and shows only that scene's description and controls.
function showScene(name) {
  for (const b of document.querySelectorAll("[data-scene]")) {
    b.setAttribute("aria-selected", String(b.dataset.scene === name));
  }
  for (const p of document.querySelectorAll("[data-about]")) p.hidden = p.dataset.about !== name;
  const isFin = name === "fin";
  document.getElementById("time-controls").hidden = isFin;
  document.getElementById("fin-controls").hidden = !isFin;
}

// Fills the speed picker with its choices.
function fillSpeeds(select) {
  const options = [];
  for (const { value, label } of speedOptions()) {
    const o = document.createElement("option");
    o.value = value;
    o.textContent = label;
    options.push(o);
  }
  select.replaceChildren(...options);
}

// Fills the cooling-fin material selector with its conductivity presets.
function fillFinMaterials(select) {
  const options = [];
  for (const { k, label } of FIN_MATERIALS) {
    const o = document.createElement("option");
    o.value = String(k);
    o.textContent = label;
    options.push(o);
  }
  select.replaceChildren(...options);
}

// Writes cooling-fin parameter state into the sliders, readouts and selector.
function syncFinControls(controls, fin) {
  controls.length.value = String(fin.lengthMm);
  controls.lengthVal.textContent = `${fin.lengthMm} mm`;
  controls.h.value = String(fin.convection);
  controls.hVal.textContent = `${fin.convection} W/(m²·K)`;
  controls.material.value = String(fin.conductivity);
}

// Reads the current cooling-fin parameter values from the page's controls.
function readFinControls(controls) {
  return {
    lengthMm: Number(controls.length.value),
    convection: Number(controls.h.value),
    conductivity: Number(controls.material.value),
  };
}

async function main() {
  const thermal = await loadThermal(new URL("../../pkg/simbiguity_thermal_wasm.wasm", import.meta.url));
  const chart = await makeChart("plot");
  const heater = document.getElementById("heater");
  const speedSelect = document.getElementById("speed");
  const finControls = {
    length: document.getElementById("fin-length"),
    lengthVal: document.getElementById("fin-length-val"),
    h: document.getElementById("fin-h"),
    hVal: document.getElementById("fin-h-val"),
    material: document.getElementById("fin-material"),
  };
  let state = stateFromHash(location.hash);
  let scene = null;

  const save = () => history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);

  function applyFinParams() {
    const fin = state.fin ?? FIN_DEFAULTS;
    syncFinControls(finControls, fin);
    scene.setFinParams(fin.lengthMm / 1000, fin.convection, fin.conductivity);
  }

  function draw() {
    drawChart(chart, (width, height) => scene.chart(width, height));
    showReadouts(scene.readouts(), heater);
  }

  function build() {
    scene?.free();
    scene = thermal.scene(sceneCode(state.scene));
    scene.setHeater(state.heater);
    showScene(state.scene);
    speedSelect.value = String(state.speed);
    if (state.scene === "fin") {
      applyFinParams();
    } else {
      for (const slice of preRunSlices(state.t, PRE_RUN_SLICE)) scene.advance(slice);
    }
    draw();
  }

  for (const b of document.querySelectorAll("[data-scene]")) {
    b.addEventListener("click", () => {
      state = chooseScene(state, b.dataset.scene);
      save();
      build();
    });
  }
  fillSpeeds(speedSelect);
  fillFinMaterials(finControls.material);
  speedSelect.addEventListener("change", () => {
    state = { ...state, speed: Number(speedSelect.value) };
    save();
  });
  const onFinInput = () => {
    state = { ...state, fin: readFinControls(finControls) };
    save();
    applyFinParams();
    draw();
  };
  finControls.length.addEventListener("input", onFinInput);
  finControls.h.addEventListener("input", onFinInput);
  finControls.material.addEventListener("change", onFinInput);
  heater.addEventListener("click", () => {
    state = { ...state, heater: !state.heater };
    scene.setHeater(state.heater);
    save();
    draw();
  });
  document.getElementById("restart").addEventListener("click", () => {
    state = { ...state, t: null };
    save();
    build();
  });
  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    build();
  });
  new ResizeObserver(draw).observe(chart.plot);

  build();
  let last = null;
  const frame = (now) => {
    const dt = last === null ? 0 : Math.max(0, (now - last) / 1000);
    last = now;
    if (state.scene !== "fin") {
      const seconds = frameAdvance(state, dt);
      if (seconds !== null && seconds > 0) {
        scene.advance(seconds);
        draw();
      }
    }
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
  document.body.dataset.ready = "true";
}

boot(main);
