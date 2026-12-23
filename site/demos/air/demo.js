import { boot } from "../../js/boot.js";
import { AIR_ROOMS } from "../../js/air-bridge.js";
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
  const { Air } = await loadRender(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  let state = stateFromHash(location.hash);
  const exec = await pickExecutor(canvas, {
    webglAttributes: { antialias: false, preserveDrawingBuffer: true },
    ...(state.noFloat ? { floatTargets: false } : {}),
  });
  let view = null;
  let dirty = true;

  function rebuild() {
    view?.free();
    view = new Air(state);
    for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
    // A held time (#t=…) steps the motes there once and keeps them still.
    if (state.t !== null) view.advance(state.t);
    writeReadouts(document, readoutText(view.readouts()));
    syncControls(document, pressedStates(state, AIR_ROOMS));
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
    // The motes drift on their own, so a room with motes redraws every
    // frame unless the time is held; otherwise only when something changed.
    const moving = state.t === null && view.readouts().motes > 0;
    if (moving) view.advance(dt);
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio * scale);
    const resized = canvas.width !== w || canvas.height !== h;
    if (!moving && !dirty && !resized) return false;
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
