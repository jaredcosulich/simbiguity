import { boot } from "../../js/boot.js";
import {
  bindRecheckTierButton,
  effectiveDprForTier,
  resolveDeviceTier,
  shouldShowTouchControls,
} from "../../js/device-tier.js";
import { pickExecutor } from "../../js/engines/bridge.js";
import { loadWalk } from "../../js/engines/walk.js";
import { glFenceDone } from "../../js/gl-pace.js";
import { createInputLatencyTracker, publishLatencyProbe } from "../../js/input-latency.js";
import { bindTouchWalk } from "../../js/touch-walk.js";
import { createDemoTourController } from "../../js/tour-player.js";
import { FramePacer } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { fillPlaces, isWalkKey, placeHash, PUSH_KEY } from "./controls.js";
import { bindLook, LOOK_DEG_PER_PX } from "./look.js";
import { readoutTexts, writeReadouts } from "./readouts.js";
import { applyWalkState, createWalkLoop } from "./runner.js";
import { bindWalkSound } from "./sound.js";
import { hashFromState, PLACES, stateFromHash } from "./state.js";

function reportWalkGpuDone(exec, latencyTracker, token) {
  if (!token || token.inputs.length === 0) return;
  if (typeof exec.device?.queue?.onSubmittedWorkDone === "function") {
    exec.device.queue.onSubmittedWorkDone().then(
      () => latencyTracker.gpuDone(token, performance.now()),
      () => {},
    );
    return;
  }
  if (exec.gl) {
    glFenceDone(exec.gl, (tDone) => latencyTracker.gpuDone(token, tDone));
    return;
  }
  latencyTracker.gpuDone(token, performance.now());
}

function wireWalkControls({
  canvas,
  walk,
  loop,
  held,
  touchMove,
  tierInfo,
  wetInput,
  setWet,
  apply,
  draw,
  latencyTracker,
}) {
  wetInput.addEventListener("input", () => { setWet(Number(wetInput.value) / 100); loop.markDirty(); });
  document.getElementById("push").addEventListener("click", () => { walk.push(); loop.markDirty(); canvas.focus(); });

  canvas.tabIndex = 0;
  canvas.addEventListener("keydown", (e) => {
    if (e.code === PUSH_KEY) {
      e.preventDefault();
      latencyTracker.noteInput(e);
      if (!e.repeat) { walk.push(); loop.markDirty(); }
      return;
    }
    if (!isWalkKey(e.code)) return;
    e.preventDefault();
    latencyTracker.noteInput(e);
    held.add(e.code);
    loop.markUserMoved();
  });
  canvas.addEventListener("keyup", (e) => { held.delete(e.code); });
  canvas.addEventListener("blur", () => { held.clear(); });

  bindLook(
    canvas,
    (dYaw, dPitch) => { walk.look(dYaw, dPitch); loop.markUserMoved(); },
    { onInput: (e) => latencyTracker.noteInput(e) },
  );
  bindTouchWalk(canvas, {
    doc: document,
    lookRadPerPx: LOOK_DEG_PER_PX,
    visible: shouldShowTouchControls(tierInfo, window),
    onMove: (forward, strafe) => {
      touchMove.forward = forward;
      touchMove.strafe = strafe;
      if (forward !== 0 || strafe !== 0) loop.markUserMoved();
    },
    onLook: (dYaw, dPitch) => {
      walk.look(dYaw, dPitch);
      loop.markUserMoved();
    },
  });
  bindRecheckTierButton(document, { win: window });

  fillPlaces(document, document.getElementById("places"), PLACES, (place) => {
    apply({ at: place.at, walk: 0, steps: 0 });
    history.replaceState(null, "", placeHash(place));
    loop.setAuto({ forward: place.walk, steps: place.steps });
    canvas.focus();
  });
  document.getElementById("reset").addEventListener("click", () => {
    loop.resetAuto();
    apply(stateFromHash(""));
    history.replaceState(null, "", location.pathname + location.search);
    canvas.focus();
  });

  return createDemoTourController({
    tourUrl: new URL("./tour.json", import.meta.url),
    button: document.getElementById("tour"),
    cancelTarget: window,
    doc: document,
    search: location.search,
    applyPose: ([x, y, z, yawDeg, pitchDeg]) => {
      walk.setPose(x, y, z, yawDeg, pitchDeg);
      walk.advance(0);
    },
    renderFrame: () => { draw(); },
    onStart: () => {
      loop.resetAuto();
      loop.clearDirty();
    },
  });
}

