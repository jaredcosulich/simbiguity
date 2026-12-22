// Wildfire Rothermel spread demo: thin composition entry point loading
// simbiguity-wildfire WASM and wiring the 3D WebGL2 viewport, tools, and controls.

import { boot } from "../../js/boot.js";
import { pickExecutor } from "../../js/engines/bridge.js";
import { loadWildfire } from "../../js/engines/wildfire.js";
import { acquireGpuSimContext } from "../../js/gpu-sim.js";
import { streamTerrainScannedAtlas } from "../../js/terrain-atlas-stream.js";
import { Controls } from "./components/controls.js";
import { ReadoutsPanel } from "./components/readouts-panel.js";
import { SceneCopy } from "./components/scene-copy.js";
import { Tabs } from "./components/tabs.js";
import { Viewport3D } from "./components/viewport-3d.js";
import { ViewportTools } from "./components/viewport-tools.js";
import { createWildfireController } from "./controller.js";

async function main() {
  const canvas = document.getElementById("wildfire-canvas");
  const statusEl = document.getElementById("status");
  if (statusEl) statusEl.textContent = "Loading simbiguity-wildfire WebAssembly module…";

  const [api, exec] = await Promise.all([
    loadWildfire(new URL("../../pkg/simbiguity_wildfire_wasm.wasm", import.meta.url)),
    pickExecutor(canvas, { webglAttributes: { antialias: true, preserveDrawingBuffer: true } }),
  ]);
  const gpuCtx = await acquireGpuSimContext({ exec, hash: location.hash });
  if (statusEl) statusEl.textContent = "";

  const viewport = new Viewport3D(canvas, api, exec);
  const sceneCopy = new SceneCopy();
  const readouts = new ReadoutsPanel();
  const tabs = new Tabs((preset) => controller.selectPreset(preset));

  const controller = createWildfireController({
    api,
    viewport,
    tabs,
    sceneCopy,
    readouts,
    exec,
    gpuCtx,
  });

  controller.attachControls(new Controls(controller.controlHandlers));

  new ViewportTools(canvas, {
    getTool: () => controller.getTool(),
    pick: (sx, sy, w, h) => api.pick(sx, sy, w, h),
    onOrbit: (dYaw, dPitch) => {
      api.orbit(dYaw, dPitch);
      controller.draw();
    },
    onZoom: (factor) => {
      api.zoom(factor);
      controller.draw();
    },
    onApply: (tool, world, prev) => controller.applyTool(tool, world, prev),
  });

  window.addEventListener("hashchange", () => controller.applyHash(location.hash));

  const loop = (ts) => {
    controller.frame(ts);
    requestAnimationFrame(loop);
  };

  controller.build();
  void streamTerrainScannedAtlas(exec, {
    albedoId: 0,
    surfaceId: 1,
    detailId: 2,
    onUpgrade: () => controller.draw(),
  });
  requestAnimationFrame(loop);
}

boot(main);
