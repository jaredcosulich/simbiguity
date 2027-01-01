// controls.js — DOM readout/button sync and walking/look input binding for
// the walkable house demo. Keeps `demo.js` focused on frame lifecycle.

import { bindRecheckTierButton, shouldShowTouchControls } from "../../js/device-tier.js";
import { surfaceOptionsChanged, } from "../../js/surface-controller.js";
import { surfaceOptionsFromHash } from "../../js/texture-assets.js";
import { bindTouchWalk, combineMoveVectors } from "../../js/touch-walk.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import {
  doorButtonLabel, FEATURE_DOOR, focusReadoutText, moveFor, MOVE_KEYS, readoutTexts,
  START, stateFromHash, toggleDoor, TURN_KEYS,
} from "./state.js";

/** Degrees of turn per CSS pixel dragged. */
export const LOOK_DEG_PER_PX = 0.25;

/** House walking speed (metres per second) matching `state.js`. */
const TOUCH_WALK_SPEED_MPS = 2.6;

/**
 * Updates every readout line, crosshair visibility, and toggle button pressed
 * state in `doc` from the current house view, page `state`, timing `frameMs`,
 * and render `scale`.
 */
export function syncHouseUi(doc, view, state, frameMs, scale) {
  for (const [id, text] of Object.entries(readoutTexts(view.readouts(), frameMs))) {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  }
  const scaleEl = doc.getElementById("r-scale");
  if (scaleEl) scaleEl.textContent = `${Math.round(scale * 100)} %`;
  const focusEl = doc.getElementById("r-focus");
  if (focusEl) focusEl.textContent = focusReadoutText(view.focusM(), state.af);
  const crosshairEl = doc.getElementById("crosshair");
  if (crosshairEl) crosshairEl.hidden = state.map || !state.af;
  const afBtn = doc.getElementById("af");
  if (afBtn) afBtn.setAttribute("aria-pressed", String(state.af));
  const doorBtn = doc.getElementById("door");
  if (doorBtn) {
    doorBtn.textContent = doorButtonLabel(state.closed);
    doorBtn.setAttribute("aria-pressed", String(state.closed.includes(FEATURE_DOOR)));
  }
  for (const b of doc.querySelectorAll("[data-view]")) {
    b.setAttribute("aria-pressed", String((b.dataset.view === "map") === state.map));
  }
  const bobBtn = doc.getElementById("bob");
  if (bobBtn) bobBtn.setAttribute("aria-pressed", String(state.bob));
  const activeTex = state.textures === "legacy" ? "legacy" : "scanned";
  for (const b of doc.querySelectorAll("[data-textures]")) {
    b.setAttribute("aria-pressed", String(b.dataset.textures === activeTex));
  }
  for (const b of doc.querySelectorAll("[data-seed]")) {
    b.setAttribute("aria-pressed", String(Number(b.dataset.seed) === state.seed));
  }
}

/**
 * Binds WASD/arrow walking keys and pointer-drag look controls onto `canvas`.
 * Accepts optional `getTouchVector` so multi-touch thumb-stick movement combines
 * cleanly with keyboard axes and shares the same animation loop.
 */
