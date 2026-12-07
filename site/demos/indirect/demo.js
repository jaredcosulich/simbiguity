import { boot } from "../../js/boot.js";
import { SHOTS } from "../../js/indirect-bridge.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { loadCircuit3D } from "../../js/simbiguity-render.js";
import { FramePacer, WebGL2Executor, startFrameLoop } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain } from "../camera/unsupported.js";
import { bindControls, pressedStates, syncControls } from "./controls.js";
import { readoutText, writeReadouts } from "./readouts.js";
import { hashFromState, stateFromHash } from "./state.js";

/** Lets `seconds` pass in the bridge's one-second chunks. */
function hold(view, seconds) {
  for (let left = seconds + 1e-9; left > 0; left -= 1) view.advance(Math.min(left, 1));
}

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  const { Indirect } = await loadCircuit3D(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  let state = stateFromHash(location.hash);
  const exec = await WebGL2Executor.create(gl, state.noFloat ? { floatTargets: false } : {});
  const cost = document.getElementById("r-cost");
  let view = null;
  let dirty = true;
  let costMs = null;

  function sync() {
    writeReadouts(document, readoutText(view.readouts()));
    syncControls(document, pressedStates(state, SHOTS));
  }

  function rebuild() {
    view?.free();
    // The view starts with the chandelier on and its probes settled.
    view = new Indirect({ shot: state.shot, effects: state.effects });
    for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
    // Off: switch it off and let the room settle, or hold it at #t=….
    if (!state.light) {
      view.setLight(false);
      hold(view, state.t ?? 2);
    } else if (state.t !== null) {
      hold(view, state.t);
    }
    costMs = null;
    sync();
    dirty = true;
  }

  function go(next) {
    const before = state;
    state = { ...state, ...next };
    // Flipping the switch runs time live from there.
    if ("light" in next && next.light !== before.light) state.t = null;
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    if (state.shot !== before.shot) {
      rebuild();
      return;
    }
    if ("light" in next) view.setLight(state.light);
    if ("effects" in next) view.setEffects(state.effects);
    sync();
    dirty = true;
  }

  bindControls(document, go, () => state);
  bindOrbitZoom(canvas, () => view, () => { dirty = true; });
  window.addEventListener("hashchange", () => { state = stateFromHash(location.hash); rebuild(); });
  rebuild();

  const unsupported = document.getElementById("unsupported");
  startFrameLoop((dt, scale) => {
    // Live time: the filaments and the probes move every frame. A held
    // time (#t=…) keeps the picture still.
    const live = state.t === null;
    if (live) {
      const t0 = performance.now();
      view.advance(dt);
      const ms = performance.now() - t0;
      costMs = costMs === null ? ms : costMs * 0.95 + ms * 0.05;
      sync();
    }
    cost.textContent = costMs === null ? "–" : `${costMs.toFixed(1)} ms`;
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio * scale);
    const resized = canvas.width !== w || canvas.height !== h;
    if (!live && !dirty && !resized) return false;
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
