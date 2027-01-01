// session.js — House view construction, state application, canvas sizing, and
// paced draw loop extracted from `demo.js` so `demo.js` stays a thin entry point.

import { createFrameScheduler } from "../../js/frame-scheduler.js";
import { shouldUseRtGi } from "../../js/wgpu-gi-demo.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { BOB_METRES, pushSample } from "./state.js";

/** Yields one macrotask so browser painting stays responsive between setup steps. */
export const yieldTask = () => new Promise((r) => setTimeout(r, 0));

/** Scanned CC0 household/furniture `.sbmesh` assets installed into house rooms. */
export const HOUSE_SCANNED_MODEL_IDS = Object.freeze([
  "ceramic_vase",
  "brass_vase",
  "alarm_clock",
  "brass_lantern",
  "scanned_chair",
]);

/**
 * Constructs a seeded `House` view, installs fetched CC0 scanned `.sbmesh`
 * assets, and uploads its meshes and procedural textures to `exec`.
 */
export async function buildHouseView(
  House,
  seed,
  scannedModels,
  exec,
  yieldFn = yieldTask,
  timer = null,
  loc = globalThis.location,
) {
  timer?.mark("house:build-view-start");
  timer?.mark("house:view-new-start");
  const wantRtGi = shouldUseRtGi(exec, { location: loc });
  const view = wantRtGi ? new House(seed, { probes: "lazy" }) : new House(seed);
  if (exec?.backend === "webgpu") {
    exec.throwOnSegmentMiss = false;
    const gdParam = new URLSearchParams(String(loc?.search || "").replace(/^\?/, "")).get("gpuDriven");
    view.setGpuDriven?.(gdParam !== "0" && gdParam !== "false");
  }
  timer?.mark("house:view-new-end");
  timer?.measure("house:view-new", "house:view-new-start", "house:view-new-end");
  await yieldFn();
  timer?.mark("house:scanned-models-start");
  for (const [id, bytes] of scannedModels) {
    view.loadScannedModel(id, bytes);
  }
  const wearParam = new URLSearchParams(
    String(globalThis.location?.search || "").replace(/^\?/, ""),
  ).get("wear");
  if (wearParam === "0" || wearParam === "false") {
    view.setLivedIn?.(0, 0);
  }
  timer?.mark("house:scanned-models-end");
  timer?.measure("house:scanned-models", "house:scanned-models-start", "house:scanned-models-end");
  await yieldFn();
  timer?.mark("house:mesh-upload-start");
  for (const m of view.meshes()) {
    exec.uploadMesh(m.id, m.vertices, m.indices, m.surface, null, null, m.wear ?? null);
  }
  timer?.mark("house:mesh-upload-end");
  timer?.measure("house:mesh-upload", "house:mesh-upload-start", "house:mesh-upload-end");
  await yieldFn();
  timer?.mark("house:texture-upload-start");
  for (const t of view.textures()) exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  timer?.mark("house:texture-upload-end");
  timer?.measure("house:texture-upload", "house:texture-upload-start", "house:texture-upload-end");
  await yieldFn();
  timer?.mark("house:build-view-end");
  timer?.measure("house:build-view", "house:build-view-start", "house:build-view-end");
  return view;
}

/** Applies page state (pose, doors, map mode, head-bob, autofocus, detail maps) to `view`. */
export function applyHouseState(view, state, detailEnabled) {
  view.setPose(state.at.x, state.at.z, state.at.yaw, state.at.pitch);
  for (let i = 0; i < view.doorCount(); i++) view.setDoor(i, !state.closed.includes(i));
  view.setView(state.map ? "map" : "walk");
  view.setHeadBob(state.bob ? BOB_METRES : 0);
  view.setAutofocus(true, state.af ? 1.8 : 8.0);
  view.setSurfaceDetail(detailEnabled);
}

/** Resizes `canvas` backing buffer to match CSS layout × DPR × render scale. */
export function sizeHouseCanvas(canvas, pacerScale, devicePixelRatio = 1) {
  const dpr = devicePixelRatio * pacerScale;
  const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  return [w, h];
}

/**
 * Creates a non-reentrant, animation-frame-paced draw scheduler around
 * `exec.executePaced`. `requestRedraw` coalesces bursty pointer/resize events
 * into one draw per animation frame; `draw` executes a serialized frame now.
 */
export function createHouseDrawLoop({
  canvas,
  exec,
  pacer,
  getView,
  onAfterDraw,
  onTextureNeeds = null,
  getDevicePixelRatio = () => window.devicePixelRatio,
  now = () => performance.now(),
  raf,
}) {
  let frameMs = [];
  let pendingIntervalMs = null;
  let latestLum = null;

  async function renderFrame() {
    const intervalMs = pendingIntervalMs;
    pendingIntervalMs = null;
    // Output canvas ALWAYS stays at native display resolution; Rust's
    // `Look::step_resolution` drives internal `scene.render_scale` and TAA
    // upsamples back to native display pixels.
    const [w, h] = sizeHouseCanvas(canvas, 1, getDevicePixelRatio());
    const t0 = now();
    const view = getView();
    const words = view.frame(w, h);
    onTextureNeeds?.(view.textureNeeds?.());
    frameMs = pushSample(frameMs, now() - t0);
    await exec.executePaced(words);
    if (exec.consumeSegmentMiss?.()) {
      view.invalidateSegments?.();
      await exec.executePaced(view.frame(w, h));
    }
    const lum = exec.readLuminanceReduction?.() ?? null;
    if (lum && lum.rgb && lum.rgb.length >= 3) {
      latestLum = lum;
    }
    if (intervalMs !== null) {
      pacer.frame(now() - t0, intervalMs, exec.lastGpuMs());
    }
    onAfterDraw(frameMs);
  }

  const scheduler = createFrameScheduler(raf ? { draw: renderFrame, raf } : { draw: renderFrame });

  function draw(intervalMs = null) {
    pendingIntervalMs = intervalMs;
    return scheduler.drawNow();
  }

  function requestRedraw(intervalMs = null) {
    if (intervalMs !== null) pendingIntervalMs = intervalMs;
    scheduler.requestRedraw();
  }

  return {
    draw,
    requestRedraw,
    getFrameMs: () => frameMs,
    getLatestLum: () => latestLum,
    resetFrameMs: () => {
      frameMs = [];
      latestLum = null;
    },
  };
}
