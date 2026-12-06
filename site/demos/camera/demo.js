import { boot } from "../../js/boot.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { loadCircuit3D } from "../../js/simbiguity-render.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, fillDials, syncControls } from "./controls.js";
import { readoutText, writeReadouts } from "./readouts.js";
import { hashFromState, stateFromHash } from "./state.js";
import { drawOrExplain } from "./unsupported.js";

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  const { Camera } = await loadCircuit3D(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  let state = stateFromHash(location.hash);
  const exec = await WebGL2Executor.create(gl, state.noFloat ? { floatTargets: false } : {});
  let view = null;

  const dials = fillDials(document);

  function rebuild() {
    view?.free();
    view = new Camera({ ...state, shutter: 1 / state.shutter });
    for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
    render();
  }

  function draw() {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    drawOrExplain(exec, view.frame(w, h), document.getElementById("unsupported"));
  }

  function render() {
    draw();
    writeReadouts(document, readoutText(view.readouts(), state));
    syncControls(document, dials, state);
  }

  function go(next) {
    state = { ...state, ...next };
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    rebuild();
  }

  bindControls(document, dials, go);

  bindOrbitZoom(canvas, () => view, draw);
  new ResizeObserver(draw).observe(canvas);
  window.addEventListener("hashchange", () => { state = stateFromHash(location.hash); rebuild(); });

  rebuild();
  document.body.dataset.ready = "true";
}

boot(main);
