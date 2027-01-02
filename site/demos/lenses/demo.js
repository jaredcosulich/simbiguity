// demo.js — drives the Lenses & Mirrors page: loads simbiguity_optics_wasm,
// composes the ray diagram, eye-view blitter, controls, and readouts, and lets
// the user drag the object right on the magnifier ray diagram.

import { boot } from "../../js/boot.js";
import { loadOptics } from "../../js/engines/optics.js";
import { bindControls, syncControls } from "./controls.js";
import { blitRgba, drawDiagram, objectDistanceFromEyeDrag, objectDistanceFromPointer } from "./diagram.js";
import { readoutText, viewCopyForState, writeReadouts } from "./readouts.js";
import { hashFromState, stateFromHash } from "./state.js";

function diagramOptions() {
  return {
    dpr: window.devicePixelRatio || 1,
    dark: Boolean(window.matchMedia?.("(prefers-color-scheme: dark)").matches),
  };
}

async function main() {
  const { LensesBench } = await loadOptics();
  const bench = new LensesBench();
  const diagramCanvas = document.getElementById("diagram");
  const viewMain = document.getElementById("eye-view");
  const viewSecondWrap = document.getElementById("eye-view-second-wrap");
  const viewSecond = document.getElementById("eye-view-second");
  const viewMainTitle = document.getElementById("eye-view-title");
  const viewSecondTitle = document.getElementById("eye-view-second-title");
  const diagramHint = document.getElementById("diagram-hint");

  let state = stateFromHash(location.hash);
  let lastResult = null;

  function render() {
    bench.setBench(state.bench);
    if (state.bench === "magnifier") {
      bench.setMagnifier(state);
      bench.setAberration(state);
    } else if (state.bench === "spectacles") {
      bench.setSpectacles({
        mode: state.spectaclesMode,
        eyePointM: state.eyePointM,
        worn: state.worn,
      });
    } else if (state.bench === "raindrop") {
      bench.setRaindrop({ internalReflections: state.raindropReflections });
    } else {
      bench.setAnamorphic(state);
      bench.setAnamorphicMirror({
        mirror: state.anamorphicMirror,
        coneHalfAngleDeg: state.coneHalfAngleDeg,
      });
    }

    lastResult = bench.eval();
    drawDiagram(diagramCanvas, lastResult, { ...diagramOptions(), edgeRays: state.edgeRays });

    const copy = viewCopyForState(state, lastResult.viewCount);
    viewMainTitle.textContent = copy.mainTitle;
    diagramHint.textContent = copy.hint;
    viewMain.classList.toggle("focus-drag", state.bench === "magnifier" && !state.edgeRays);
    if (lastResult.viewCount === 2) {
      viewSecondTitle.textContent = copy.secondTitle;
      viewSecondWrap.hidden = false;
      blitRgba(viewMain, lastResult.views[0], lastResult.viewWidth, lastResult.viewHeight);
      blitRgba(viewSecond, lastResult.views[1], lastResult.viewWidth, lastResult.viewHeight);
    } else {
      viewSecondWrap.hidden = true;
      blitRgba(viewMain, lastResult.views[0], lastResult.viewWidth, lastResult.viewHeight);
    }

    writeReadouts(document, readoutText(lastResult));
    syncControls(document, state);
  }

  function go(patch) {
    state = { ...state, ...patch };
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    render();
  }

  let dragging = false;
  function updateFromPointer(e) {
    if (!lastResult || state.bench !== "magnifier" || state.edgeRays) return;
    const u = objectDistanceFromPointer(e.clientX, diagramCanvas.getBoundingClientRect(), lastResult.bounds);
    go({ objectDistanceM: u });
  }
  diagramCanvas.addEventListener("pointerdown", (e) => {
    if (state.bench !== "magnifier" || state.edgeRays) return;
    dragging = true;
    diagramCanvas.setPointerCapture(e.pointerId);
    updateFromPointer(e);
  });
  diagramCanvas.addEventListener("pointermove", (e) => {
    if (dragging) updateFromPointer(e);
  });
  diagramCanvas.addEventListener("pointerup", () => {
    dragging = false;
  });

  let eyeDragging = false;
  let eyeStartY = 0;
  let eyeStartU = state.objectDistanceM;
  viewMain.addEventListener("pointerdown", (e) => {
    if (state.bench !== "magnifier" || state.edgeRays) return;
    eyeDragging = true;
    eyeStartY = e.clientY;
    eyeStartU = state.objectDistanceM;
    viewMain.setPointerCapture(e.pointerId);
  });
  viewMain.addEventListener("pointermove", (e) => {
    if (!eyeDragging) return;
    go({ objectDistanceM: objectDistanceFromEyeDrag(eyeStartU, e.clientY - eyeStartY) });
  });
  viewMain.addEventListener("pointerup", () => {
    eyeDragging = false;
  });
  viewMain.addEventListener("pointercancel", () => {
    eyeDragging = false;
  });

  bindControls(document, go);
  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    render();
  });
  window.addEventListener("resize", () => {
    if (lastResult) drawDiagram(diagramCanvas, lastResult, { ...diagramOptions(), edgeRays: state.edgeRays });
  });

  render();
  document.body.dataset.ready = "true";
}

boot(main);
