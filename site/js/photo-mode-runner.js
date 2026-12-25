// photo-mode-runner.js — Async hardware WebGPU adapter probe, session creation,
// adaptive compute pass stepping, and doubling noise evaluation helpers used
// by `createAutoPhotoMode`.

import {
  PHOTO_NOISE_MIN_SPP,
  adaptPassesPerFrame,
  clampPassesToCheckpoint,
  isPowerOfTwoAtLeast,
  measureCanvasCssSize,
} from "./photo-mode-hud.js";

/** Creates a canonical `unavailable` Photo Mode state snapshot. */
export function unavailablePhotoState() {
  return {
    status: "unavailable",
    spp: 0,
    noise: null,
    elapsedSec: null,
    lastPassMs: null,
    adapter: null,
  };
}

/** Probes hardware WebGPU availability, converting errors to `false`. */
export async function probePhotoGpu({ probeGpu, gpu, allowFallback }) {
  try {
    const res = await probeGpu({
      ...(gpu !== undefined ? { gpu } : {}),
      allowFallback,
    });
    return Boolean(res?.supported);
  } catch {
    return false;
  }
}

/**
 * Reads convergence thresholds from the WASM view and creates a `cpuless`
 * WebGPU photo session sized to the capped CSS dimensions of the viewport.
 */
export async function startPhotoSession({
  activeView,
  liveCanvas,
  photoCanvas,
  maxWidth,
  maxHeight,
  createSession,
  gpu,
  allowFallback,
  isStale,
  onPauseLive,
}) {
  const [width, height] = measureCanvasCssSize(liveCanvas, photoCanvas, maxWidth, maxHeight);
  if (photoCanvas) {
    photoCanvas.width = width;
    photoCanvas.height = height;
  }

  let noiseTarget = 0.02;
  let maxSpp = 256;
  if (typeof activeView.photoNoiseTarget === "function") {
    const t = await activeView.photoNoiseTarget();
    if (typeof t === "number" && Number.isFinite(t) && t > 0) noiseTarget = t;
  }
  if (typeof activeView.photoMaxSpp === "function") {
    const m = await activeView.photoMaxSpp();
    if (typeof m === "number" && Number.isFinite(m) && m >= 1) maxSpp = m | 0;
  }
  if (isStale()) return { cancelled: true };

  onPauseLive();
  const created = await createSession({
    wasmView: activeView,
    width,
    height,
    seed: 0,
    ...(gpu !== undefined ? { gpu } : {}),
    allowFallback,
    cpuless: true,
  });
  if (isStale()) {
    created?.destroy?.();
    return { cancelled: true };
  }
  if (!created || created.backend !== "webgpu") {
    created?.destroy?.();
    return { unavailable: true };
  }
  return { session: created, noiseTarget, maxSpp };
}

/**
 * Executes one adaptive slice of compute passes, presents to `photoCanvas`,
 * and runs Rust's doubling noise estimator at power-of-two checkpoints.
 */
export async function stepPhotoSession({
  session,
  activeView,
  photoCanvas,
  state,
  passesPerFrame,
  maxSpp,
  noiseTarget,
  traceStartMs,
  prevSnapshot,
  now,
  isStale,
  onShowOverlay,
  onPresent,
}) {
  const stepPasses = clampPassesToCheckpoint(state.spp, passesPerFrame, maxSpp);
  if (stepPasses <= 0) return { noop: true };

  const t0 = now();
  const telemetry = await session.step({ passes: stepPasses });
  const wallSliceMs = Math.max(0, now() - t0);
  if (isStale()) return { cancelled: true };

  if (!telemetry || telemetry.backend !== "webgpu" || telemetry.lost) {
    return { lost: true };
  }

  const perPassMs =
    typeof telemetry.lastPassGpuMs === "number" && Number.isFinite(telemetry.lastPassGpuMs)
      ? telemetry.lastPassGpuMs
      : wallSliceMs / stepPasses;
  const nextPassesPerFrame = adaptPassesPerFrame(passesPerFrame, perPassMs * passesPerFrame);

  if (photoCanvas) {
    await session.presentToCanvas(photoCanvas);
    if (isStale()) return { cancelled: true };
    onShowOverlay();
  }
  onPresent?.(telemetry);

  const spp = Math.max(0, telemetry.passesCompleted | 0);
  let noise = state.noise;
  let nextSnapshot = prevSnapshot;
  if (isPowerOfTwoAtLeast(spp, PHOTO_NOISE_MIN_SPP) && typeof session.readFloatImage === "function") {
    const floatImg = await session.readFloatImage();
    if (isStale()) return { cancelled: true };
    if (floatImg?.rgb) {
      if (typeof activeView.setPhotoReadback === "function") {
        await activeView.setPhotoReadback(floatImg.rgb, floatImg.width, floatImg.height);
      }
      if (prevSnapshot && prevSnapshot.spp * 2 === spp && typeof activeView.photoNoise === "function") {
        const est = await activeView.photoNoise(
          prevSnapshot.rgb,
          floatImg.rgb,
          floatImg.width,
          floatImg.height,
        );
        if (isStale()) return { cancelled: true };
        if (typeof est === "number" && Number.isFinite(est) && est >= 0) {
          noise = est;
        }
      }
      nextSnapshot = {
        spp,
        rgb: floatImg.rgb,
        width: floatImg.width,
        height: floatImg.height,
      };
    }
  }

  const elapsedSec = Math.max(0, (now() - traceStartMs) / 1000);
  const converged = (noise !== null && noise <= noiseTarget) || spp >= maxSpp;
  return {
    nextPassesPerFrame,
    nextSnapshot,
    converged,
    nextState: {
      status: converged ? "done" : "refining",
      spp,
      noise,
      elapsedSec,
      lastPassMs: perPassMs,
      adapter: state.adapter,
    },
  };
}
