import { boot } from "../../js/boot.js";
import { loadTerrain } from "../../js/engines/terrain.js";
import { isSoftwareExecutor, pickExecutor } from "../../js/renderer-select.js";
import { loadRender } from "../../js/engines/render.js";
import { fetchScannedModels } from "../../js/scanned-models.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplainPaced } from "../camera/unsupported.js";
import { bindControls } from "./controls.js";
import { createLandscapeController, yieldTask } from "./controller.js";
import { bindErosionControls, erosionStateFromHash } from "./erosion.js";
import { bindDragLook, bindWalkKeys } from "./input.js";
import { stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const unsupported = document.getElementById("unsupported");

  const initialState = stateFromHash(location.hash);
  const initialErosion = erosionStateFromHash(location.hash);

  let cachedRenderCtor = null;
  let cachedTerrainApi = null;
  let cachedRockModels = null;
  const loadRockModels = async () => {
    if (!cachedRockModels) {
      cachedRockModels = await fetchScannedModels(
        [
          [0, "boulder_01.sbmesh"],
          [1, "boulder_02.sbmesh"],
        ],
        new URL("../../models/", import.meta.url),
      );
    }
    return cachedRockModels;
  };
  const loadRenderApi = async () => {
    if (!cachedRenderCtor) {
      const mod = await loadRender(
        new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url),
      );
      cachedRenderCtor = mod.Landscape;
    }
    return cachedRenderCtor;
  };
  const loadTerrainApi = async () => {
    if (!cachedTerrainApi) {
      cachedTerrainApi = await loadTerrain(
        // preload:lazy — only loaded when an #erosion= preset is active
        new URL("../../pkg/simbiguity_terrain_wasm.wasm", import.meta.url),
      );
    }
    return cachedTerrainApi;
  };

  // Only load the WASM bridge needed for the initial world so startup stays fast.
  if (initialErosion.preset) {
    await loadTerrainApi();
  } else {
    await Promise.all([loadRenderApi(), loadRockModels()]);
  }

  const exec = await pickExecutor(canvas, {
    webglAttributes: { antialias: false, preserveDrawingBuffer: true },
    ...(initialState.noFloat ? { floatTargets: false } : {}),
  });
  await yieldTask();

  const measureCanvas = () => {
    const rawDpr = window.devicePixelRatio || 1;
    const dpr = isSoftwareExecutor(exec) ? 1 : rawDpr;
    return canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
  };
  const ctrl = createLandscapeController({
    doc: document,
    canvas,
    unsupported,
    exec,
    loadRenderApi,
    loadTerrainApi,
    loadRockModels,
    drawFrame: drawOrExplainPaced,
    measureCanvas,
  });

  bindControls(
    document,
    (patch) => { void ctrl.updateBaseState(patch); },
    () => { void ctrl.updateBaseState({ rings: !ctrl.state.rings }); },
    () => ctrl.resetView(),
  );

  bindErosionControls(document, {
    onSelectPreset: (preset) => { void ctrl.selectErosionPreset(preset); },
    onToggleErode: () => { void ctrl.toggleErode(); },
    onStep: () => { void ctrl.stepErosion(ctrl.erosion.preset === "storm" ? 20 : 100_000); },
    onJump: () => { void ctrl.stepErosion(ctrl.erosion.preset === "storm" ? 120 : 1_000_000); },
  });

  bindDragLook(canvas, (dYaw, dPitch) => ctrl.look(dYaw, dPitch));
  bindWalkKeys(window, (input, dt) => ctrl.walk(input, dt));

  window.addEventListener("hashchange", () => { void ctrl.handleHashChange(); });

  await ctrl.initialize();
  document.body.dataset.ready = "true";

  // Observe layout resizes and stream scanned CC0 terrain textures only after
  // the initial frame is painted so startup never supersedes its own first draw.
  new ResizeObserver(() => {
    const [w, h] = measureCanvas();
    if (canvas.width !== w || canvas.height !== h) ctrl.scheduleDraw();
  }).observe(canvas);
  ctrl.startAtlasUpgrade();
}

boot(main);
