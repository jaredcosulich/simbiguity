import { boot } from "../../js/boot.js";
import { loadHouse } from "../../js/house-bridge.js";
import { FramePacer, WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import {
  BOB_METRES, doorButtonLabel, FEATURE_DOOR, hashFromState, moveFor, MOVE_KEYS, pushSample, readoutTexts, START,
  stateFromHash, toggleDoor, TURN_KEYS,
} from "./state.js";

/** Degrees of turn per CSS pixel dragged. */
const LOOK_DEG_PER_PX = 0.25;

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const { House } = await loadHouse(new URL("../../pkg/simbiguity_house_wasm.wasm", import.meta.url));
  const exec = await WebGL2Executor.create(gl);

  const view = new House();
  for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
  let state = stateFromHash(location.hash);
  let frameMs = [];
  const pacer = new FramePacer();
  const scaleEl = document.getElementById("r-scale");

  /** Writes `state` to the URL hash without adding a history entry. */
  function writeHash() {
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
  }

  function apply() {
    view.setPose(state.at.x, state.at.z, state.at.yaw, state.at.pitch);
    for (let i = 0; i < view.doorCount(); i++) view.setDoor(i, !state.closed.includes(i));
    view.setView(state.map ? "map" : "walk");
    view.setHeadBob(state.bob ? BOB_METRES : 0);
  }

  function draw(intervalMs = null) {
    const dpr = window.devicePixelRatio * pacer.scale;
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    const t0 = performance.now();
    const words = view.frame(w, h);
    const encMs = performance.now() - t0;
    frameMs = pushSample(frameMs, encMs);
    exec.execute(words);
    pacer.frame(performance.now() - t0, intervalMs, exec.lastGpuMs());
    show();
  }

  function show() {
    for (const [id, text] of Object.entries(readoutTexts(view.readouts(), frameMs))) {
      document.getElementById(id).textContent = text;
    }
    if (scaleEl) scaleEl.textContent = `${Math.round(pacer.scale * 100)} %`;
    const doorBtn = document.getElementById("door");
    doorBtn.textContent = doorButtonLabel(state.closed);
    doorBtn.setAttribute("aria-pressed", String(state.closed.includes(FEATURE_DOOR)));
    for (const b of document.querySelectorAll("[data-view]")) {
      b.setAttribute("aria-pressed", String((b.dataset.view === "map") === state.map));
    }
    document.getElementById("bob").setAttribute("aria-pressed", String(state.bob));
  }

  function remember() {
    const p = view.pose();
    state = { ...state, at: { x: p.x, z: p.z, yaw: p.yaw, pitch: p.pitch } };
    writeHash();
  }

  function go(next) {
    remember();
    state = { ...state, ...next };
    writeHash();
    apply();
    draw();
  }

  // Walking: keys held are stepped every animation frame.
  const held = new Set();
  let last = 0;
  function tick(now) {
    if (!held.size) {
      last = 0;
      remember();
      return;
    }
    const intervalMs = last ? now - last : null;
    const dt = last ? Math.min(0.1, intervalMs / 1000) : 1 / 60;
    last = now;
    const [f, s, turn] = moveFor(held, dt);
    if (turn) view.look(turn, 0);
    if (f || s) view.walk(f, s);
    draw(intervalMs);
    requestAnimationFrame(tick);
  }
  canvas.tabIndex = 0;
  canvas.addEventListener("keydown", (e) => {
    if (!MOVE_KEYS[e.code] && !TURN_KEYS[e.code]) return;
    e.preventDefault();
    const was = held.size;
    held.add(e.code);
    if (!was) requestAnimationFrame(tick);
  });
  canvas.addEventListener("keyup", (e) => { held.delete(e.code); });
  canvas.addEventListener("blur", () => { held.clear(); });

  // Looking: drag.
  let drag = null;
  canvas.addEventListener("pointerdown", (e) => {
    canvas.focus();
    drag = { x: e.clientX, y: e.clientY };
    canvas.setPointerCapture(e.pointerId);
  });
  canvas.addEventListener("pointerup", () => { drag = null; remember(); });
  canvas.addEventListener("pointermove", (e) => {
    if (!drag) return;
    view.look(-(e.clientX - drag.x) * LOOK_DEG_PER_PX, -(e.clientY - drag.y) * LOOK_DEG_PER_PX);
    drag = { x: e.clientX, y: e.clientY };
    draw();
  });

  document.getElementById("door").addEventListener("click", () => {
    go({ closed: toggleDoor(state.closed, FEATURE_DOOR) });
  });
  for (const b of document.querySelectorAll("[data-view]")) {
    b.addEventListener("click", () => go({ map: b.dataset.view === "map" }));
  }
  document.getElementById("bob").addEventListener("click", () => go({ bob: !state.bob }));
  document.getElementById("reset").addEventListener("click", () => {
    state = { ...state, at: { ...START } };
    writeHash();
    apply();
    draw();
  });

  apply();
  draw();
  document.body.dataset.ready = "true";

  new ResizeObserver(() => {
    const dpr = window.devicePixelRatio * pacer.scale;
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
    if (canvas.width !== w || canvas.height !== h) draw();
  }).observe(canvas);
  window.addEventListener("hashchange", () => { state = stateFromHash(location.hash); apply(); draw(); });
}

boot(main);
