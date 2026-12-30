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
import {
  airExecutorOptions,
  createBootTimer,
  scheduleDeferredPrewarm,
} from "./startup.js";
import { hashFromState, stateFromHash } from "./state.js";

async function main() {
  const timer = createBootTimer();
  timer.mark("air:boot-start");

  const canvas = document.getElementById("view");
  let state = stateFromHash(location.hash);

  // Start WASM bridge load and GPU executor setup (with scoped shader/pipeline prewarm) in parallel.
  timer.mark("air:bridge-start");
  const bridgePromise = loadRender(
    new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url),
  ).then((api) => {
    timer.mark("air:bridge-end");
    timer.measure("air:bridge", "air:bridge-start", "air:bridge-end");
    return api;
  });

  timer.mark("air:executor-start");
  const execPromise = pickExecutor(canvas, airExecutorOptions(state)).then((ex) => {
    timer.mark("air:executor-end");
    timer.measure("air:executor", "air:executor-start", "air:executor-end");
    return ex;
  });

  const [{ Air }, exec] = await Promise.all([bridgePromise, execPromise]);
  let view = null;
  let dirty = true;

  function rebuild(recordTimings = false) {
    view?.free();
    if (recordTimings) timer.mark("air:view-start");
    view = new Air(state);
    if (recordTimings) {
      timer.mark("air:view-end");
      timer.measure("air:view", "air:view-start", "air:view-end");
      timer.mark("air:mesh-upload-start");
    }
    for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
    if (recordTimings) {
      timer.mark("air:mesh-upload-end");
      timer.measure("air:mesh-upload", "air:mesh-upload-start", "air:mesh-upload-end");
    }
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
  rebuild(true);

  // Encode frame 0 on CPU while WebGPU async pipeline compilation finishes,
  // then await prewarm so the first draw never double-compiles synchronously.
  const unsupported = document.getElementById("unsupported");
  const [initW, initH] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
  canvas.width = initW;
  canvas.height = initH;
  const firstWords = view.frame(initW, initH);

  if (typeof exec.waitForPrewarm === "function") {
    timer.mark("air:prewarm-wait-start");
    await exec.waitForPrewarm();
    timer.mark("air:prewarm-wait-end");
    timer.measure("air:prewarm-wait", "air:prewarm-wait-start", "air:prewarm-wait-end");
  }

  timer.mark("air:first-frame-start");
  drawOrExplain(exec, firstWords, unsupported);
  dirty = false;
  timer.mark("air:first-frame-end");
  timer.measure("air:first-frame", "air:first-frame-start", "air:first-frame-end");

  timer.mark("air:ready");
  timer.measure("air:boot-total", "air:boot-start", "air:ready");
  if (typeof globalThis.window === "object" && globalThis.window) {
    globalThis.window.__airBootTimings = timer.timings;
  }
  document.body.dataset.ready = "true";

  // Quietly warm the other rooms' pipelines after the first picture is on screen
  // so room switches never stall on shader compilation.
  void scheduleDeferredPrewarm(exec, state);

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
}

boot(main);
