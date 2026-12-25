// The reaction-rates demo: loads the engine, runs the chosen scene at the
// chosen speed, and copies the two charts and the readouts the bridge builds
// onto the page.

import { boot } from "../../js/boot.js";
import { drawChart, makeChart } from "../../js/chart-canvas.js";
import { CHARTS, loadChemistry } from "../../js/engines/chemistry.js";
import { fillTable } from "../../js/table.js";
import { lampLabel, reactionRows, sourceRows } from "./readouts.js";
import {
  chooseScene,
  frameAdvance,
  hashFromState,
  preRunSlice,
  preRunSlices,
  sceneCode,
  speedOptions,
  stateFromHash,
} from "./state.js";

// Copies the bridge's readouts into the page's text, tables and lamp button.
function showReadouts(r, lamp) {
  document.getElementById("time").textContent = r.time;
  document.getElementById("axes").textContent = r.axes;
  document.getElementById("condition-axes").textContent = r.conditionAxes;
  document.getElementById("condition-name").textContent = r.condition.name;
  document.getElementById("condition-value").textContent = r.condition.value;
  fillTable(document.getElementById("reactions"), reactionRows(r), true);
  fillTable(document.getElementById("sources"), sourceRows(r));
  const label = lampLabel(r);
  lamp.hidden = label === null;
  if (label !== null) {
    lamp.textContent = label;
    lamp.setAttribute("aria-pressed", String(r.lamp === "on"));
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
  const chemistry = await loadChemistry(new URL("../../pkg/simbiguity_chemistry_wasm.wasm", import.meta.url));
  const progress = await makeChart("plot");
  const condition = await makeChart("condition-plot");
  const lamp = document.getElementById("lamp");
  const speedSelect = document.getElementById("speed");
  let state = stateFromHash(location.hash);
  let scene = null;

  const save = () => history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);

  function draw() {
    drawChart(progress, (width, height) => scene.chart(CHARTS.progress, width, height));
    drawChart(condition, (width, height) => scene.chart(CHARTS.condition, width, height));
    showReadouts(scene.readouts(), lamp);
  }

  function build() {
    scene?.free();
    scene = chemistry.scene(sceneCode(state.scene));
    scene.setLamp(state.lamp);
    showScene(state.scene);
    speedSelect.value = String(state.speed);
    for (const slice of preRunSlices(state.t, preRunSlice(state.scene))) scene.advance(slice);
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
  lamp.addEventListener("click", () => {
    state = { ...state, lamp: !state.lamp };
    scene.setLamp(state.lamp);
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
  const resize = new ResizeObserver(draw);
  resize.observe(progress.plot);
  resize.observe(condition.plot);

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
