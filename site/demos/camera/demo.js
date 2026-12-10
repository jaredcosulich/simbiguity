import { boot } from "../../js/boot.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { loadCircuit3D } from "../../js/simbiguity-render.js";
import { FramePacer, WebGL2Executor, startFrameLoop } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, fillDials, syncControls } from "./controls.js";
import { readoutText, writeReadouts } from "./readouts.js";
import { gradingCode, hashFromState, stateFromHash } from "./state.js";
import { drawOrExplain } from "./unsupported.js";

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  const { Camera } = await loadCircuit3D(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  let state = stateFromHash(location.hash);
  const exec = await WebGL2Executor.create(gl, state.noFloat ? { floatTargets: false } : {});
  const pacer = new FramePacer();
  let view = null;
  let lastDaylight = null;
  let lastBloom = null;

  const dials = fillDials(document);

  function applyLens() {
    view.setLens({
      aperture: state.aperture,
      shutter: 1 / state.shutter,
      iso: state.iso,
      focus: state.focus,
      autofocus: state.autofocus,
      grading: gradingCode(state.grading),
    });
    if (state.autofocus) {
      const f = view.focusM();
      if (Number.isFinite(f)) state = { ...state, focus: Math.round(f * 100) / 100 };
    }
  }

  function rebuild() {
    if (!view || state.daylight !== lastDaylight || state.bloom !== lastBloom) {
      view?.free();
      view = new Camera({ ...state, shutter: 1 / state.shutter });
      for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
      lastDaylight = state.daylight;
      lastBloom = state.bloom;
    }
    applyLens();
    render();
  }

  let spinLoop = null;

  function sizeCanvas(scale = pacer.scale) {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio * scale);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    return [w, h];
  }

  function draw(scale = pacer.scale) {
    const [w, h] = sizeCanvas(scale);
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

  bindOrbitZoom(canvas, () => view, () => {
    if (state.autofocus) applyLens();
    render();
  });
  new ResizeObserver(() => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio * pacer.scale);
    if (view && (canvas.width !== w || canvas.height !== h)) draw();
  }).observe(canvas);
  window.addEventListener("hashchange", () => { state = stateFromHash(location.hash); rebuild(); });

  const spinEl = document.getElementById("spin");
  if (spinEl) {
    spinEl.addEventListener("change", (e) => {
      if (e.target.checked && !state.noFloat && exec.supportsHdr) {
        if (!spinLoop) {
          spinLoop = startFrameLoop((dt, scale) => {
            if (!view || dt <= 0) return false;
            view.step(Math.min(dt, 0.05));
            draw(scale);
            return true;
          }, pacer, { gpuTimer: exec.gpuTimer });
        }
      } else if (spinLoop) {
        spinLoop.stop();
        spinLoop = null;
      }
    });
  }

  rebuild();
  document.body.dataset.ready = "true";
}

boot(main);
