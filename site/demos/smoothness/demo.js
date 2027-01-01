import { boot } from "../../js/boot.js";
import { isSoftwareExecutor, pickExecutor } from "../../js/engines/bridge.js";
import { loadPhysics } from "../../js/engines/physics.js";
import { FramePacer, startFrameLoop } from "../../js/webgl2-executor.js";
import { bindControls, bindScaleControl, syncControls, syncScaleControl } from "./controls.js";
import {
  readoutElements,
  readoutText,
  textDue,
  viewportText,
  writeReadouts,
} from "./readouts.js";
import { smoothApi } from "./smooth.js";
import {
  hashWithScale,
  scaleFromHash,
  stateFromHash,
  timeFromHash,
  toggled,
} from "./state.js";

function displayDpr(exec) {
  const raw = window.devicePixelRatio || 1;
  return isSoftwareExecutor(exec) ? Math.min(raw, 1) : raw;
}

function advanceInitialFrames(view, exec, canvas, pacer, initialTimeSec, paused) {
  const vp = pacer.viewport(canvas.clientWidth, canvas.clientHeight, displayDpr(exec));
  if (canvas.width !== vp.displayWidth || canvas.height !== vp.displayHeight) {
    canvas.width = vp.displayWidth;
    canvas.height = vp.displayHeight;
  }
  view.setRenderScale(vp.scale);
  if (initialTimeSec !== null && initialTimeSec > 0) {
    // Advance simulation & drift deterministically while rendering the last
    // 16 frames through TAA/upscaling so moving trails and panning detail
    // reflect real live temporal accumulation.
    const stepDt = 1 / 60;
    const totalFrames = Math.max(1, Math.round(initialTimeSec / stepDt));
    const renderTail = Math.min(totalFrames, 16);
    const skipFrames = totalFrames - renderTail;
    view.set("paused", false);
    for (let i = 0; i < skipFrames; i++) view.frame(stepDt);
    for (let i = 0; i < renderTail; i++) {
      view.frame(stepDt);
      exec.execute(view.encode(vp.displayWidth, vp.displayHeight));
    }
    view.set("paused", paused);
    return vp;
  }
  if (vp.upscaling && paused) {
    // Accumulate jittered sub-pixel samples so deep-linked upscaled still
    // captures converge to native-resolution detail before idle suppression.
    for (let i = 0; i < 20; i++) {
      exec.execute(view.encode(vp.displayWidth, vp.displayHeight));
    }
  }
  return vp;
}

async function main() {
  const canvas = document.getElementById("view");
  const { bridge } = await loadPhysics(
    new URL("../../pkg/simbiguity_physics_wasm.wasm", import.meta.url),
  );
  const Smooth = smoothApi(bridge.exports);
  const exec = await pickExecutor(canvas, {});
  const view = new Smooth();
  for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);

  let state = stateFromHash(location.hash);
  let lockedScale = scaleFromHash(location.hash);
  const initialTime = timeFromHash(location.hash);
  const pacer = new FramePacer({
    scaleLock: lockedScale === "auto" ? null : lockedScale,
    governor: ({ costMs, intervalMs, gpuMs }) => view.stepResolution(costMs, intervalMs, gpuMs),
  });

  function updateHash() {
    const next = hashWithScale(state, lockedScale);
    history.replaceState(null, "", next || location.pathname + location.search);
  }

  function apply() {
    view.set("taa", state.taa);
    view.set("interpolate", state.interpolate);
    view.set("drift", state.drift);
    view.set("paused", state.paused);
    if (state.heavy) view.set("heavy", true);
    if (state.lens) view.setLens(state.lens.focal35mm, state.lens.ev100);
    pacer.setScaleLock(lockedScale);
    view.setRenderScale(pacer.scale);
    syncControls(document, state);
    syncScaleControl(document, lockedScale);
  }

  let frozenSnapshot = initialTime !== null && initialTime > 0 && state.paused;

  bindControls(document, (key) => {
    frozenSnapshot = false;
    // The heavy moment is a step up in work, not a stutter: start the
    // frame statistics over so they describe the new scene.
    if (key === "heavy") pacer.reset();
    state = toggled(state, key);
    updateHash();
    apply();
  });
  bindScaleControl(document, (nextScale) => {
    frozenSnapshot = false;
    lockedScale = nextScale;
    pacer.setScaleLock(lockedScale);
    view.setRenderScale(pacer.scale);
    updateHash();
    syncScaleControl(document, lockedScale);
    if (state.paused && !state.drift) {
      const vp = pacer.viewport(canvas.clientWidth, canvas.clientHeight, displayDpr(exec));
      exec.execute(view.encode(vp.displayWidth, vp.displayHeight));
      writeReadouts(out, {
        ...readoutText(view.readouts(), pacer.stats()),
        output: viewportText(vp),
      });
    }
  });
  apply();

  const out = readoutElements(document);
  const initialVp = advanceInitialFrames(view, exec, canvas, pacer, initialTime, state.paused);
  writeReadouts(out, {
    ...readoutText(view.readouts(), pacer.stats()),
    output: viewportText(initialVp),
  });

  let shown = 0;
  startFrameLoop((dt, scale) => {
    const vp = pacer.viewport(canvas.clientWidth, canvas.clientHeight, displayDpr(exec));
    if (frozenSnapshot && canvas.width === vp.displayWidth && canvas.height === vp.displayHeight) {
      return false;
    }
    frozenSnapshot = false;
    view.frame(dt);
    // Output canvas ALWAYS stays at native display resolution; in auto mode
    // Rust's `Look::step_resolution` already updated `scene.render_scale` via
    // `pacer`'s governor hook, and manual scale locks sync via `setRenderScale`.
    if (pacer.scaleLock !== null) {
      view.setRenderScale(scale);
    }
    if (textDue(performance.now(), shown)) {
      shown = performance.now();
      writeReadouts(out, {
        ...readoutText(view.readouts(), pacer.stats()),
        output: viewportText(vp),
      });
    }
    if (view.idle(vp.displayWidth, vp.displayHeight)) return false;
    if (canvas.width !== vp.displayWidth || canvas.height !== vp.displayHeight) {
      canvas.width = vp.displayWidth;
      canvas.height = vp.displayHeight;
    }
    exec.execute(view.encode(vp.displayWidth, vp.displayHeight));
  }, pacer, { gpuTimer: exec.gpuTimer ?? null });

  document.body.dataset.ready = "true";
}

boot(main);
