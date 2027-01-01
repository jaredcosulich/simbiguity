// startup.js — Scoped shader/pipeline prewarm config, boot phase timer,
// parallel boot loader, progressive RT GI settle controller, and initial
// boot completion for the walkable house demo.

import { resolveDeviceTier } from "../../js/device-tier.js";
import { pickExecutor } from "../../js/engines/bridge.js";
import { loadHouse } from "../../js/engines/house.js";
import { fetchScannedModels } from "../../js/scanned-models.js";
import {
  settleDemoRtGi,
  settleDemoRtGiProgressive,
  shouldBlockOnGiSettle,
  shouldUseRtGi,
  syncDemoRtGi,
} from "../../js/wgpu-gi-demo.js";
import { HOUSE_SCANNED_MODEL_IDS, yieldTask } from "./session.js";

/** WGSL shader files actually used by the walkable house demo (19 of 37 total). */
export const HOUSE_WGSL_SHADERS = Object.freeze([
  "mesh_vert.wgsl", "fullscreen_vert.wgsl", "unlit.wgsl", "pbr.wgsl",
  "bloom_down.wgsl", "bloom_up.wgsl", "composite.wgsl", "depth.wgsl",
  "taa.wgsl", "air.wgsl", "air_apply.wgsl", "gtao.wgsl",
  "ssr.wgsl", "dof.wgsl", "motion_blur.wgsl", "glare.wgsl",
  "air_inject.wgsl", "air_integrate.wgsl", "cull.wgsl",
]);

/** GLSL shader files actually used by the walkable house demo (18 of 40 total). */
export const HOUSE_GL_SHADERS = Object.freeze([
  "mesh.vert", "fullscreen.vert", "unlit.frag", "pbr.frag",
  "bloom_down.frag", "bloom_up.frag", "composite.frag", "depth.frag",
  "taa.frag", "air.frag", "air_apply.frag", "gtao.frag",
  "ssr.frag", "dof.frag", "motion_blur.frag", "glare.frag",
  "air_inject.frag", "air_integrate.frag",
]);

/** Initial WebGL2 program IDs needed for the house's frame-0 walk picture. */
export const HOUSE_INITIAL_GL_PROGRAMS = Object.freeze([
  0, 4, 5, 6, 7, 8, 9, 10, 11, 14, 15, 26, 32, 33, 34,
]);

/** Deferred WebGL2 program IDs warmed asynchronously after the house signals ready. */
export const HOUSE_DEFERRED_GL_PROGRAMS = Object.freeze([27]);

/** Returns WebGPU pipeline keys required for frame 0 of the walkable house. */
export function housePrewarmKeys(fmt = "bgra8unorm") {
  const screenFmt = fmt || "bgra8unorm";
  return [
    "8:r32float:1:1:0:1:1:2",
    "0:rgba16float:4:1:0:1:1:0",
    "0:rgba16float:2:1:0:1:1:0",
    "4:rgba16float:4:1:0:1:1:0",
    "4:rgba16float:4:1:0:1:1:2",
    "4:rgba16float:2:1:0:1:1:0",
    "14:rgba16float:1:0:0:0:0:0",
    "15:rgba16float:1:0:0:0:0:0",
    "33:rgba16float:1:0:0:0:0:0",
    "34:rgba16float:1:0:0:0:0:0",
    "10:rgba16float:1:0:0:0:0:0",
    "11:rgba16float:1:0:0:0:0:0",
    "5:rgba16float:1:0:0:0:0:0",
    "6:rgba16float:1:0:0:0:0:0",
    "32:rgba16float:1:0:0:0:0:0",
    "26:rgba16float:1:0:0:0:0:0",
    "9:rgba16float:1:0:0:0:0:0",
    `7:${screenFmt}:1:1:0:0:0:0`,
  ];
}

/** Returns WebGPU pipeline keys deferred until after the first house picture is ready. */
export function houseDeferredPrewarmKeys() {
  return ["27:rgba16float:1:0:0:0:0:0"];
}

/** Builds scoped `pickExecutor` options tailored to the walkable house demo. */
export function houseExecutorOptions() {
  return {
    wgslShaderNames: HOUSE_WGSL_SHADERS,
    verifyShaders: false,
    prewarmKeys: (fmt) => housePrewarmKeys(fmt),
    glShaderNames: HOUSE_GL_SHADERS,
    eagerPrograms: HOUSE_INITIAL_GL_PROGRAMS,
  };
}

