// demo.js — thin boot entry point for the interactive 3D Glaciers showcase.
// Delegates scene lifecycle and UI controls to `./controller.js`.

import { boot } from "../../js/boot.js";
import { loadFrameHost } from "../../js/engines/frame.js";
import { loadGlaciers } from "../../js/engines/glaciers.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { streamTerrainScannedAtlas } from "../../js/terrain-atlas-stream.js";
import { isSoftwareExecutor, pickExecutor } from "../../js/renderer-select.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { createGlacierController } from "./controller.js";
import { glaciersExecutorOptions } from "./startup.js";

const DEG_TO_RAD = Math.PI / 180;

async function main() {
  const canvas = document.getElementById("view");
  const chartCanvas = document.getElementById("profile-plot");
  const [glaciers, frameHost, exec] = await Promise.all([
    loadGlaciers(new URL("../../pkg/simbiguity_glaciers_wasm.wasm", import.meta.url)),
    loadFrameHost(new URL("../../pkg/simbiguity_frame_wasm.wasm", import.meta.url)),
    pickExecutor(canvas, glaciersExecutorOptions()),
  ]);
  if (exec.backend === "webgl2" && isSoftwareExecutor(exec)) {
    await new Promise((r) => setTimeout(r, 0));
  }

  const controller = createGlacierController({ canvas, chartCanvas, glaciers, frameHost, exec });

  bindOrbitZoom(
    canvas,
    () => ({
      orbit: (dYawDeg, dPitchDeg) =>
        controller.getSim()?.orbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD),
      zoom: (factor) => controller.getSim()?.zoom(factor),
    }),
    controller.draw,
  );

  new ResizeObserver(() => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (controller.getSim() && (canvas.width !== w || canvas.height !== h)) controller.draw();
  }).observe(canvas);

  window.addEventListener("hashchange", () => controller.applyHash(location.hash));

  controller.rebuild();
  const atlasAbort = new AbortController();
  window.addEventListener("pagehide", () => atlasAbort.abort(), { once: true });
  setTimeout(() => {
    if (atlasAbort.signal.aborted) return;
    void streamTerrainScannedAtlas(exec, {
      albedoId: 0,
      surfaceId: 1,
      detailId: 2,
      signal: atlasAbort.signal,
      onUpgrade: () => controller.draw(),
    });
  }, 200);
}

boot(main);