export function bindWalkLookInput(
  canvas,
  view,
  { draw, remember, getTouchVector = null, requestFrame = (cb) => globalThis.requestAnimationFrame(cb) },
) {
  const held = new Set();
  let last = 0;
  let running = false;
  const hasTouch = () => {
    const t = getTouchVector?.();
    return Boolean(t && (t.forward !== 0 || t.strafe !== 0));
  };
  function tick(now) {
    if (!held.size && !hasTouch()) {
      last = 0;
      running = false;
      remember();
      return;
    }
    const intervalMs = last ? now - last : null;
    const dt = last ? Math.min(0.1, intervalMs / 1000) : 1 / 60;
    last = now;
    const [kf, ks, turn] = moveFor(held, dt);
    const t = getTouchVector?.();
    const stepM = TOUCH_WALK_SPEED_MPS * dt;
    const [normF, normS] = combineMoveVectors(
      stepM > 0 ? kf / stepM : 0,
      stepM > 0 ? ks / stepM : 0,
      t?.forward ?? 0,
      t?.strafe ?? 0,
    );
    const f = normF * stepM;
    const s = normS * stepM;
    if (turn) view.look(turn, 0);
    if (f || s) view.walk(f, s);
    view.stepExposure?.(dt);
    draw(intervalMs);
    requestFrame(tick);
  }
  const kick = () => {
    if (!running) {
      running = true;
      requestFrame(tick);
    }
  };
  canvas.tabIndex = 0;
  canvas.addEventListener("keydown", (e) => {
    if (!MOVE_KEYS[e.code] && !TURN_KEYS[e.code]) return;
    e.preventDefault();
    held.add(e.code);
    kick();
  });
  canvas.addEventListener("keyup", (e) => { held.delete(e.code); });
  canvas.addEventListener("blur", () => { held.clear(); });

  let drag = null;
  canvas.addEventListener("pointerdown", (e) => {
    if (e.pointerType === "touch") return;
    canvas.focus();
    drag = { x: e.clientX, y: e.clientY };
    canvas.setPointerCapture(e.pointerId);
  });
  canvas.addEventListener("pointerup", (e) => {
    if (e.pointerType === "touch") return;
    drag = null;
    remember();
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!drag || e.pointerType === "touch") return;
    view.look(-(e.clientX - drag.x) * LOOK_DEG_PER_PX, -(e.clientY - drag.y) * LOOK_DEG_PER_PX);
    drag = { x: e.clientX, y: e.clientY };
    draw();
  });

  return { kick };
}

/**
 * Wires the house panel's door, view-mode, head-bob, autofocus, and reset buttons.
 */
export function bindHouseControls(doc, { onDoor, onView, onBob, onAf, onSound, onTextures, onSeed, onReset }) {
  doc.getElementById("door")?.addEventListener("click", onDoor);
  for (const b of doc.querySelectorAll("[data-view]")) {
    b.addEventListener("click", () => onView(b.dataset.view === "map"));
  }
  for (const b of doc.querySelectorAll("[data-textures]")) {
    b.addEventListener("click", () => onTextures?.(b.dataset.textures === "legacy" ? "legacy" : "scanned"));
  }
  for (const b of doc.querySelectorAll("[data-seed]")) {
    b.addEventListener("click", () => onSeed?.(Number(b.dataset.seed)));
  }
  const soundBtn = doc.getElementById("sound");
  soundBtn?.addEventListener("click", () => {
    void Promise.resolve(onSound?.()).then((active) => {
      if (typeof active === "boolean") soundBtn.setAttribute("aria-pressed", String(active));
    });
  });
  doc.getElementById("bob")?.addEventListener("click", onBob);
  doc.getElementById("af")?.addEventListener("click", onAf);
  doc.getElementById("reset")?.addEventListener("click", onReset);
}

/** Minimum EV drift required before software-WebGL house views trigger a redraw. */
export const HOUSE_EXPOSURE_REDRAW_EV = 0.02;

/**
 * Creates a throttled requestAnimationFrame eye-adaptation loop for the house
 * view. Steps `view.stepExposure(dt)` every frame, only re-rendering when EV
 * drifts by at least `HOUSE_EXPOSURE_REDRAW_EV` to avoid stalling software WebGL.
 */
