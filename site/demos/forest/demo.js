// demo.js — interactive orchestration for the Forest Succession & Gap Dynamics demo.

import { boot } from "../../js/boot.js";
import { loadPlants } from "../../js/engines/plants.js";
import {
  applyReadoutTexts,
  bindForestControls,
  computeFireRect,
  setElementText,
  syncControlsUi,
} from "./controls.js";
import { drawBasalAreaPlot, drawYodaPlot } from "./plots.js";
import {
  findTallestTreeId,
  formatPlantInspection,
  formatStandReadouts,
} from "./readouts.js";
import { canvasPixelToWorld, drawForestStand, pickNearestTree } from "./stand-view.js";
import { hashFromState, PRESET_DEFAULTS, stateFromHash } from "./state.js";

/** Builds the UI event handler map bound to the active forest demo controller. */
function buildControlHandlers(ctrl) {
  return {
    onPreset(next) {
      const def = PRESET_DEFAULTS[next];
      if (!def) return;
      ctrl.setState({ preset: next, year: def.year, seed: ctrl.state.seed, view: ctrl.state.view });
      ctrl.updateHash();
      ctrl.rebuild();
    },
    onView(view) {
      ctrl.state.view = view;
      ctrl.updateHash();
      ctrl.render();
    },
    onYearScrub(year) {
      ctrl.stopPlay();
      ctrl.state.year = year;
      ctrl.stand.setYear(year);
      ctrl.updateHash();
      ctrl.render();
    },
    onPlayToggle() {
      ctrl.togglePlay();
    },
    onStep(years) {
      ctrl.stopPlay();
      ctrl.stand.step(years);
      ctrl.updateHash();
      ctrl.render();
    },
    onReset() {
      ctrl.state.year = 0;
      ctrl.updateHash();
      ctrl.rebuild();
    },
    onStorm() {
      if (!ctrl.stand || !ctrl.lastReadouts) return;
      ctrl.stopPlay();
      ctrl.stand.storm(ctrl.lastReadouts.extentX * 0.5, ctrl.lastReadouts.extentZ * 0.5, 14.0, 0.95);
      ctrl.render();
    },
    onFire() {
      if (!ctrl.stand || !ctrl.lastReadouts) return;
      ctrl.stopPlay();
      const r = computeFireRect(ctrl.lastReadouts.gridNx, ctrl.lastReadouts.gridNz);
      ctrl.stand.disturbRect(r.ix0, r.iz0, r.ix1, r.iz1);
      ctrl.render();
    },
    onInspectTallest() {
      if (!ctrl.stand) return;
      const bestId = findTallestTreeId(ctrl.lastInstances);
      if (bestId > 0) setElementText("r-plant-inspect", formatPlantInspection(ctrl.stand.inspectTree(bestId)));
    },
    onCanvasHover(w, h, px, py) {
      if (!ctrl.lastReadouts) return;
      const r = ctrl.lastReadouts;
      const wxz = canvasPixelToWorld(ctrl.state.view, w, h, r.extentX, r.extentZ, px, py);
      const next = pickNearestTree(ctrl.lastInstances, wxz.x, wxz.z, 5.5);
      if ((next?.id ?? 0) !== (ctrl.hoverTree?.id ?? 0)) {
        ctrl.hoverTree = next;
        ctrl.render();
      }
    },
    onCanvasLeave() {
      if (!ctrl.hoverTree) return;
      ctrl.hoverTree = null;
      ctrl.render();
    },
    onCanvasClick(w, h, px, py) {
      if (!ctrl.stand || !ctrl.lastReadouts) return;
      ctrl.stopPlay();
      const r = ctrl.lastReadouts;
      const wxz = canvasPixelToWorld(ctrl.state.view, w, h, r.extentX, r.extentZ, px, py);
      if (ctrl.stand.fellAt(wxz.x, wxz.z) > 0) {
        ctrl.hoverTree = null;
        ctrl.render();
      }
    },
    onResize: () => ctrl.render(),
    onHashChange() {
      ctrl.setState(stateFromHash(location.hash));
      ctrl.rebuild();
    },
  };
}

