// demo.js — photoreal 3D WebGL2 orchestration for the Forest Succession & Gap Dynamics demo.

import { boot } from "../../js/boot.js";
import { pickExecutor, preferWorker } from "../../js/engines/bridge.js";
import { loadPlants } from "../../js/engines/plants.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { createDemoTourController } from "../../js/tour-player.js";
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

function wantAutoPlay() {
  const hashP = new URLSearchParams(location.hash.replace(/^#/, ""));
  const searchP = new URLSearchParams(location.search);
  const raw = hashP.get("play") ?? searchP.get("play");
  return raw === "1" || raw === "true";
}

/** Builds the UI event handler map bound to the active 3D forest demo controller. */
function buildControlHandlers(ctrl) {
  const vpOpts = () => {
    const [width, height] = ctrl.viewportSize();
    return { width, height };
  };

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
      void ctrl.rebuild();
    },
    onTool(tool) {
      ctrl.state.tool = tool;
      ctrl.updateHash();
      syncControlsUi(ctrl.state, ctrl.isPlaying(), ctrl.yodaCard);
      applyReadoutTexts(formatStandReadouts(ctrl.lastReadouts), null, ctrl.state.tool);
    },
    async onSeasonPreset(slug) {
      const s = SEASON_PRESETS[slug];
      if (!s || !ctrl.stand) return;
      ctrl.state.doy = s.doy;
      ctrl.state.tempC = s.tempC;
      ctrl.state.sunHour = s.sunHour;
      if (ctrl.stand.isWorker) {
        await ctrl.stand.setSunHour(s.sunHour, { doy: s.doy, tempC: s.tempC, ...vpOpts() });
      } else {
        ctrl.stand.setSunHour(s.sunHour);
        ctrl.stand.setSeason(s.doy, s.tempC);
      }
      ctrl.updateHash();
      ctrl.render();
    },
    async onSeasonScrub(doy) {
      if (!ctrl.stand) return;
      ctrl.state.doy = doy;
      ctrl.state.tempC = temperatureForDoy(doy);
      await ctrl.stand.setSeason(ctrl.state.doy, ctrl.state.tempC, vpOpts());
      ctrl.updateHash();
      ctrl.render();
    },
    async onCameraPreset(camSlug) {
      const cam = CAMERA_PRESETS[camSlug];
      if (!cam || !ctrl.stand) return;
      ctrl.state.cam = camSlug;
      if (camSlug === "hillside" && !ctrl.state.hillside) {
        ctrl.state.hillside = true;
        if (typeof ctrl.stand.setHillside === "function") await ctrl.stand.setHillside(true, vpOpts());
      }
      await ctrl.stand.setCamera(cam.yaw, cam.pitch, cam.distance, cam.targetY, vpOpts());
      ctrl.updateHash();
      ctrl.render();
    },
    async onHillsideToggle() {
      if (!ctrl.stand) return;
      ctrl.state.hillside = !ctrl.state.hillside;
      if (typeof ctrl.stand.setHillside === "function") {
        await ctrl.stand.setHillside(ctrl.state.hillside, vpOpts());
      }
      ctrl.updateHash();
      ctrl.render();
    },
    async onYearScrub(year) {
      ctrl.stopPlay();
      ctrl.state.year = year;
      await ctrl.stand.setYear(year, vpOpts());
      ctrl.updateHash();
      ctrl.render();
    },
    onPlayToggle() {
      ctrl.togglePlay();
    },
    async onStep(years) {
      ctrl.stopPlay();
      await ctrl.stand.step(years, vpOpts());
      ctrl.updateHash();
      ctrl.render();
    },
    onReset() {
      ctrl.state.year = 0;
      ctrl.updateHash();
      void ctrl.rebuild();
    },
    async onStorm() {
      if (!ctrl.stand || !ctrl.lastReadouts) return;
      ctrl.stopPlay();
      await ctrl.stand.storm(
        ctrl.lastReadouts.extentX * 0.5,
        ctrl.lastReadouts.extentZ * 0.5,
        14.0,
        0.95,
        vpOpts(),
      );
      ctrl.render();
    },
    async onFire() {
      if (!ctrl.stand || !ctrl.lastReadouts) return;
      ctrl.stopPlay();
      const r = computeFireRect(ctrl.lastReadouts.gridNx, ctrl.lastReadouts.gridNz);
      await ctrl.stand.disturbRect(r.ix0, r.iz0, r.ix1, r.iz1, vpOpts());
      ctrl.render();
    },
    async onInspectTallest() {
      if (!ctrl.stand) return;
      const bestId = findTallestTreeId(ctrl.lastInstances);
      if (bestId > 0) {
        const info = await ctrl.stand.inspectTree(bestId);
        setElementText("r-plant-inspect", formatPlantInspection(info));
      }
    },
    async onCanvasClick(w, h, px, py) {
      if (!ctrl.stand || ctrl.state.tool === "orbit") return;
      const { ndcX, ndcY } = canvasPixelToNdc(w, h, px, py);
      const hit = await ctrl.stand.pick(ndcX, ndcY);
      if (!hit) return;
      ctrl.stopPlay();
      if (ctrl.state.tool === "fell") {
        if ((await ctrl.stand.fellAt(hit.x, hit.z, vpOpts())) > 0) ctrl.render();
      } else if (ctrl.state.tool === "storm") {
        await ctrl.stand.storm(hit.x, hit.z, 13.5, 0.95, vpOpts());
        ctrl.render();
      }
    },
    onResize: () => ctrl.onResize(),
    onHashChange() {
      ctrl.setState(stateFromHash(location.hash));
      void ctrl.rebuild();
    },
  };
}

