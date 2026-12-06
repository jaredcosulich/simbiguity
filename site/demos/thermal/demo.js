// The heat demo: loads the engine, runs the chosen scene at the chosen speed,
// and copies the chart and readouts the bridge builds onto the page.

import { boot } from "../../js/boot.js";
import { renderLabels } from "../../js/plot-labels.js";
import { loadThermal, ThermalScene } from "../../js/thermal-bridge.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { circuitRows, fillTable, gaugeRows, heaterLabel, probeRows } from "./readouts.js";
import {
  chooseScene,
  frameAdvance,
  hashFromState,
  preRunSlices,
  sceneCode,
  speedOptions,
  stateFromHash,
} from "./state.js";

// Copies the chart the bridge builds for the plot's current size onto the canvas.
function drawChart(plot, canvas, exec, scene) {
  const width = plot.clientWidth;
  const height = plot.clientHeight;
  if (width <= 0 || height <= 0) return;
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
  }
  const { meshes, commands, labels } = scene.chart(width, height);
  meshes.forEach((m, i) => exec.uploadMesh(i, m.vertices, m.indices));
  exec.execute(commands);
  renderLabels(plot, labels);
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
  const w = await loadThermal(new URL("../../pkg/simbiguity_thermal_wasm.wasm", import.meta.url));
  const plot = document.getElementById("plot");
  const canvas = plot.querySelector("canvas");
  // A held moment is drawn once, so keep the picture after it is shown.
  const exec = await WebGL2Executor.create(canvas.getContext("webgl2", { preserveDrawingBuffer: true }));
  const heater = document.getElementById("heater");
  const speedSelect = document.getElementById("speed");
  let state = stateFromHash(location.hash);
  let scene = null;

  const save = () => history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);

  function draw() {
    drawChart(plot, canvas, exec, scene);
    showReadouts(scene.readouts(), heater);
  }

  function build() {
    scene?.free();
    scene = new ThermalScene(w, sceneCode(state.scene));
    scene.setHeater(state.heater);
    showScene(state.scene);
    speedSelect.value = String(state.speed);
    for (const slice of preRunSlices(state.t)) scene.advance(slice);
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
  new ResizeObserver(draw).observe(plot);

  build();
  let last = performance.now();
  const frame = (now) => {
    const seconds = frameAdvance(state, (now - last) / 1000);
    last = now;
    if (seconds !== null) {
      scene.advance(seconds);
      draw();
    }
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
  document.body.dataset.ready = "true";
}

boot(main);
