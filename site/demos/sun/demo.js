import { boot } from "../../js/boot.js";
import { createFrameScheduler } from "../../js/frame-scheduler.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { loadRender } from "../../js/engines/render.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain } from "../camera/unsupported.js";
import { bindControls, bindHour, pressedStates, syncControls, syncHour } from "./controls.js";
import { readoutText, swatch, writeReadouts } from "./readouts.js";
import { CHOICES, hashFromState, stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  const { Sun } = await loadRender(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  let state = stateFromHash(location.hash);
  const exec = await WebGL2Executor.create(gl, state.noFloat ? { floatTargets: false } : {});
  const view = new Sun(state);
  for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
  const slider = document.getElementById("hour");

  function draw() {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    drawOrExplain(exec, view.frame(w, h), document.getElementById("unsupported"));
  }

  const scheduler = createFrameScheduler({ draw });

  function render(relight = true, immediate = false) {
    if (relight) view.set(state);
    if (immediate) draw();
    else scheduler.requestRedraw();
    const r = view.readouts();
    writeReadouts(document, readoutText(r));
    document.getElementById("swatch").style.background = swatch(r.color);
    syncHour(slider, document.getElementById("time"), state.hour);
    syncControls(document, pressedStates(state, CHOICES));
  }

  function go(next, { replace = true } = {}) {
    state = { ...state, ...next };
    if (replace) history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    render();
  }

  bindControls(document, Object.keys(CHOICES), go);
  bindHour(slider, go);

  bindOrbitZoom(canvas, () => view, () => scheduler.requestRedraw());
  render(false, true);
  document.body.dataset.ready = "true";

  new ResizeObserver(() => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) scheduler.requestRedraw();
  }).observe(canvas);
  window.addEventListener("hashchange", () => { state = stateFromHash(location.hash); render(); });
}

boot(main);