async function main() {
  const canvas = document.getElementById("view");
  const [{ Walk }, exec] = await Promise.all([
    loadWalk(new URL("../../pkg/simbiguity_walk_wasm.wasm", import.meta.url)),
    pickExecutor(canvas, {
      webglAttributes: { antialias: true, preserveDrawingBuffer: true },
    }),
  ]);
  const tierInfo = await resolveDeviceTier({
    exec,
    doc: document,
    search: location.search,
    hash: location.hash,
  });

  const walk = new Walk();
  for (const m of walk.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
  for (const t of walk.textures()) exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);

  const wetInput = document.getElementById("wet");
  const wetOut = document.getElementById("wet-out");
  /** Sets the ramp's wetness and shows it on the slider. */
  function setWet(w) {
    walk.setRampWetness(w);
    wetInput.value = String(Math.round(w * 100));
    wetOut.textContent = `${Math.round(w * 100)} %`;
  }

  const apply = (state) => applyWalkState(walk, state, setWet);
  walk.setResolutionBounds?.(tierInfo.settings.minScale, tierInfo.settings.maxScale);
  const pacer = new FramePacer({
    minScale: tierInfo.settings.minScale,
    maxScale: tierInfo.settings.maxScale,
    governor: ({ costMs, intervalMs, gpuMs }) => walk.stepResolution(costMs, intervalMs, gpuMs),
  });
  const latencyTracker = createInputLatencyTracker();
  publishLatencyProbe(latencyTracker);
  const scaleEl = document.getElementById("r-scale");
  let latestLum = null;
  const rawStepExposure = walk.stepExposure.bind(walk);
  walk.stepExposure = (dt) => {
    if (latestLum && latestLum.rgb && typeof walk.stepExposureRgb === "function") {
      walk.stepExposureRgb(latestLum.rgb, dt);
    } else {
      rawStepExposure(dt);
    }
  };

  function draw(intervalMs = null) {
    const t0 = performance.now();
    // Output canvas ALWAYS stays at native display resolution; Rust's
    // `Look::step_resolution` drives internal `scene.render_scale` and TAA
    // upsamples back to native display pixels.
    const dpr = effectiveDprForTier(exec, window.devicePixelRatio, tierInfo.settings);
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    const token = latencyTracker.consume();
    exec.execute(walk.frame(w, h));
    reportWalkGpuDone(exec, latencyTracker, token);
    const lum = exec.readLuminanceReduction?.() ?? null;
    if (lum && lum.rgb && lum.rgb.length >= 3) {
      latestLum = lum;
    }
    const costMs = performance.now() - t0;
    pacer.frame(costMs, intervalMs, exec.lastGpuMs());
    writeReadouts(document, readoutTexts(walk.readouts(), walk.targetLabel()));
    const activeScale = walk.renderScale?.() ?? pacer.scale;
    if (scaleEl) scaleEl.textContent = `${Math.round(activeScale * 100)} %`;
    return costMs;
  }

  /** Writes the current pose to the URL hash, without adding history. */
  function remember() {
    const r = walk.readouts();
    const hash = hashFromState({ at: { x: r.x, y: r.y, z: r.z, yaw: r.yaw, pitch: r.pitch } });
    history.replaceState(null, "", hash || location.pathname + location.search);
  }

  const held = new Set();
  const touchMove = { forward: 0, strafe: 0 };
  const { onSoundFrame } = bindWalkSound({ walk, doc: document, canvas });
  const loop = createWalkLoop({
    walk,
    draw,
    remember,
    held,
    getTouchVector: () => touchMove,
    onSoundFrame,
    onVsync: (ts) => latencyTracker.vsync(ts),
  });
  const tourCtrl = wireWalkControls({
    canvas, walk, loop, held, touchMove, tierInfo, wetInput, setWet, apply, draw, latencyTracker,
  });

  apply(stateFromHash(location.hash));
  draw();
  loop.clearDirty();
  document.body.dataset.ready = "true";
  void tourCtrl.autoStartIfRequested();
  requestAnimationFrame(loop.tick);

  new ResizeObserver(() => {
    const dpr = effectiveDprForTier(exec, window.devicePixelRatio, tierInfo.settings);
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
    if (canvas.width !== w || canvas.height !== h) loop.markDirty();
  }).observe(canvas);
  window.addEventListener("hashchange", () => { apply(stateFromHash(location.hash)); draw(); });
}

boot(main);
