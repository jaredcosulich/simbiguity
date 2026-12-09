import { boot } from "../../js/boot.js";
import { loadTerrain } from "../../js/engines/terrain.js";
import { loadCircuit3D } from "../../js/simbiguity-render.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain } from "../camera/unsupported.js";
import { bindControls } from "./controls.js";
import { createLandscapeController, yieldTask } from "./controller.js";
import { bindErosionControls, erosionStateFromHash } from "./erosion.js";
import { bindDragLook, bindWalkKeys } from "./input.js";
import { stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const unsupported = document.getElementById("unsupported");
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });

  const initialState = stateFromHash(location.hash);
  const initialErosion = erosionStateFromHash(location.hash);

  let cachedRenderCtor = null;
  let cachedTerrainApi = null;
  const loadRenderApi = async () => {
    if (!cachedRenderCtor) {
      const mod = await loadCircuit3D(
        new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url),
      );
      cachedRenderCtor = mod.Landscape;
    }
    return cachedRenderCtor;
  };
  const loadTerrainApi = async () => {
    if (!cachedTerrainApi) {
      cachedTerrainApi = await loadTerrain(
        new URL("../../pkg/simbiguity_terrain_wasm.wasm", import.meta.url),
      );
    }
    return cachedTerrainApi;
  };

  // Only load the WASM bridge needed for the initial world so startup stays fast.
  if (initialErosion.preset) {
    await loadTerrainApi();
  } else {
    await loadRenderApi();
  }

  const exec = await WebGL2Executor.create(gl, initialState.noFloat ? { floatTargets: false } : {});
  await yieldTask();

  const measureCanvas = () =>
    canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
  const ctrl = createLandscapeController({
    doc: document,
    canvas,
    unsupported,
    exec,
    loadRenderApi,
    loadTerrainApi,
    drawFrame: drawOrExplain,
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

  new ResizeObserver(() => {
    const [w, h] = measureCanvas();
    if (canvas.width !== w || canvas.height !== h) ctrl.draw();
  }).observe(canvas);

  window.addEventListener("hashchange", () => { void ctrl.handleHashChange(); });

  await ctrl.initialize();
  document.body.dataset.ready = "true";
}

boot(main);
