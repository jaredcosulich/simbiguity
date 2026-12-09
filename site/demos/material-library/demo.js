import { boot } from "../../js/boot.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { loadCircuit3D } from "../../js/simbiguity-render.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { populateSelect, syncPanel } from "./panel.js";
import {
  ENVIRONMENTS, FOCUSES, MATERIALS, bridgeArgs, focusLabel, formatAgeLabel,
  hashFromState, materialLabel, stateFromHash,
} from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const { Gallery } = await loadCircuit3D(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  const exec = await WebGL2Executor.create(gl);
  await new Promise((resolve) => requestAnimationFrame(resolve));

  const picker = document.getElementById("material");
  populateSelect(document, picker, MATERIALS, materialLabel);
  const envPicker = document.getElementById("env");
  populateSelect(document, envPicker, ENVIRONMENTS, materialLabel);
  const focusPicker = document.getElementById("focus");
  populateSelect(document, focusPicker, FOCUSES, focusLabel);

  let state = stateFromHash(location.hash);
  let view = null;
  let clock = state.t;
  let last = null;

  function rebuild() {
    view?.free();
    view = new Gallery(bridgeArgs(state));
    for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    for (const t of view.textures()) exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    clock = state.t;
    render();
  }

  function draw() {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    view.setTime(clock);
    exec.execute(view.frame(w, h));
  }

  function render() {
    draw();
    syncPanel(document, state, view.readouts());
  }

  function go(next) {
    state = { ...state, ...next };
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    rebuild();
  }

  for (const b of document.querySelectorAll("[data-view]")) {
    b.addEventListener("click", () => go({ view: b.dataset.view }));
  }
  picker.addEventListener("change", () => go({ material: picker.value }));
  const ageSlider = document.getElementById("age");
  ageSlider.addEventListener("input", () => {
    document.getElementById("age-label").textContent = formatAgeLabel(ageSlider.value);
  });
  ageSlider.addEventListener("change", () => go({ age: Number(ageSlider.value) }));
  envPicker.addEventListener("change", () => go({ env: envPicker.value }));
  focusPicker.addEventListener("change", () => go({ focus: focusPicker.value }));
  document.getElementById("reseed").addEventListener("click", () => go({ seed: state.seed + 1 }));
  document.getElementById("pause").addEventListener("click", () => {
    state = { ...state, still: !state.still, t: Math.round(clock * 10) / 10 };
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    render();
  });

  bindOrbitZoom(canvas, () => view, draw);
  new ResizeObserver(draw).observe(canvas);
  window.addEventListener("hashchange", () => { state = stateFromHash(location.hash); rebuild(); });

  function tick(now) {
    if (!state.still && last !== null) {
      clock += Math.min(0.1, (now - last) / 1000);
      draw();
    }
    last = now;
    if (!state.still) {
      setTimeout(() => requestAnimationFrame(tick), 16);
    } else {
      requestAnimationFrame(tick);
    }
  }

  rebuild();
  requestAnimationFrame(tick);
  document.body.dataset.ready = "true";
}

boot(main);
