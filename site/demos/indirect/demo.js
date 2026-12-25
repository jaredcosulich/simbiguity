import { boot } from "../../js/boot.js";
import { pickExecutor } from "../../js/engines/bridge.js";
import { loadRender } from "../../js/engines/render.js";
import { SHOTS } from "../../js/indirect-bridge.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { createAutoPhotoMode, readPhotoUrlFlags } from "../../js/photo-mode.js";
import { isSoftwareExecutor } from "../../js/renderer-select.js";
import { FramePacer, startFrameLoop } from "../../js/webgl2-executor.js";
import { readGiOptsFromLocation } from "../../js/wgpu-gi-demo.js";
import { createGpuErrorRecovery } from "../flagship-room/gpu-error-recovery.js";
import { applyChandelierToggle, bindControls, pressedStates, syncControls } from "./controls.js";
import {
  createIndirectLoop,
  createIndirectRenderer,
  replayIndirectGovernor,
  syncIndirectQuality,
} from "./loop.js";
import { readoutText, telemetryReadoutText, writeReadouts, writeTelemetryReadouts } from "./readouts.js";
import {
  appendLampXToHash,
  governorReplayFromHash,
  hashFromState,
  lampXFromHash,
  renderScaleFromHash,
  stateFromHash,
} from "./state.js";

/** Lets `seconds` pass in the bridge's one-second chunks. */
function hold(view, seconds) {
  for (let left = seconds + 1e-9; left > 0; left -= 1) view.advance(Math.min(left, 1));
}

/** Updates the movable-lamp slider value and metre label in the toolbar. */
function syncLampSliderUi(slider, out, lampX) {
  if (slider) slider.value = String(lampX);
  if (out) out.textContent = `${lampX >= 0 ? "+" : ""}${lampX.toFixed(2)} m`;
}

/** Binds the lamp slider, shot/effect buttons, orbit controls, and hash listener. */
function wireIndirectInputs({
  canvas,
  lampSlider,
  lampOut,
  getView,
  getState,
  setLampX,
  updateHash,
  go,
  rebuild,
  renderer,
  photoMode,
  loop,
  onHashReload,
}) {
  lampSlider?.addEventListener("input", () => {
    renderer.cancelSettle();
    photoMode.notifyMotion();
    const nextLampX = Math.max(-1.5, Math.min(1.5, Number(lampSlider.value) || 0));
    setLampX(nextLampX);
    updateHash();
    getView().setLampX(nextLampX);
    syncLampSliderUi(lampSlider, lampOut, nextLampX);
    loop.noteLampMove();
  });

  bindControls(document, go, getState);
  bindOrbitZoom(canvas, getView, () => {
    renderer.cancelSettle();
    photoMode.notifyMotion();
    loop.noteMotion();
  });
  window.addEventListener("hashchange", () => {
    onHashReload();
    void rebuild();
  });
}

/** Rebuilds the Indirect WASM view from current state and syncs trace + settle. */
async function rebuildIndirectView({
  Indirect,
  exec,
  renderer,
  photoMode,
  loop,
  getView,
  setView,
  getState,
  getLampX,
  syncUi,
}) {
  const state = getState();
  const lampX = getLampX();
  renderer.cancelSettle();
  photoMode.notifyMotion();
  getView()?.free();
  const view = new Indirect({ shot: state.shot, effects: state.effects });
  setView(view);
  for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
  if (Math.abs(lampX) > 1e-4) view.setLampX(lampX);
  const lockedScale = renderScaleFromHash(location.hash, location.search);
  if (lockedScale !== null) view.setRenderScale(lockedScale);
  if (!state.light) {
    view.setLight(false);
    hold(view, state.t ?? 2);
  } else if (state.t !== null) {
    hold(view, state.t);
  }
  const govReplay = governorReplayFromHash(location.hash, location.search);
  const replayedMs = replayIndirectGovernor(view, govReplay);
  if (replayedMs > 0) renderer.setLastFrameMs(replayedMs);
  await renderer.syncTrace("full");
  await renderer.renderPacedFrame();
  if (replayedMs > 0) {
    renderer.setLastFrameMs(replayedMs);
    syncUi();
  }
  const after = view.readouts();
  loop.resetAfterRebuild(after.glow, govReplay);
  await renderer.startSettle(!state.effects.probes || Boolean(after.useProbeGi));
}

