import { boot } from "../../js/boot.js";
import { loadWaves } from "../../js/engines/waves.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain } from "../camera/unsupported.js";
import { bindControls } from "./controls.js";
import { createSeaController, yieldTask } from "./controller.js";
import { stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const unsupported = document.getElementById("unsupported");
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });

  const initialState = stateFromHash(location.hash);
  const { waves } = await loadWaves(
    new URL("../../pkg/simbiguity_waves_wasm.wasm", import.meta.url),
  );
  const exec = await WebGL2Executor.create(gl, initialState.noFloat ? { floatTargets: false } : {});
  await yieldTask();

  const measureCanvas = () =>
    canvasSize(canvas.clientWidth, canvas.clientHeight, Math.min(window.devicePixelRatio || 1, 1.5));

  const ctrl = createSeaController({
    doc: document,
    canvas,
    unsupported,
    exec,
    waves,
    drawFrame: drawOrExplain,
    measureCanvas,
  });

  bindControls(document, {
    onPatch: (patch) => { void ctrl.applyParams(patch); },
    onPreset: (preset) => { void ctrl.selectPreset(preset); },
    onToggleWeather: () => { void ctrl.toggleWeather(); },
    onReset: () => { void ctrl.resetView(); },
  });

  bindOrbitZoom(canvas, () => ctrl, () => {
    if (ctrl.isFrozen()) ctrl.draw();
  });

  window.addEventListener("hashchange", () => { void ctrl.handleHashChange(); });

  await ctrl.initialize();
  document.body.dataset.ready = "true";

  new ResizeObserver(() => {
    const [w, h] = measureCanvas();
    if (canvas.width !== w || canvas.height !== h) ctrl.draw();
  }).observe(canvas);
}

boot(main);
