// demo.js — drives the Lenses & Mirrors page: loads simbiguity_optics_wasm,
// composes the ray diagram, eye-view blitter, controls, and readouts, and lets
// the user drag the object right on the magnifier ray diagram.

import { boot } from "../../js/boot.js";
import { loadOptics } from "../../js/engines/optics.js";
import { bindControls, syncControls } from "./controls.js";
import { blitRgba, drawDiagram, objectDistanceFromPointer } from "./diagram.js";
import { readoutText, writeReadouts } from "./readouts.js";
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
    } else {
      bench.setAnamorphic(state);
    }

    lastResult = bench.eval();
    drawDiagram(diagramCanvas, lastResult, { ...diagramOptions(), edgeRays: state.edgeRays });

    if (lastResult.viewCount === 2) {
      viewMainTitle.textContent = "On the table (anamorphic smear)";
      viewSecondTitle.textContent = "Seen in the cylinder (made whole)";
      viewSecondWrap.hidden = false;
      blitRgba(viewMain, lastResult.views[0], lastResult.viewWidth, lastResult.viewHeight);
      blitRgba(viewSecond, lastResult.views[1], lastResult.viewWidth, lastResult.viewHeight);
      diagramHint.textContent = "Side view: eye rays bounce off the cylinder onto the smeared table.";
    } else {
      viewSecondWrap.hidden = true;
      viewMainTitle.textContent =
        state.bench === "magnifier"
          ? "What the eye sees through the glass"
          : state.worn
            ? "What the eye sees with prescribed glasses"
            : "What the bare eye sees (uncorrected)";
      blitRgba(viewMain, lastResult.views[0], lastResult.viewWidth, lastResult.viewHeight);
      diagramHint.textContent =
        state.bench === "magnifier"
          ? state.edgeRays
            ? "Exact Snell trace at 5 aperture heights: marginal rays cross short of the paraxial focus F′. Flip the lens to compare."
            : "Drag left or right on the ray diagram to slide the engraved plate across the focal point F."
          : "Toggle between bare eye and prescribed spectacles to see rays focus onto the retina.";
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
