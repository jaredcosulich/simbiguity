import { boot } from "../../js/boot.js";
import { NIGHT_MODES } from "../../js/night-bridge.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { loadRender } from "../../js/engines/render.js";
import { FramePacer, startFrameLoop } from "../../js/frame-pacer.js";
import { pickExecutor } from "../../js/renderer-select.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain } from "../camera/unsupported.js";
import { bindControls, pressedStates, syncControls } from "./controls.js";
import { readoutText, writeReadouts } from "./readouts.js";
import { hashFromState, stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const { Night } = await loadRender(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  let state = stateFromHash(location.hash);
  const exec = await pickExecutor(canvas, {
    webglAttributes: { antialias: false, preserveDrawingBuffer: true },
    ...(state.noFloat ? { floatTargets: false } : {}),
  });
  let view = null;
  let dirty = true;

  function rebuild() {
    view?.free();
    view = new Night(state);
    for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
    // A held time (#t=…) adapts the eye that far once and keeps it there.
    if (state.mode === "hall" && state.t !== null) view.advance(state.t, true);
    writeReadouts(document, readoutText(view.readouts()));
    syncControls(document, pressedStates(state, NIGHT_MODES), state.lux);
    dirty = true;
  }

  function go(next) {
    state = { ...state, ...next };
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    rebuild();
  }

  bindControls(document, go);
  bindOrbitZoom(canvas, () => view, () => { dirty = true; });
  window.addEventListener("hashchange", () => { state = stateFromHash(location.hash); rebuild(); });
  rebuild();

  const unsupported = document.getElementById("unsupported");
  startFrameLoop((dt, scale) => {
    // Walking into the dark, the eye keeps adapting, so the room redraws
    // every frame unless the time is held; otherwise only on a change.
    const adapting = state.mode === "hall" && state.t === null;
    if (adapting) {
      view.advance(dt);
      writeReadouts(document, readoutText(view.readouts()));
    }
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio * scale);
    const resized = canvas.width !== w || canvas.height !== h;
    if (!adapting && !dirty && !resized) return false;
    if (resized) {
      canvas.width = w;
      canvas.height = h;
    }
    dirty = false;
    drawOrExplain(exec, view.frame(w, h), unsupported);
  }, new FramePacer());

  document.body.dataset.ready = "true";
}

boot(main);