export function createExposureLoop(
  view,
  draw,
  { now = () => performance.now(), requestFrame = requestAnimationFrame } = {},
) {
  let running = false;
  let last = 0;
  let lastDrawnEv = NaN;

  function tick(ts) {
    const dt = Math.min(0.1, Math.max(0, (ts - last) / 1000));
    last = ts;
    if (dt > 0) {
      const beforeEv = view.readouts().ev100;
      view.stepExposure(dt);
      const afterEv = view.readouts().ev100;
      if (Math.abs(afterEv - lastDrawnEv) >= HOUSE_EXPOSURE_REDRAW_EV) {
        draw(dt * 1000);
        lastDrawnEv = afterEv;
      }
      if (Math.abs(afterEv - beforeEv) > 5e-4) {
        requestFrame(tick);
        return;
      }
    }
    running = false;
  }

  return {
    kick() {
      lastDrawnEv = view.readouts().ev100;
      if (running) return;
      running = true;
      last = now();
      requestFrame(tick);
    },
    isRunning() {
      return running;
    },
  };
}

/**
 * Wires house walking/look input, multi-touch thumb-stick controls, panel
 * buttons, re-check tier button, resize observer, and hashchange handling.
 */
export function wireHouseInteractions({
  doc,
  win,
  canvas,
  viewProxy,
  tierInfo,
  pacer,
  surfaces,
  defaultMaxMip,
  getEffectiveDpr,
  getState,
  setState,
  writeHash,
  apply,
  remember,
  go,
  rebuildForSeed,
  draw,
  requestRedraw,
  kickExposureLoop,
  onSound = null,
  onMotion = null,
  onMotionEnd = null,
  ResizeObserverImpl = globalThis.ResizeObserver,
}) {
  const touchMove = { forward: 0, strafe: 0 };
  const walkInput = bindWalkLookInput(canvas, viewProxy, {
    draw: () => {
      onMotion?.();
      requestRedraw();
    },
    getTouchVector: () => touchMove,
    remember: () => {
      onMotion?.();
      remember();
      kickExposureLoop();
      onMotionEnd?.();
    },
  });
  bindTouchWalk(canvas, {
    doc,
    lookRadPerPx: LOOK_DEG_PER_PX,
    visible: shouldShowTouchControls(tierInfo, win),
    onMove: (forward, strafe) => {
      touchMove.forward = forward;
      touchMove.strafe = strafe;
      if (forward !== 0 || strafe !== 0) walkInput.kick();
    },
    onLook: (dYaw, dPitch) => {
      onMotion?.();
      viewProxy.look(dYaw, dPitch);
      requestRedraw();
    },
  });
  bindRecheckTierButton(doc, { win });
  bindHouseControls(doc, {
    onDoor: () => void go({ closed: toggleDoor(getState().closed, FEATURE_DOOR) }),
    onView: (map) => void go({ map }),
    onBob: () => void go({ bob: !getState().bob }),
    onAf: () => void go({ af: !getState().af }),
    onSound,
    onTextures: (mode) => void surfaces.applyMode(mode),
    onSeed: (seed) => void go({ seed }),
    onReset: async () => {
      onMotion?.();
      setState({ ...getState(), at: { ...START } });
      writeHash();
      apply();
      await draw();
      kickExposureLoop();
      onMotionEnd?.();
    },
  });
  if (ResizeObserverImpl) {
    new ResizeObserverImpl(() => {
      const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, getEffectiveDpr());
      if (canvas.width !== w || canvas.height !== h) requestRedraw();
    }).observe(canvas);
  }
  win.addEventListener("hashchange", () => {
    const loc = win.location ?? globalThis.location;
    const prevSeed = getState().seed;
    const nextState = stateFromHash(loc.hash || loc.search.replace(/^\?/, "#"));
    setState(nextState);
    const nextSurface = surfaceOptionsFromHash(loc.hash, loc.search, defaultMaxMip);
    const changed = surfaceOptionsChanged(surfaces.getOptions(), nextSurface);
    if (nextState.seed !== prevSeed) {
      if (changed) surfaces.setOptions(nextSurface);
      void rebuildForSeed(nextState.seed);
      return;
    }
    onMotion?.();
    apply();
    if (changed) void surfaces.applyMode(nextSurface);
    else requestRedraw();
    onMotionEnd?.();
  });
}
