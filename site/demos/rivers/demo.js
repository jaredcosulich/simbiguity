// demo.js — thin boot entry point for the interactive 3D Rivers & Floods showcase.
// Delegates scene lifecycle, GPU asset sync, and UI controls to `./controller.js`.

import { boot } from "../../js/boot.js";
import { pickExecutor } from "../../js/engines/bridge.js";
import { loadRivers } from "../../js/engines/rivers.js";
import { acquireGpuSimContext } from "../../js/gpu-sim.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { streamTerrainScannedAtlas } from "../../js/terrain-atlas-stream.js";
import { computeCanvasDims, createRiversController } from "./controller.js";

const DEG_TO_RAD = Math.PI / 180;

async function main() {
  const canvas = document.getElementById("river-canvas");
  const profileCanvas = document.getElementById("profile-canvas");

  const statusEl = document.getElementById("status");
  if (statusEl) statusEl.textContent = "Loading simbiguity-rivers WebAssembly module…";

  const [exec, api] = await Promise.all([
    pickExecutor(canvas, {
      webglAttributes: { antialias: false, alpha: false, preserveDrawingBuffer: true },
    }),
    loadRivers(new URL("../../pkg/simbiguity_rivers_wasm.wasm", import.meta.url)),
  ]);
  if (!exec) {
    document.body.dataset.ready = "true";
    return;
  }
  const gpuCtx = await acquireGpuSimContext({ exec, hash: location.hash });
  if (statusEl) statusEl.textContent = "";

  const controller = createRiversController({ canvas, profileCanvas, api, exec, gpuCtx });

  bindOrbitZoom(
    canvas,
    () => ({
      orbit: (dYawDeg, dPitchDeg) => api.orbit(dYawDeg * DEG_TO_RAD, dPitchDeg * DEG_TO_RAD),
      zoom: (factor) => api.zoom(factor),
    }),
    controller.draw,
  );

  // Distinguish a clean click (breach dam / inject flood pulse) from an orbit drag.
  let downPos = null;
  canvas.addEventListener("pointerdown", (e) => {
    downPos = { x: e.clientX, y: e.clientY };
  });
  canvas.addEventListener("pointerup", (e) => {
    if (!downPos) return;
    const dist = Math.hypot(e.clientX - downPos.x, e.clientY - downPos.y);
    downPos = null;
    if (dist < 4) controller.handleTerrainClick(e.clientX, e.clientY);
  });

  if (typeof ResizeObserver !== "undefined") {
    new ResizeObserver(() => {
      const [w, h] = computeCanvasDims(canvas, window.devicePixelRatio);
      if (controller.getSnapshot() && (canvas.width !== w || canvas.height !== h)) {
        controller.draw();
      }
    }).observe(canvas);
  }

  window.addEventListener("hashchange", () => controller.applyHash(location.hash));
  controller.build();
  const startAtlasUpgrade = () => {
    if (document.body.dataset.ready === "true") {
      void streamTerrainScannedAtlas(exec, {
        albedoId: 0,
        surfaceId: 1,
        detailId: 2,
        onUpgrade: () => controller.draw(),
      });
    } else {
      setTimeout(startAtlasUpgrade, 120);
    }
  };
  setTimeout(startAtlasUpgrade, 120);
}

boot(main);
