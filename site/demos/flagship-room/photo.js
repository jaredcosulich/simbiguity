// photo.js — Interactive WebGPU / CPU-fallback Photo Mode controller and
// telemetry formatting for the Flagship Period Room demo.

import { createPhotoRendererSession } from "../../js/webgpu-photo.js";

/** Formats Photo Mode backend, sample count, and GPU/wall timing readouts. */
export function formatPhotoTelemetry(telemetry, active) {
  if (!active || !telemetry) {
    return {
      "r-photo-backend": "Off (WebGL2)",
      "r-photo-spp": "–",
      "r-photo-time": "–",
    };
  }
  const backendLabel =
    telemetry.backend === "webgpu"
      ? telemetry.adapter?.description
        ? `WebGPU (${telemetry.adapter.description})`
        : "WebGPU (GPU)"
      : "CPU WASM fallback";
  const spp =
    telemetry.backend === "webgpu"
      ? `${telemetry.passesCompleted} spp`
      : `${Number(telemetry.passesCompleted || 0).toFixed(2)} spp`;
  let timeStr = `${(telemetry.wallTimeMsTotal / 1000).toFixed(2)} s`;
  if (telemetry.backend === "webgpu" && telemetry.lastPassGpuMs != null) {
    timeStr = `${telemetry.lastPassGpuMs.toFixed(1)} ms/pass GPU (${(telemetry.wallTimeMsTotal / 1000).toFixed(1)} s)`;
  } else if (telemetry.lastPassWallMs > 0) {
    timeStr = `${telemetry.lastPassWallMs.toFixed(0)} ms/step (${(telemetry.wallTimeMsTotal / 1000).toFixed(1)} s)`;
  }
  return {
    "r-photo-backend": backendLabel,
    "r-photo-spp": spp,
    "r-photo-time": timeStr,
  };
}

/** Writes formatted Photo Mode telemetry strings into the side-panel `<dd>` elements. */
export function writePhotoReadouts(doc, telemetry, active) {
  const texts = formatPhotoTelemetry(telemetry, active);
  for (const [id, text] of Object.entries(texts)) {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  }
}

/**
 * Manages starting, stepping, presenting, and stopping progressive Photo Mode
 * on `#photo-view` without disturbing the live WebGL2 canvas.
 */
export function createFlagshipPhotoController({
  doc,
  photoCanvas,
  getView,
  getCanvasSize,
  targetSpp = 128,
  createSession = createPhotoRendererSession,
  raf = (cb) => requestAnimationFrame(cb),
  cancelRaf = (id) => cancelAnimationFrame(id),
}) {
  let active = false;
  let session = null;
  let rafId = 0;
  let runToken = 0;

  const setToggleState = (pressed) => {
    const btn = doc.getElementById("photo-toggle");
    btn?.setAttribute("aria-pressed", String(Boolean(pressed)));
    if (photoCanvas) photoCanvas.hidden = !pressed;
  };

  function stop() {
    runToken += 1;
    active = false;
    if (rafId) {
      cancelRaf(rafId);
      rafId = 0;
    }
    if (session) {
      session.destroy();
      session = null;
    }
    setToggleState(false);
    writePhotoReadouts(doc, null, false);
  }

  async function start() {
    stop();
    const token = ++runToken;
    active = true;
    setToggleState(true);
    const [rawW, rawH] = getCanvasSize();
    const width = Math.max(64, Math.min(rawW | 0, 2560));
    const height = Math.max(40, Math.min(rawH | 0, 1440));
    if (photoCanvas) {
      photoCanvas.width = width;
      photoCanvas.height = height;
    }

    session = await createSession({
      wasmView: getView(),
      width,
      height,
      seed: 0,
    });
    if (token !== runToken || !active) {
      session?.destroy();
      session = null;
      return;
    }

    const tick = async () => {
      if (token !== runToken || !active || !session) return;
      const telemetry = await session.step({ passes: 1, cpuBudgetMs: 28 });
      if (token !== runToken || !active || !session) return;
      await session.presentToCanvas(photoCanvas);
      writePhotoReadouts(doc, telemetry, true);
      if (telemetry.passesCompleted < targetSpp) {
        rafId = raf(() => {
          void tick();
        });
      }
    };
    void tick();
  }

  function toggle() {
    if (active) {
      stop();
      return false;
    }
    void start();
    return true;
  }

  return {
    isActive: () => active,
    start,
    stop,
    toggle,
  };
}
