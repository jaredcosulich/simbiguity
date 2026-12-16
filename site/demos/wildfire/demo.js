// Wildfire Rothermel spread demo: thin composition entry point loading
// simbiguity-wildfire WASM and wiring the 3D WebGL2 viewport, tools, and controls.

import { boot } from "../../js/boot.js";
import { loadWildfire } from "../../js/engines/wildfire.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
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

  const api = await loadWildfire(
    new URL("../../pkg/simbiguity_wildfire_wasm.wasm", import.meta.url),
  );
  if (statusEl) statusEl.textContent = "";

  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const exec = await WebGL2Executor.create(gl);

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
  requestAnimationFrame(loop);
}

boot(main);
