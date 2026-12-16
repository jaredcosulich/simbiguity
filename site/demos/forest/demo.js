// demo.js — photoreal 3D WebGL2 orchestration for the Forest Succession & Gap Dynamics demo.

import { boot } from "../../js/boot.js";
import { loadPlants } from "../../js/engines/plants.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import {
  applyReadoutTexts,
  bindForestControls,
  computeFireRect,
  setElementText,
  syncControlsUi,
} from "./controls.js";
import {
  findTallestTreeId,
  formatPlantInspection,
  formatStandReadouts,
} from "./readouts.js";
import { canvasPixelToNdc } from "./stand-view.js";
import {
  CAMERA_PRESETS,
  PRESET_DEFAULTS,
  SEASON_PRESETS,
  stateFromHash,
  temperatureForDoy,
} from "./state.js";
import { createForestController, warmForestPrograms } from "./viewport.js";

const RAD = Math.PI / 180;

/** Builds the UI event handler map bound to the active 3D forest demo controller. */
function buildControlHandlers(ctrl) {
  return {
    onPreset(next) {
      const def = PRESET_DEFAULTS[next];
      if (!def) return;
      ctrl.setState({
        ...ctrl.state,
        preset: next,
        year: def.year,
        doy: def.doy,
        tempC: def.tempC,
        sunHour: def.sunHour,
        cam: def.cam,
      });
      ctrl.updateHash();
      ctrl.rebuild();
    },
    onTool(tool) {
      ctrl.state.tool = tool;
      ctrl.updateHash();
      syncControlsUi(ctrl.state, ctrl.isPlaying(), ctrl.yodaCard);
      applyReadoutTexts(formatStandReadouts(ctrl.lastReadouts), null, ctrl.state.tool);
    },
    onSeasonPreset(slug) {
      const s = SEASON_PRESETS[slug];
      if (!s || !ctrl.stand) return;
      ctrl.state.doy = s.doy;
      ctrl.state.tempC = s.tempC;
      ctrl.state.sunHour = s.sunHour;
      ctrl.stand.setSunHour(s.sunHour);
      ctrl.stand.setSeason(s.doy, s.tempC);
      ctrl.updateHash();
      ctrl.render();
    },
    onSeasonScrub(doy) {
      if (!ctrl.stand) return;
      ctrl.state.doy = doy;
      ctrl.state.tempC = temperatureForDoy(doy);
      ctrl.stand.setSeason(ctrl.state.doy, ctrl.state.tempC);
      ctrl.updateHash();
      ctrl.render();
    },
    onCameraPreset(camSlug) {
      const cam = CAMERA_PRESETS[camSlug];
      if (!cam || !ctrl.stand) return;
      ctrl.state.cam = camSlug;
      ctrl.stand.setCamera(cam.yaw, cam.pitch, cam.distance, cam.targetY);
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
    onCanvasClick(w, h, px, py) {
      if (!ctrl.stand || ctrl.state.tool === "orbit") return;
      const { ndcX, ndcY } = canvasPixelToNdc(w, h, px, py);
      const hit = ctrl.stand.pick(ndcX, ndcY);
      if (!hit) return;
      ctrl.stopPlay();
      if (ctrl.state.tool === "fell") {
        if (ctrl.stand.fellAt(hit.x, hit.z) > 0) ctrl.render();
      } else if (ctrl.state.tool === "storm") {
        ctrl.stand.storm(hit.x, hit.z, 13.5, 0.95);
        ctrl.render();
      }
    },
    onResize: () => ctrl.onResize(),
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
  const gl = standCanvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const plants = await loadPlants(new URL("../../pkg/simbiguity_plants_wasm.wasm", import.meta.url));
  const exec = await WebGL2Executor.create(gl);
  await warmForestPrograms(exec);

  const ctrl = createForestController({ plants, exec, standCanvas, baCanvas, yodaCanvas, yodaCard });

  bindOrbitZoom(
    standCanvas,
    () => (ctrl.state.tool === "orbit"
      ? {
        orbit: (dYawDeg, dPitchDeg) => ctrl.stand?.orbit(dYawDeg * RAD, dPitchDeg * RAD),
        zoom: (factor) => ctrl.stand?.zoom(factor),
      }
      : {
        orbit: () => {},
        zoom: (factor) => ctrl.stand?.zoom(factor),
      }),
    () => ctrl.renderFrameOnly(),
  );

  bindForestControls(standCanvas, buildControlHandlers(ctrl));
  await ctrl.rebuild();
}

boot(main);