/** Quietly warms deferred house pipelines/programs after the first picture is on screen. */
export async function scheduleDeferredHousePrewarm(exec) {
  if (!exec) return false;
  if (exec.backend === "webgpu" && typeof exec.prewarmPipelines === "function") {
    await exec.prewarmPipelines(houseDeferredPrewarmKeys());
    return true;
  }
  if (exec.backend === "webgl2" && typeof exec.ensureProgramAsync === "function") {
    for (const id of HOUSE_DEFERRED_GL_PROGRAMS) {
      if (exec.programs?.[id]) continue;
      try {
        await exec.ensureProgramAsync(id);
      } catch {
        return false;
      }
    }
    return true;
  }
  return false;
}

/** Creates a fault-tolerant boot phase timer backed by `perf.mark` / `perf.measure`. */
export function createHouseBootTimer(perf = globalThis.performance) {
  const timings = {};
  return {
    timings,
    mark(name) {
      try {
        if (typeof perf?.mark === "function") {
          perf.mark(name);
          return true;
        }
      } catch {}
      return false;
    },
    measure(name, start, end) {
      try {
        if (typeof perf?.measure === "function") {
          const m = perf.measure(name, start, end);
          if (m && Number.isFinite(m.duration)) {
            timings[name] = Math.round(m.duration * 100) / 100;
            return timings[name];
          }
        }
      } catch {}
      return null;
    },
  };
}

/**
 * Loads the house WASM bridge, GPU executor, and scanned CC0 models in
 * parallel, resolves device tier, and starts WebGPU ReSTIR GI engine
 * compilation concurrently with CPU view construction.
 */
export async function loadHouseBootResources({
  canvas,
  timer = null,
  loc = globalThis.location,
  doc = globalThis.document,
  baseUrl = import.meta.url,
  loadHouseImpl = loadHouse,
  pickExecutorImpl = pickExecutor,
  fetchScannedModelsImpl = fetchScannedModels,
  resolveDeviceTierImpl = resolveDeviceTier,
  yieldImpl = yieldTask,
}) {
  const modelsBaseUrl = new URL("../../models/", baseUrl);
  timer?.mark("house:parallel-load-start");
  timer?.mark("house:bridge-start");
  const housePromise = loadHouseImpl(
    new URL("../../pkg/simbiguity_house_wasm.wasm", baseUrl),
  ).then((api) => {
    timer?.mark("house:bridge-end");
    timer?.measure("house:bridge", "house:bridge-start", "house:bridge-end");
    return api;
  });
  timer?.mark("house:executor-start");
  const execPromise = pickExecutorImpl(canvas, houseExecutorOptions()).then((ex) => {
    timer?.mark("house:executor-end");
    timer?.measure("house:executor", "house:executor-start", "house:executor-end");
    return ex;
  });
  timer?.mark("house:models-start");
  const modelsPromise = fetchScannedModelsImpl(HOUSE_SCANNED_MODEL_IDS, modelsBaseUrl).then((m) => {
    timer?.mark("house:models-end");
    timer?.measure("house:models", "house:models-start", "house:models-end");
    return m;
  });
  const [{ House }, exec, scannedModels] = await Promise.all([
    housePromise,
    execPromise,
    modelsPromise,
  ]);
  timer?.mark("house:parallel-load-end");
  timer?.measure("house:parallel-load", "house:parallel-load-start", "house:parallel-load-end");

  timer?.mark("house:tier-start");
  const tierInfo = await resolveDeviceTierImpl({
    exec,
    doc,
    search: loc?.search ?? "",
    hash: loc?.hash ?? "",
  });
  timer?.mark("house:tier-end");
  timer?.measure("house:tier", "house:tier-start", "house:tier-end");
  await yieldImpl();

  const giEnginePromise = shouldUseRtGi(exec, { location: loc })
    ? exec.ensureGiEngine?.().catch(() => null) ?? null
    : null;
  return { House, exec, scannedModels, tierInfo, giEnginePromise };
}

/**
 * Tracks a single active progressive RT GI settle handle for the house demo so
 * motion, seed rebuilds, and restarts cancel cleanly and never stack two loops.
 */
