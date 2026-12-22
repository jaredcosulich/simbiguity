import { boot } from "../../js/boot.js";
import { pickExecutor } from "../../js/engines/bridge.js";
import { createFrameScheduler } from "../../js/frame-scheduler.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { loadRender } from "../../js/engines/render.js";
import { FramePacer, startFrameLoop } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, fillDials, syncControls } from "./controls.js";
import { readoutText, writeReadouts } from "./readouts.js";
import { gradingCode, hashFromState, modeCode, stateFromHash } from "./state.js";
import { drawOrExplain } from "./unsupported.js";

async function main() {
  const canvas = document.getElementById("view");
  const { Camera } = await loadRender(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  let state = stateFromHash(location.hash);
  const exec = await pickExecutor(canvas, state.noFloat ? { floatTargets: false } : {});
  const pacer = new FramePacer();
  let view = null;
  let lastDaylight = null;
  let lastBloom = null;

  const dials = fillDials(document);

  function applyLens() {
    view.setMode(modeCode(state.mode));
    view.setBlades(state.blades ?? 9);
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

  function rebuild(immediate = false) {
    if (!view || state.daylight !== lastDaylight || state.bloom !== lastBloom) {
      view?.free();
      view = new Camera({ ...state, shutter: 1 / state.shutter });
      for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
      lastDaylight = state.daylight;
      lastBloom = state.bloom;
    }
    applyLens();
    if (immediate) render();
    else scheduler.requestRedraw();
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
    const metered = view.metered();
    writeReadouts(document, readoutText(view.readouts(), state, metered));
    syncControls(document, dials, state, metered);
  }

  function go(next) {
    state = { ...state, ...next };
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    rebuild();
  }

  const scheduler = createFrameScheduler({ draw: render });

  bindControls(document, dials, go);

  bindOrbitZoom(canvas, () => view, () => {
    if (state.autofocus) applyLens();
    scheduler.requestRedraw();
  });
  new ResizeObserver(() => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio * pacer.scale);
    if (view && (canvas.width !== w || canvas.height !== h)) scheduler.requestRedraw();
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

  rebuild(true);
  document.body.dataset.ready = "true";
}

boot(main);