async function main() {
  const standCanvas = document.getElementById("stand-view");
  const baCanvas = document.getElementById("ba-plot");
  const yodaCanvas = document.getElementById("yoda-plot");
  const yodaCard = document.getElementById("yoda-card");
  const plants = await loadPlants(
    new URL("../../pkg/simbiguity_plants_wasm.wasm", import.meta.url),
    { worker: preferWorker() },
  );
  const exec = await pickExecutor(standCanvas, {
    webglAttributes: { antialias: true, preserveDrawingBuffer: true },
  });
  await warmForestPrograms(exec);

  const ctrl = createForestController({ plants, exec, standCanvas, baCanvas, yodaCanvas, yodaCard });

  bindOrbitZoom(
    standCanvas,
    () => (ctrl.state.tool === "orbit"
      ? {
        orbit: (dYawDeg, dPitchDeg) => ctrl.orbitCamera(dYawDeg * RAD, dPitchDeg * RAD),
        zoom: (factor) => ctrl.zoomCamera(factor),
      }
      : {
        orbit: () => {},
        zoom: (factor) => ctrl.zoomCamera(factor),
      }),
    () => { if (!ctrl.stand?.isWorker) ctrl.renderFrameOnly(); },
  );

  bindForestControls(standCanvas, buildControlHandlers(ctrl));
  let pendingCamera = null;
  const tourCtrl = createDemoTourController({
    tourUrl: new URL("./tour.json", import.meta.url),
    button: document.getElementById("tour"),
    cancelTarget: window,
    doc: document,
    search: location.search,
    applyPose: ([yawDeg, pitchDeg, distance, targetY]) => {
      if (!ctrl.stand) return;
      const [width, height] = ctrl.viewportSize();
      pendingCamera = ctrl.stand.setCamera(
        yawDeg * RAD,
        pitchDeg * RAD,
        distance,
        targetY,
        { width, height },
      );
    },
    renderFrame: async () => {
      if (pendingCamera && typeof pendingCamera.then === "function") {
        await pendingCamera;
        pendingCamera = null;
      }
      ctrl.renderFrameOnly();
    },
    onStart: () => ctrl.stopPlay(),
  });
  await ctrl.rebuild();
  if (tourCtrl.hasUrlTour()) {
    void tourCtrl.autoStartIfRequested();
  } else if (wantAutoPlay()) {
    ctrl.togglePlay();
  }
}

boot(main);
