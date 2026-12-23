// The flames demo: loads the chemistry engine, runs a candle or a lamp at
// the chosen speed, and copies the picture, the two charts and the readouts
// the bridge builds onto the page.

import { boot } from "../../js/boot.js";
import { drawChart, makeChart } from "../../js/chart-canvas.js";
import { FLAME_CHARTS, loadChemistry } from "../../js/engines/chemistry.js";
import { fillSelect, showReadouts, showScene } from "./page.js";
import {
  SPEEDS,
  chooseScene,
  frameAdvance,
  hashFromState,
  preRunSlice,
  preRunSlices,
  sceneCode,
  stateFromHash,
  wickOptions,
} from "./state.js";

async function main() {
  const chemistry = await loadChemistry(new URL("../../pkg/simbiguity_chemistry_wasm.wasm", import.meta.url));
  const picture = await makeChart("picture");
  const light = await makeChart("plot");
  const second = await makeChart("second-plot");
  const door = document.getElementById("door");
  const wickSelect = document.getElementById("wick");
  const wickLabel = document.getElementById("wick-label");
  const speedSelect = document.getElementById("speed");
  let state = stateFromHash(location.hash);
  let scene = null;

  const save = () => history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);

  function draw() {
    drawChart(picture, (width, height) => scene.chart(FLAME_CHARTS.picture, width, height));
    drawChart(light, (width, height) => scene.chart(FLAME_CHARTS.light, width, height));
    drawChart(second, (width, height) => scene.chart(FLAME_CHARTS.second, width, height));
    showReadouts(scene.readouts(), door, wickLabel);
  }

  function build() {
    scene?.free();
    scene = chemistry.flame(sceneCode(state.scene));
    scene.setDoor(state.door);
    if (state.scene === "lamp") scene.setWick(state.wick);
    if (state.lens) scene.setLens(state.lens.focal35mm, state.lens.ev100);
    showScene(state.scene);
    speedSelect.value = String(state.speed);
    wickSelect.value = String(state.wick);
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
  fillSelect(speedSelect, SPEEDS);
  fillSelect(wickSelect, wickOptions());
  speedSelect.addEventListener("change", () => {
    state = { ...state, speed: Number(speedSelect.value) };
    save();
  });
  wickSelect.addEventListener("change", () => {
    state = { ...state, wick: Number(wickSelect.value) };
    scene.setWick(state.wick);
    save();
    draw();
  });
  door.addEventListener("click", () => {
    state = { ...state, door: !state.door };
    scene.setDoor(state.door);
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
  for (const c of [picture, light, second]) resize.observe(c.plot);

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
