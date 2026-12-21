import { boot } from "../../js/boot.js";
import { pickExecutor } from "../../js/engines/bridge.js";
import { createFrameScheduler } from "../../js/frame-scheduler.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { loadRender } from "../../js/engines/render.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain } from "../camera/unsupported.js";
import { ROOMS } from "../../js/shadows-bridge.js";
import { bindControls, pressedStates, syncControls } from "./controls.js";
import { readoutText, writeReadouts } from "./readouts.js";
import { SIZE_LABELS, hashFromState, stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const { Shadows } = await loadRender(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  let state = stateFromHash(location.hash);
  const exec = await pickExecutor(canvas, state.noFloat ? { floatTargets: false } : {});
  let view = null;

  function rebuild() {
    view?.free();
    view = new Shadows(state);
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
    writeReadouts(document, readoutText(view.readouts()));
    syncControls(document, pressedStates(state, ROOMS, SIZE_LABELS.length));
  }

  function go(next) {
    state = { ...state, ...next };
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    rebuild();
  }

  const scheduler = createFrameScheduler({ draw });

  bindControls(document, go);

  bindOrbitZoom(canvas, () => view, () => scheduler.requestRedraw());
  new ResizeObserver(() => scheduler.requestRedraw()).observe(canvas);
  window.addEventListener("hashchange", () => { state = stateFromHash(location.hash); rebuild(); });

  rebuild();
  document.body.dataset.ready = "true";
}

boot(main);
