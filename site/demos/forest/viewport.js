// viewport.js — WebGL2 GPU resource sync, shader pre-warming, and playback
// controller for the photoreal 3D Forest Succession demo.

import { canvasSize } from "../circuit-3d/pointer.js";
import { applyReadoutTexts, setElementText, syncControlsUi } from "./controls.js";
import { drawBasalAreaPlot, drawYodaPlot } from "./plots.js";
import { formatPlantInspection, formatStandReadouts } from "./readouts.js";
import { CAMERA_PRESETS, hashFromState, PRESET_DEFAULTS, stateFromHash } from "./state.js";

const yieldMacrotask = () => new Promise((r) => setTimeout(r, 0));

/** Pre-compiles heavy instanced & shadow shader programs across macrotasks. */
export async function warmForestPrograms(exec) {
  const ids = [22, 29, 23];
  for (const id of ids) {
    await yieldMacrotask();
    exec.getProgram(id);
  }
  await yieldMacrotask();
  return ids;
}

/** Tracks mesh/texture version counters and uploads dirty 3D assets to WebGL2. */
export function createGpuSyncer(exec) {
  let uploadedMeshVer = -1;
  let uploadedTexVer = -1;
  return {
    reset() {
      uploadedMeshVer = -1;
      uploadedTexVer = -1;
    },
    sync(stand) {
      const mv = stand.meshVersion();
      if (mv !== uploadedMeshVer) {
        for (const m of stand.meshes()) {
          exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
        }
        uploadedMeshVer = mv;
      }
      const tv = stand.textureVersion();
      if (tv !== uploadedTexVer) {
        for (const t of stand.textures()) {
          exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
        }
        uploadedTexVer = tv;
      }
    },
  };
}

/** Creates the stateful 3D viewport, timeline playback, and chart sync controller. */
export function createForestController({ plants, exec, standCanvas, baCanvas, yodaCanvas, yodaCard }) {
  const gpuSync = createGpuSyncer(exec);
  let playing = false;
  let rafId = 0;
  let lastFrameMs = 0;
  let lastSizeKey = "";
  let rebuilding = false;

  const sizeCanvas = () => {
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const [w, h] = canvasSize(standCanvas.clientWidth || 720, standCanvas.clientHeight || 450, dpr);
    if (standCanvas.width !== w || standCanvas.height !== h) {
      standCanvas.width = w;
      standCanvas.height = h;
    }
    return [w, h];
  };

  const drawChartsAndReadouts = () => {
    const def = PRESET_DEFAULTS[ctrl.state.preset];
    const history = ctrl.stand.history();
    drawBasalAreaPlot(baCanvas, history, ctrl.lastReadouts.year, def.maxYear);
    if (ctrl.state.preset === "plantation") {
      drawYodaPlot(yodaCanvas, history, ctrl.lastReadouts.yodaSlope);
    }
    applyReadoutTexts(formatStandReadouts(ctrl.lastReadouts), null, ctrl.state.tool);
    window.__forestReady = true;
    if (document.body?.dataset) document.body.dataset.ready = "true";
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

  const ctrl = {
    state: stateFromHash(location.hash),
    stand: null,
    yodaCard,
    lastReadouts: null,
    lastInstances: new Float32Array(0),
    isPlaying: () => playing,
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
    renderFrameOnly() {
      if (!ctrl.stand) return;
      const [w, h] = sizeCanvas();
      const cmds = ctrl.stand.frame(w, h);
      gpuSync.sync(ctrl.stand);
      exec.execute(cmds);
    },
    render() {
      if (!ctrl.stand) return;
      ctrl.lastReadouts = ctrl.stand.readouts();
      ctrl.lastInstances = ctrl.stand.instances();
      ctrl.state.year = ctrl.lastReadouts.year;
      syncControlsUi(ctrl.state, playing, yodaCard);
      ctrl.renderFrameOnly();
      drawChartsAndReadouts();
    },
    onResize() {
      if (rebuilding || !ctrl.stand) return;
      const key = `${standCanvas.clientWidth}x${standCanvas.clientHeight}`;
      if (key !== lastSizeKey) {
        lastSizeKey = key;
        ctrl.render();
      }
    },
    async rebuild() {
      rebuilding = true;
      ctrl.stopPlay();
      if (ctrl.stand) ctrl.stand.free();
      gpuSync.reset();
      lastSizeKey = `${standCanvas.clientWidth}x${standCanvas.clientHeight}`;
      await yieldMacrotask();
      ctrl.stand = plants.forest(ctrl.state.preset, { seed: ctrl.state.seed });
      if (ctrl.state.year > 0) ctrl.stand.setYear(ctrl.state.year);
      ctrl.stand.setSunHour(ctrl.state.sunHour);
      ctrl.stand.setSeason(ctrl.state.doy, ctrl.state.tempC);
      const cam = CAMERA_PRESETS[ctrl.state.cam];
      if (cam && ctrl.state.cam !== "canopy") {
        ctrl.stand.setCamera(cam.yaw, cam.pitch, cam.distance, cam.targetY);
      }
      setElementText("r-plant-inspect", formatPlantInspection(null));
      await yieldMacrotask();

      ctrl.lastReadouts = ctrl.stand.readouts();
      ctrl.lastInstances = ctrl.stand.instances();
      ctrl.state.year = ctrl.lastReadouts.year;
      syncControlsUi(ctrl.state, playing, yodaCard);

      const [w, h] = sizeCanvas();
      const cmds = ctrl.stand.frame(w, h);
      gpuSync.sync(ctrl.stand);
      await exec.executePaced(cmds);
      drawChartsAndReadouts();

      lastSizeKey = `${standCanvas.clientWidth}x${standCanvas.clientHeight}`;
      rebuilding = false;
    },
  };

  return ctrl;
}