async function main() {
  const standCanvas = document.getElementById("stand-view");
  const baCanvas = document.getElementById("ba-plot");
  const yodaCanvas = document.getElementById("yoda-plot");
  const yodaCard = document.getElementById("yoda-card");
  const plants = await loadPlants(new URL("../../pkg/simbiguity_plants_wasm.wasm", import.meta.url));

  let playing = false;
  let rafId = 0;
  let lastFrameMs = 0;

  const ctrl = {
    state: stateFromHash(location.hash),
    stand: null,
    lastReadouts: null,
    lastInstances: new Float32Array(0),
    hoverTree: null,
    setState(next) { ctrl.state = next; },
    updateHash() { history.replaceState(null, "", hashFromState(ctrl.state)); },
    stopPlay() {
      playing = false;
      if (rafId) {
        cancelAnimationFrame(rafId);
        rafId = 0;
      }
      syncControlsUi(ctrl.state, playing, yodaCard);
    },
    togglePlay() {
      if (playing) {
        ctrl.stopPlay();
        return;
      }
      if (ctrl.state.year >= PRESET_DEFAULTS[ctrl.state.preset].maxYear) {
        ctrl.state.year = 0;
        ctrl.stand.setYear(0);
      }
      playing = true;
      lastFrameMs = 0;
      syncControlsUi(ctrl.state, playing, yodaCard);
      rafId = requestAnimationFrame(tickPlay);
    },
    render() {
      if (!ctrl.stand) return;
      ctrl.lastReadouts = ctrl.stand.readouts();
      ctrl.lastInstances = ctrl.stand.instances();
      const def = PRESET_DEFAULTS[ctrl.state.preset];
      ctrl.state.year = ctrl.lastReadouts.year;
      syncControlsUi(ctrl.state, playing, yodaCard);

      drawForestStand(standCanvas, {
        viewMode: ctrl.state.view,
        instances: ctrl.lastInstances,
        fallen: ctrl.stand.fallen(),
        lightGrid: ctrl.stand.lightGrid(),
        gridNx: ctrl.lastReadouts.gridNx,
        gridNz: ctrl.lastReadouts.gridNz,
        extentX: ctrl.lastReadouts.extentX,
        extentZ: ctrl.lastReadouts.extentZ,
        year: ctrl.lastReadouts.year,
        hoverTree: ctrl.hoverTree,
      });

      const history = ctrl.stand.history();
      drawBasalAreaPlot(baCanvas, history, ctrl.lastReadouts.year, def.maxYear);
      if (ctrl.state.preset === "plantation") drawYodaPlot(yodaCanvas, history, ctrl.lastReadouts.yodaSlope);

      applyReadoutTexts(formatStandReadouts(ctrl.lastReadouts), ctrl.hoverTree);
      window.__forestReady = true;
    },
    rebuild() {
      ctrl.stopPlay();
      if (ctrl.stand) ctrl.stand.free();
      ctrl.hoverTree = null;
      ctrl.stand = plants.forest(ctrl.state.preset, { seed: ctrl.state.seed });
      if (ctrl.state.year > 0) ctrl.stand.setYear(ctrl.state.year);
      setElementText("r-plant-inspect", formatPlantInspection(null));
      ctrl.render();
    },
  };

  function tickPlay(now) {
    if (!playing || !ctrl.stand) return;
    if (now - lastFrameMs >= 90) {
      lastFrameMs = now;
      if (ctrl.state.year >= PRESET_DEFAULTS[ctrl.state.preset].maxYear) {
        ctrl.stopPlay();
        return;
      }
      ctrl.stand.step(2);
      ctrl.render();
    }
    rafId = requestAnimationFrame(tickPlay);
  }

  bindForestControls(standCanvas, buildControlHandlers(ctrl));
  ctrl.rebuild();
}

boot(main);
