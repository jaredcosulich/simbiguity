import { boot } from "../../js/boot.js";
import { OBSCURA_SKIES } from "../../js/obscura-bridge.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { loadRender } from "../../js/engines/render.js";
import { FramePacer, startFrameLoop } from "../../js/frame-pacer.js";
import { pickExecutor } from "../../js/renderer-select.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain } from "../camera/unsupported.js";
import { bindControls, pressedSkies, syncControls } from "./controls.js";
import { readoutText, writeReadouts } from "./readouts.js";
import { hashFromState, stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const { Obscura } = await loadRender(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  let state = stateFromHash(location.hash);
  const exec = await pickExecutor(canvas, {
    webglAttributes: { antialias: false, preserveDrawingBuffer: true },
    ...(state.noFloat ? { floatTargets: false } : {}),
  });
  let view = null;
  let dirty = true;
  let uploaded = false;

  function rebuild() {
    view?.free();
    view = new Obscura(state);
    // The room's meshes and the garden picture never change: upload once.
    if (!uploaded) {
      for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
      for (const t of view.textures()) exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
      uploaded = true;
    }
    writeReadouts(document, readoutText(view.readouts()));
    syncControls(document, state, pressedSkies(state, OBSCURA_SKIES));
    dirty = true;
  }

  function go(next) {
    state = { ...state, ...next };
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    rebuild();
  }

  bindControls(document, go, () => view.readouts().bestHoleMm);
  bindOrbitZoom(canvas, () => view, () => { dirty = true; });
  window.addEventListener("hashchange", () => { state = stateFromHash(location.hash); rebuild(); });
  rebuild();

  const unsupported = document.getElementById("unsupported");
  startFrameLoop((dt, scale) => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio * scale);
    const resized = canvas.width !== w || canvas.height !== h;
    if (!dirty && !resized) return false;
    if (resized) {
      canvas.width = w;
      canvas.height = h;
    }
    dirty = false;
    drawOrExplain(exec, view.frame(w, h), unsupported);
  }, new FramePacer());

  document.body.dataset.ready = "true";
}

boot(main);
