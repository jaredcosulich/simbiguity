// demo.js — Entry point for the "One walkable world" demo.
// Pacing, input and texture streaming live here; all simulation, culling,
// exposure adaptation and staged streaming state live in Rust.

import { boot } from "../../js/boot.js";
import { loadRender } from "../../js/engines/render.js";
import { isSoftwareExecutor, pickExecutor } from "../../js/renderer-select.js";
import { drawOrExplainPaced } from "../camera/unsupported.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { KEY_TURN_RAD_PER_SEC } from "../landscape/input.js";
import { syncControls, writeReadouts } from "./controls.js";
import { installWorldBench, rendererDisplayLabel, wireWorldSession } from "./session.js";
import { stateFromHash } from "./state.js";
import {
  createBrowserStageTimers,
  runStreamSlice,
  startPostFirstFrameScans,
  uploadAllResources,
} from "./stream.js";

async function main() {
  const navStart = performance.now();
  const canvas = document.getElementById("view");
  const unsupported = document.getElementById("unsupported");

  let state = stateFromHash(location.hash);
  const [renderMod, exec] = await Promise.all([
    loadRender(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url)),
    pickExecutor(canvas, {
      webglAttributes: { antialias: false, preserveDrawingBuffer: true },
      ...(state.noFloat ? { floatTargets: false } : {}),
    }),
  ]);
  const rendererLabel = rendererDisplayLabel(exec);
  document.body.dataset.rendererLabel = rendererLabel;

  const measureCanvas = () => {
    const dpr = isSoftwareExecutor(exec) ? 1 : (window.devicePixelRatio || 1);
    return canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
  };

  const coreStart = performance.now();
  const world = new renderMod.World({ seed: state.seed, hour: state.hour });
  world.setDoor(state.doorOpen);
  world.setPlace(state.place);
  uploadAllResources(exec, world);
  const stageTimers = createBrowserStageTimers(performance.now() - coreStart);

  const telemetry = { firstFrameReadyMs: null, streamCompleteMs: null, streamSliceMaxMs: 0 };
  let drawPending = false;
  let drawInFlight = false;
  let rafId = 0;
  let lastTickTs = 0;
  let pendingWalk = { forward: 0, strafe: 0, turn: 0 };
  let prevEv100 = world.readouts().ev100;

  async function drawFrameOnce() {
    if (drawInFlight) { drawPending = true; return; }
    drawInFlight = true;
    try {
      do {
        drawPending = false;
        const [w, h] = measureCanvas();
        if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
        await drawOrExplainPaced(exec, world.frame(w, h), unsupported);
        const r = world.readouts();
        if (r.stageMs.core === 0 && stageTimers.core > 0) r.stageMs = { ...stageTimers };
        writeReadouts(document, r, rendererLabel);
        prevEv100 = r.ev100;
      } while (drawPending);
    } finally {
      drawInFlight = false;
    }
  }

  function scheduleFrame() {
    if (!rafId) rafId = requestAnimationFrame(tick);
  }

  async function tick(ts) {
    rafId = 0;
    const dt = lastTickTs > 0 ? Math.min(0.05, Math.max(0.004, (ts - lastTickTs) / 1000)) : 1 / 60;
    lastTickTs = ts;
    if (pendingWalk.turn !== 0) world.look(pendingWalk.turn * KEY_TURN_RAD_PER_SEC * dt, 0);
    world.step(pendingWalk.forward, pendingWalk.strafe, dt);
    pendingWalk = { forward: 0, strafe: 0, turn: 0 };

    if (!state.pauseStream && !world.isStreamDone()) {
      const { sliceMs, done } = runStreamSlice(world, stageTimers);
      if (sliceMs > telemetry.streamSliceMaxMs) telemetry.streamSliceMaxMs = sliceMs;
      if (done && telemetry.streamCompleteMs === null) {
        telemetry.streamCompleteMs = performance.now() - navStart;
      }
    }

    await drawFrameOnce();
    const keepGoing =
      (!state.pauseStream && !world.isStreamDone()) ||
      pendingWalk.forward !== 0 || pendingWalk.strafe !== 0 || pendingWalk.turn !== 0 ||
      Math.abs(world.readouts().ev100 - prevEv100) > 0.002;
    if (keepGoing) scheduleFrame();
    else lastTickTs = 0;
  }

  wireWorldSession({
    doc: document, win: window, canvas, world,
    getState: () => state,
    setState: (next) => { state = next; },
    onWalkInput: (input) => { pendingWalk = input; },
    scheduleFrame,
  });

  syncControls(document, state);
  await drawFrameOnce();
  telemetry.firstFrameReadyMs = performance.now() - navStart;
  document.body.dataset.ready = "true";

  installWorldBench({ world, telemetry, scheduleFrame, drawFrameOnce });
  new ResizeObserver(() => {
    const [w, h] = measureCanvas();
    if (canvas.width !== w || canvas.height !== h) scheduleFrame();
  }).observe(canvas);

  if (!state.pauseStream) {
    scheduleFrame();
    startPostFirstFrameScans(exec, world, scheduleFrame);
  }
}

boot(main);
