import { boot } from "../../js/boot.js";
import { loadWalk } from "../../js/walk-bridge.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { afterSteps, fillPlaces, frameIntent, isWalkKey, NO_AUTO, placeHash, PUSH_KEY } from "./controls.js";
import { bindLook } from "./look.js";
import { readoutTexts, writeReadouts } from "./readouts.js";
import { hashFromState, PLACES, SETTLE_STEPS, STEP, stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const { Walk } = await loadWalk(new URL("../../pkg/simbiguity_walk_wasm.wasm", import.meta.url));
  const exec = await WebGL2Executor.create(gl);

  const walk = new Walk();
  for (const m of walk.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);

  /** Puts the walker where `state` says and replays its walk, step by step. */
  function apply(state) {
    const { x, y, z, yaw, pitch } = state.at;
    walk.resetProps();
    walk.setPose(x, y, z, yaw, pitch);
    setWet(state.wet ?? 0);
    walk.advance(0);
    if (state.push) walk.push();
    walk.setInput(state.walk, 0);
    for (let i = 0; i < state.steps; i++) walk.advance(STEP);
    walk.setInput(0, 0);
    if (state.then) {
      for (let i = 0; i < SETTLE_STEPS; i++) walk.advance(STEP);
      const t = state.then;
      walk.setPose(t.x, t.y, t.z, t.yaw, t.pitch);
      walk.advance(0);
    }
  }

  const wetInput = document.getElementById("wet");
  const wetOut = document.getElementById("wet-out");
  /** Sets the ramp's wetness and shows it on the slider. */
  function setWet(w) {
    walk.setRampWetness(w);
    wetInput.value = String(Math.round(w * 100));
    wetOut.textContent = `${Math.round(w * 100)} %`;
  }
  wetInput.addEventListener("input", () => setWet(Number(wetInput.value) / 100));
  document.getElementById("push").addEventListener("click", () => { walk.push(); canvas.focus(); });

  function draw() {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(walk.frame(w, h));
    writeReadouts(document, readoutTexts(walk.readouts(), walk.targetLabel()));
  }

  /** Writes the current pose to the URL hash, without adding history. */
  function remember() {
    const r = walk.readouts();
    const hash = hashFromState({ at: { x: r.x, y: r.y, z: r.z, yaw: r.yaw, pitch: r.pitch } });
    history.replaceState(null, "", hash || location.pathname + location.search);
  }

  // Keys held are read every frame; the walker always steps (so it can fall).
  const held = new Set();
  /** A place's walk being played: hold `forward` for `steps` more steps. */
  let auto = NO_AUTO;
  let last = 0;
  let idle = 0;
  function tick(now) {
    const dt = last ? Math.min(0.1, (now - last) / 1000) : STEP;
    last = now;
    const intent = frameIntent(held, auto);
    if (intent.turn) walk.look(intent.turn * dt, 0);
    walk.setInput(intent.forward, intent.strafe);
    auto = afterSteps(intent.auto, walk.advance(dt));
    draw();
    // Save the pose once things have settled.
    idle = held.size ? 0 : idle + 1;
    if (idle === 30) remember();
    requestAnimationFrame(tick);
  }

  canvas.tabIndex = 0;
  canvas.addEventListener("keydown", (e) => {
    if (e.code === PUSH_KEY) {
      e.preventDefault();
      if (!e.repeat) walk.push();
      return;
    }
    if (!isWalkKey(e.code)) return;
    e.preventDefault();
    held.add(e.code);
  });
  canvas.addEventListener("keyup", (e) => { held.delete(e.code); });
  canvas.addEventListener("blur", () => { held.clear(); });

  bindLook(canvas, (dYaw, dPitch) => walk.look(dYaw, dPitch));

  fillPlaces(document, document.getElementById("places"), PLACES, (place) => {
    apply({ at: place.at, walk: 0, steps: 0 });
    history.replaceState(null, "", placeHash(place));
    // Play the place's walk live: hold "forward" for its steps.
    auto = { forward: place.walk, steps: place.steps };
    canvas.focus();
  });
  document.getElementById("reset").addEventListener("click", () => {
    auto = NO_AUTO;
    apply(stateFromHash(""));
    history.replaceState(null, "", location.pathname + location.search);
    canvas.focus();
  });

  new ResizeObserver(draw).observe(canvas);
  window.addEventListener("hashchange", () => { apply(stateFromHash(location.hash)); draw(); });

  apply(stateFromHash(location.hash));
  draw();
  document.body.dataset.ready = "true";
  requestAnimationFrame(tick);
}

boot(main);