export function createHouseGiSettleController({
  exec,
  draw,
  loc = globalThis.location,
  doc = globalThis.document,
  timer = null,
  settleRtGi = settleDemoRtGi,
  settleRtGiProgressive = settleDemoRtGiProgressive,
}) {
  let active = null;
  let activeToken = 0;
  const setDatasetState = (value) => {
    if (doc?.body?.dataset) doc.body.dataset.giSettled = value;
  };
  function cancel() {
    activeToken += 1;
    if (!active) return;
    const prev = active;
    active = null;
    prev.cancel?.();
    if (doc?.body?.dataset?.giSettled === "settling") setDatasetState("cancelled");
  }
  async function start(opts = {}) {
    cancel();
    const token = ++activeToken;
    const willSettle = Boolean(exec?.isRtGiFrameActive?.()) && !opts.skip;
    if (shouldBlockOnGiSettle(loc)) {
      if (willSettle) {
        setDatasetState("settling");
        timer?.mark("house:gi-settle-start");
      }
      await settleRtGi(exec, draw, { alreadyRendered: true, location: loc, ...opts });
      if (token === activeToken) {
        setDatasetState("true");
        if (willSettle) {
          timer?.mark("house:gi-settle-end");
          timer?.measure("house:gi-settle", "house:gi-settle-start", "house:gi-settle-end");
        }
      }
      return null;
    }
    if (willSettle) {
      setDatasetState("settling");
      timer?.mark("house:gi-settle-start");
    } else {
      setDatasetState("true");
    }
    const handle = settleRtGiProgressive(exec, draw, {
      alreadyRendered: true,
      location: loc,
      ...opts,
      onDone: (res) => {
        if (token === activeToken) {
          active = null;
          setDatasetState(res?.cancelled ? "cancelled" : "true");
          if (!res?.cancelled && willSettle) {
            timer?.mark("house:gi-settle-end");
            timer?.measure("house:gi-settle", "house:gi-settle-start", "house:gi-settle-end");
          }
        }
        opts.onDone?.(res);
      },
    });
    if (token === activeToken && handle?.isActive?.()) active = handle;
    return handle;
  }
  return { cancel, start, isActive: () => Boolean(active?.isActive?.()) };
}

/**
 * Syncs RT GI and awaits frame-0 prewarm, draws the first picture, signals
 * `document.body.dataset.ready` immediately after the first draw (unless
 * `#giFrames=N` requests blocking settle), starts exposure & surface streaming,
 * settles RT GI progressively in the background, and warms deferred pipelines.
 */
export async function finishInitialHouseBoot({
  doc,
  exec,
  view = null,
  draw,
  kickExposureLoop,
  surfaces,
  giSettle,
  giEnginePromise = null,
  loc = globalThis.location,
  win = globalThis.window,
  timer = null,
  syncRtGi = syncDemoRtGi,
  scheduleDeferredPrewarmFn = scheduleDeferredHousePrewarm,
}) {
  if (view && typeof syncRtGi === "function") {
    timer?.mark("house:rt-gi-sync-start");
    if (giEnginePromise) await giEnginePromise;
    await syncRtGi(exec, view, "full");
    timer?.mark("house:rt-gi-sync-end");
    timer?.measure("house:rt-gi-sync", "house:rt-gi-sync-start", "house:rt-gi-sync-end");
  }
  if (typeof exec?.waitForPrewarm === "function") {
    timer?.mark("house:prewarm-wait-start");
    await exec.waitForPrewarm();
    timer?.mark("house:prewarm-wait-end");
    timer?.measure("house:prewarm-wait", "house:prewarm-wait-start", "house:prewarm-wait-end");
  }
  if (win && typeof win === "object" && timer) {
    win.__houseBootTimings = timer.timings;
  }
  timer?.mark("house:first-draw-start");
  await draw();
  timer?.mark("house:first-draw-end");
  timer?.measure("house:first-draw", "house:first-draw-start", "house:first-draw-end");

  if (shouldBlockOnGiSettle(loc)) {
    await giSettle.start({ alreadyRendered: true });
    kickExposureLoop();
    doc.body.dataset.ready = "true";
    timer?.mark("house:ready");
    timer?.measure("house:boot-total", "house:boot-start", "house:ready");
    surfaces.start();
    void scheduleDeferredPrewarmFn?.(exec);
    return null;
  }
  kickExposureLoop();
  doc.body.dataset.ready = "true";
  timer?.mark("house:ready");
  timer?.measure("house:boot-total", "house:boot-start", "house:ready");
  surfaces.start();
  const handle = await giSettle.start({ alreadyRendered: true });
  void scheduleDeferredPrewarmFn?.(exec);
  return handle;
}
