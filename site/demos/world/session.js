// session.js — Input bindings, URL hash sync, renderer label formatting, and
// browser bench hook registration for the "One walkable world" demo.

import { describeRendererBackend } from "../../js/renderer-select.js";
import { bindDragLook, bindWalkKeys, KEY_TURN_RAD_PER_SEC } from "../landscape/input.js";
import { bindControls, syncControls } from "./controls.js";
import { hashFromState, stateFromHash } from "./state.js";

/** Formats a clear HUD label naming WebGPU vs WebGL2 (and software fallback). */
export function rendererDisplayLabel(exec) {
  return describeRendererBackend(exec).label;
}

/**
 * Wires HUD controls, drag-look, WASD walk keys, `E` door shortcut, and hash
 * navigation against `world`, updating `getState`/`setState`.
 */
export function wireWorldSession({
  doc,
  win,
  canvas,
  world,
  getState,
  setState,
  onWalkInput,
  scheduleFrame,
}) {
  const writeHash = (nextState) => {
    const next = hashFromState(nextState);
    win.history.replaceState(null, "", next || win.location.pathname + win.location.search);
  };

  const applyDoorToggle = () => {
    const next = { ...getState(), doorOpen: !getState().doorOpen };
    setState(next);
    world.setDoor(next.doorOpen);
    syncControls(doc, next);
    writeHash(next);
    scheduleFrame();
  };

  bindControls(doc, {
    onHour: (hour) => {
      const next = { ...getState(), hour };
      setState(next);
      world.setHour(hour);
      syncControls(doc, next);
      writeHash(next);
      scheduleFrame();
    },
    onDoorToggle: applyDoorToggle,
    onPlace: (place) => {
      const next = { ...getState(), place };
      setState(next);
      world.setPlace(place);
      if (place === "doorway") world.step(0, 0, 1 / 60);
      syncControls(doc, next);
      writeHash(next);
      scheduleFrame();
    },
  });

  bindDragLook(canvas, (dYaw, dPitch) => {
    world.look(dYaw, dPitch);
    scheduleFrame();
  });
  bindWalkKeys(win, (input, dt) => {
    onWalkInput(input);
    if (input.turn !== 0) world.look(input.turn * KEY_TURN_RAD_PER_SEC * dt, 0);
    world.step(input.forward, input.strafe, dt);
    onWalkInput({ forward: 0, strafe: 0, turn: 0 });
    scheduleFrame();
  });
  win.addEventListener("keydown", (e) => {
    if (e.code === "KeyE" && e.target?.tagName !== "INPUT") {
      e.preventDefault();
      applyDoorToggle();
    }
  });
  win.addEventListener("hashchange", () => {
    const next = stateFromHash(win.location.hash);
    setState(next);
    world.setHour(next.hour);
    world.setDoor(next.doorOpen);
    world.setPlace(next.place);
    syncControls(doc, next);
    scheduleFrame();
  });
}

/** Exposes lightweight telemetry and scripted-walk hooks on `globalThis.__worldBench`. */
export function installWorldBench({ world, telemetry, scheduleFrame, drawFrameOnce }) {
  globalThis.__worldBench = {
    get firstFrameReadyMs() { return telemetry.firstFrameReadyMs; },
    get streamCompleteMs() { return telemetry.streamCompleteMs; },
    get streamSliceMaxMs() { return telemetry.streamSliceMaxMs; },
    isStreamDone: () => world.isStreamDone(),
    readouts: () => world.readouts(),
    setPlace: (p) => { world.setPlace(p); scheduleFrame(); },
    setDoor: (open) => { world.setDoor(open); scheduleFrame(); },
    setHour: (h) => { world.setHour(h); scheduleFrame(); },
    setPose: (x, z, yaw, pitch) => { world.setPose(x, z, yaw, pitch); scheduleFrame(); },
    step: (fwd, strafe, dt) => { world.step(fwd, strafe, dt); },
    drawNow: () => drawFrameOnce(),
  };
}