async function main() {
  const canvas = document.getElementById("view");
  const photoCanvas = document.getElementById("photo-view");
  const { Indirect } = await loadRender(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  let state = stateFromHash(location.hash);
  let lampX = lampXFromHash(location.hash, location.search);
  const exec = await pickExecutor(canvas, state.noFloat ? { floatTargets: false } : {});
  const cost = document.getElementById("r-cost");
  const lampSlider = document.getElementById("lamp-x");
  const lampOut = document.getElementById("lamp-x-val");
  const unsupported = document.getElementById("unsupported");

  let view = null;
  let loop = null;
  let livePausedForPhoto = false;
  const isForceProbes = () => readGiOptsFromLocation(location.search, location.hash).forceProbes;
  const photoFlags = readPhotoUrlFlags(location);
  const photoMode = createAutoPhotoMode({
    getView: () => view,
    photoCanvas,
    liveCanvas: canvas,
    doc: document,
    hudId: "r-photo",
    allowFallback: photoFlags.allowFallback,
    forceUnavailable: photoFlags.forceUnavailable,
    onPauseLive: () => { livePausedForPhoto = true; },
    onResumeLive: () => {
      livePausedForPhoto = false;
      loop?.markDirty();
    },
  });

  const errorRecovery = createGpuErrorRecovery({
    device: exec.device ?? null,
    onGpuError: (count) => {
      if (!view) return;
      const r = view.readouts();
      const ms = renderer.lastFrameMs();
      writeTelemetryReadouts(document, telemetryReadoutText(r, exec, ms, count), r, ms, count);
    },
    onRequestRedraw: () => { loop?.markDirty(); },
  });

  const syncUi = (readouts = null) => {
    if (!view) return;
    const r = readouts ?? syncIndirectQuality(exec, view, state, isForceProbes());
    const ms = renderer.lastFrameMs();
    const errs = errorRecovery.count();
    writeReadouts(document, readoutText(r));
    writeTelemetryReadouts(document, telemetryReadoutText(r, exec, ms, errs), r, ms, errs);
    syncControls(document, pressedStates(state, SHOTS));
    syncLampSliderUi(lampSlider, lampOut, lampX);
    return r;
  };

  const renderer = createIndirectRenderer({
    canvas,
    exec,
    unsupported,
    getView: () => view,
    getState: () => state,
    isForceProbes,
    onUiSync: syncUi,
    setGiSettled: (val) => { document.body.dataset.giSettled = val; },
  });

  loop = createIndirectLoop({
    getView: () => view,
    getState: () => state,
    renderer,
    errorRecovery,
    softwareIdleStop: isSoftwareExecutor(exec) && !globalThis.__browserBenchProbe,
    onCost: (ms) => {
      if (cost) cost.textContent = ms === null ? "–" : `${ms.toFixed(1)} ms`;
    },
  });

  const rebuild = () =>
    rebuildIndirectView({
      Indirect,
      exec,
      renderer,
      photoMode,
      loop,
      getView: () => view,
      setView: (v) => { view = v; },
      getState: () => state,
      getLampX: () => lampX,
      syncUi,
    });

  function updateHash() {
    const h = appendLampXToHash(hashFromState(state), lampX);
    history.replaceState(null, "", h || location.pathname + location.search);
  }

  function go(next) {
    renderer.cancelSettle();
    photoMode.notifyMotion();
    const before = state;
    state = { ...state, ...next };
    if ("light" in next && next.light !== before.light) state.t = null;
    updateHash();
    if (state.shot !== before.shot) {
      void rebuild();
      return;
    }
    if ("light" in next) {
      applyChandelierToggle(view, exec, state.light, renderer.syncTrace);
      loop.noteLightToggle(view.readouts().glow);
    }
    if ("effects" in next) {
      view.setEffects(state.effects);
      syncIndirectQuality(exec, view, state, isForceProbes());
      loop.noteEffectsChange();
    }
    syncUi();
    loop.markDirty();
  }

  wireIndirectInputs({
    canvas,
    lampSlider,
    lampOut,
    getView: () => view,
    getState: () => state,
    setLampX: (x) => { lampX = x; },
    updateHash,
    go,
    rebuild,
    renderer,
    photoMode,
    loop,
    onHashReload: () => {
      state = stateFromHash(location.hash);
      lampX = lampXFromHash(location.hash, location.search);
    },
  });
  globalThis.__simbiguityStepFrame = () => renderer.renderSyncFrame();
  await rebuild();

  const pacer = new FramePacer({ scaleLock: 1.0 });
  startFrameLoop((dt) => {
    if (!livePausedForPhoto) loop.tick(dt);
  }, pacer);

  document.body.dataset.ready = "true";
}

boot(main);
