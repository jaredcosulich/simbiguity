// The heat demo: loads the engine, runs the chosen scene at the chosen speed,
// and copies the chart and readouts the bridge builds onto the page.

import { boot } from "../../js/boot.js";
import { drawChart, makeChart } from "../../js/chart-canvas.js";
import { fillTable } from "../../js/table.js";
import { loadThermal } from "../../js/engines/thermal.js";
import { circuitRows, gaugeRows, heaterLabel, probeRows } from "./readouts.js";
import {
  PRE_RUN_SLICE,
  chooseScene,
  frameAdvance,
  hashFromState,
  preRunSlices,
  sceneCode,
  speedOptions,
  stateFromHash,
} from "./state.js";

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
}

// Marks the chosen scene's tab and shows only that scene's description.
function showScene(name) {
  for (const b of document.querySelectorAll("[data-scene]")) {
    b.setAttribute("aria-selected", String(b.dataset.scene === name));
  }
  for (const p of document.querySelectorAll("[data-about]")) p.hidden = p.dataset.about !== name;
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

async function main() {
  const thermal = await loadThermal(new URL("../../pkg/simbiguity_thermal_wasm.wasm", import.meta.url));
  const chart = await makeChart("plot");
  const heater = document.getElementById("heater");
  const speedSelect = document.getElementById("speed");
  let state = stateFromHash(location.hash);
  let scene = null;

  const save = () => history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);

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
    for (const slice of preRunSlices(state.t, PRE_RUN_SLICE)) scene.advance(slice);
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
  speedSelect.addEventListener("change", () => {
    state = { ...state, speed: Number(speedSelect.value) };
    save();
  });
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
    const seconds = frameAdvance(state, dt);
    if (seconds !== null && seconds > 0) {
      scene.advance(seconds);
      draw();
    }
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
  document.body.dataset.ready = "true";
}

boot(main);
