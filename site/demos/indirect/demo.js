import { boot } from "../../js/boot.js";
import { pickExecutor } from "../../js/engines/bridge.js";
import { SHOTS } from "../../js/indirect-bridge.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { formatGiBackendLabel, readGiOptsFromLocation, settleDemoRtGi, syncDemoRtGi } from "../../js/wgpu-gi-demo.js";
import { loadRender } from "../../js/engines/render.js";
import { FramePacer, startFrameLoop } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain } from "../camera/unsupported.js";
import { bindControls, pressedStates, syncControls } from "./controls.js";
import { readoutText, writeReadouts } from "./readouts.js";
import { appendLampXToHash, hashFromState, lampXFromHash, stateFromHash } from "./state.js";

/** Lets `seconds` pass in the bridge's one-second chunks. */
function hold(view, seconds) {
  for (let left = seconds + 1e-9; left > 0; left -= 1) view.advance(Math.min(left, 1));
}

/** Sizes `canvas`, renders one Indirect frame, and refreshes the GI readout. */
function renderIndirectFrame(exec, view, canvas, unsupported, giEl) {
  const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  drawOrExplain(exec, view.frame(w, h), unsupported);
  if (giEl) giEl.textContent = formatGiBackendLabel(exec);
}

/** Updates the movable-lamp slider value and metre label in the toolbar. */
function syncLampSliderUi(slider, out, lampX) {
  if (slider) slider.value = String(lampX);
  if (out) out.textContent = `${lampX >= 0 ? "+" : ""}${lampX.toFixed(2)} m`;
}

async function main() {
  const canvas = document.getElementById("view");
  const { Indirect } = await loadRender(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  let state = stateFromHash(location.hash);
  let lampX = lampXFromHash(location.hash, location.search);
  const exec = await pickExecutor(canvas, state.noFloat ? { floatTargets: false } : {});
  const cost = document.getElementById("r-cost");
  const giEl = document.getElementById("r-gi");
  const lampSlider = document.getElementById("lamp-x");
  const lampOut = document.getElementById("lamp-x-val");
  const unsupported = document.getElementById("unsupported");
  let view = null;
  let dirty = true;
  let refitDirty = false;
  let settleLeft = 0;
  let costMs = null;

  const syncGiReadout = () => { if (giEl) giEl.textContent = formatGiBackendLabel(exec); };
  const sync = () => {
    writeReadouts(document, readoutText(view.readouts()));
    syncControls(document, pressedStates(state, SHOTS));
    syncLampSliderUi(lampSlider, lampOut, lampX);
    syncGiReadout();
  };
  const syncTrace = async (mode = "full") => {
    await syncDemoRtGi(exec, view, mode, { enabled: state.effects.probes });
    syncGiReadout();
  };
  const renderOneFrame = () => renderIndirectFrame(exec, view, canvas, unsupported, giEl);

  async function rebuild() {
    view?.free();
    view = new Indirect({ shot: state.shot, effects: state.effects });
    for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
    if (Math.abs(lampX) > 1e-4) view.setLampX(lampX);
    if (!state.light) {
      view.setLight(false);
      hold(view, state.t ?? 2);
    } else if (state.t !== null) {
      hold(view, state.t);
    }
    costMs = null;
    await syncTrace("full");
    sync();
    dirty = true;
    const ran = await settleDemoRtGi(exec, renderOneFrame);
    if (ran > 0) dirty = false;
  }

  function updateHash() {
    const h = appendLampXToHash(hashFromState(state), lampX);
    history.replaceState(null, "", h || location.pathname + location.search);
  }

  function go(next) {
    const before = state;
    state = { ...state, ...next };
    if ("light" in next && next.light !== before.light) state.t = null;
    updateHash();
    if (state.shot !== before.shot) {
      void rebuild();
      return;
    }
    if ("light" in next) {
      view.setLight(state.light);
      void syncTrace("refit");
      settleLeft = Math.max(settleLeft, 6);
    }
    if ("effects" in next) {
      view.setEffects(state.effects);
      if (exec.backend === "webgpu") {
        exec.setRtGiEnabled?.(state.effects.probes && !readGiOptsFromLocation(location.search, location.hash).forceProbes);
      }
      settleLeft = Math.max(settleLeft, 4);
    }
    sync();
    dirty = true;
  }

  lampSlider?.addEventListener("input", () => {
    lampX = Math.max(-1.5, Math.min(1.5, Number(lampSlider.value) || 0));
    updateHash();
    view.setLampX(lampX);
    refitDirty = true;
    syncLampSliderUi(lampSlider, lampOut, lampX);
    settleLeft = Math.max(settleLeft, 6);
    dirty = true;
  });

  bindControls(document, go, () => state);
  bindOrbitZoom(canvas, () => view, () => { dirty = true; });
  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    lampX = lampXFromHash(location.hash, location.search);
    void rebuild();
  });
  globalThis.__simbiguityStepFrame = () => renderOneFrame();
  await rebuild();

  startFrameLoop((dt, scale) => {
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
    if (!live && !dirty && !resized && settleLeft <= 0) return false;
    if (resized) { canvas.width = w; canvas.height = h; }
    dirty = false;
    if (refitDirty) {
      refitDirty = false;
      void syncTrace("refit");
    }
    if (settleLeft > 0) settleLeft -= 1;
    drawOrExplain(exec, view.frame(w, h), unsupported);
    syncGiReadout();
  }, new FramePacer());

  document.body.dataset.ready = "true";
}

boot(main);
