// room-lifecycle.js — Startup initialization and preset/mode/seed rebuild
// orchestration for the Flagship Period Room demo across worker and fallback
// main-thread WASM paths.

import { resolveDeviceTier } from "../../js/device-tier.js";
import { loadRender } from "../../js/engines/render.js";
import { pickExecutor } from "../../js/engines/bridge.js";
import { fetchScannedModels } from "../../js/scanned-models.js";
import { surfaceOptionsFromHash } from "../../js/texture-assets.js";
import {
  settleDemoRtGi,
  settleDemoRtGiProgressive,
  shouldBlockOnGiSettle,
  shouldUseRtGi,
  syncDemoRtGi,
} from "../../js/wgpu-gi-demo.js";
import { fetchBakeBytes, syncBakedState } from "./baked.js";
import { syncButtons, syncCausticsReadout } from "./controls.js";
import { advanceInitialAdaptation } from "./loop.js";
import { createWorkerFlagshipClient, shouldUseFlagshipWorker } from "./room-worker-client.js";
import {
  advanceInitialCurtain,
  applyInitialCameraPose,
  uploadAssetsTimeSliced,
  uploadSceneAssets,
  uploadSceneMeshes,
} from "./scene-assets.js";
import { cameraPoseFromHash, hashFromState, renderScaleFromHash, stateFromHash } from "./state.js";

/** Scanned CC0 `.sbmesh` model ids installed into dressed flagship room slots. */
export const FLAGSHIP_MODEL_IDS = ["ceramic_vase", "brass_vase", "alarm_clock", "brass_lantern"];

/** Yields one macrotask slice to the browser event loop so long startups stay responsive. */
export const yieldTask = () => new Promise((r) => setTimeout(r, 0));

/** Installs fetched scanned CC0 models into a main-thread flagship view in room mode. */
export function installFlagshipModels(view, state, scannedModels) {
  if (state.mode !== "room") return;
  for (const [id, bytes] of scannedModels) {
    view.loadModel(id, bytes);
  }
}

/** Reports whether `state` has directional sun caustics in the furnished room. */
export function wantCausticsForState(state) {
  return (
    state?.mode === "room" &&
    (state.preset === "noon" || state.preset === "golden" || state.preset === "moonlight")
  );
}

/** Synchronizes the live caustic map engine (WebGPU compute or WebGL2 CPU fallback) for `state`. */
export async function syncFlagshipCaustics(exec, view, state, { traceBytes = null, doc = globalThis.document } = {}) {
  if (!exec || !view) return;
  if (!wantCausticsForState(state)) {
    exec._causticBound = false;
    syncCausticsReadout(doc, exec, view, state);
    return;
  }
  if (exec.backend === "webgpu") {
    try {
      const eng = await exec.ensureCausticEngine?.();
      if (eng && !eng.hasScene) {
        const bytes = traceBytes ?? (await view.packTraceScene?.());
        if (bytes) eng.uploadTraceScene(bytes);
      }
      exec._causticBound = true;
    } catch {
      // Non-fatal if shader/compute unavailable in mock tests.
    }
  } else if (typeof exec.uploadCausticMap === "function" && typeof view.causticMapCpu === "function") {
    try {
      const cpu = await view.causticMapCpu(256);
      if (cpu && cpu.floats && cpu.width > 0) {
        exec.uploadCausticMap(cpu.width, cpu.height, cpu.floats);
        exec._causticRebuildCount = (exec._causticRebuildCount ?? 0) + 1;
        exec._causticBound = true;
      }
    } catch {
      // Non-fatal in mock tests without CPU caustic export.
    }
  }
  syncCausticsReadout(doc, exec, view, state);
}

/** Reports whether `state` requests a shipped `.sbbake` file (`noon` or `lamplight` room). */
export function wantBakeForState(state) {
  return (
    state.mode === "room" &&
    state.baked &&
    (state.preset === "noon" || state.preset === "lamplight")
  );
}

/** Syncs baked lightmap state across either a worker client or main-thread flagship view. */
export async function syncFlagshipBakedState(
  view,
  state,
  {
    baseUrl = import.meta.url,
    fetchBakeBytesImpl = fetchBakeBytes,
    syncBakedStateImpl = syncBakedState,
    yieldImpl = yieldTask,
  } = {},
) {
  if (view.isWorker) {
    const bakeBytes = wantBakeForState(state) ? await fetchBakeBytesImpl(state.preset, baseUrl) : null;
    await view.setBaked(state, bakeBytes);
    return;
  }
  await syncBakedStateImpl(view, state, { baseUrl, yieldTask: yieldImpl });
}

/**
 * Initializes the flagship demo's executor, WASM worker (or main-thread fallback),
 * initial room build, time-sliced GPU asset upload, and initial WebGPU RT GI sync.
 */
export async function initializeFlagshipSession({
  canvas,
  wasmUrl,
  initialSurface,
  loc = globalThis.location,
  baseUrl = import.meta.url,
  loadRenderImpl = loadRender,
  pickExecutorImpl = pickExecutor,
  resolveDeviceTierImpl = resolveDeviceTier,
  fetchScannedModelsImpl = fetchScannedModels,
  fetchBakeBytesImpl = fetchBakeBytes,
  createWorkerClientImpl = createWorkerFlagshipClient,
  shouldUseWorkerImpl = shouldUseFlagshipWorker,
  syncDemoRtGiImpl = syncDemoRtGi,
  uploadAssetsImpl = uploadAssetsTimeSliced,
  syncBakedStateImpl = syncBakedState,
  yieldImpl = yieldTask,
  doc = globalThis.document,
  onStage = null,
}) {
  onStage?.("downloading");
  let state = stateFromHash(loc.hash, loc.search);
  const wantInitialBake = wantBakeForState(state);
  const useWorker = shouldUseWorkerImpl(loc.search, loc.hash);

  // Start worker WASM preload, GPU executor selection, scanned models, and optional bake in parallel.
  let workerClient = null;
  if (useWorker) {
    try {
      workerClient = createWorkerClientImpl({ wasmUrl });
    } catch {
      workerClient = null;
    }
  }
  const [mod, exec, scannedModels, initialBakeBytes] = await Promise.all([
    workerClient ? Promise.resolve(null) : loadRenderImpl(wasmUrl),
    pickExecutorImpl(canvas, {}),
    fetchScannedModelsImpl(FLAGSHIP_MODEL_IDS, new URL("../../models/", baseUrl)),
    wantInitialBake ? fetchBakeBytesImpl(state.preset, baseUrl) : Promise.resolve(null),
  ]);
  const Flagship = mod?.Flagship ?? null;
  const gpuDrivenParam = new URLSearchParams(String(loc?.search || "").replace(/^\?/, "")).get("gpuDriven");
  const gpuDriven = exec?.backend === "webgpu" && gpuDrivenParam !== "0" && gpuDrivenParam !== "false";
  if (exec?.backend === "webgpu") exec.throwOnSegmentMiss = false;
  const tierInfo = await resolveDeviceTierImpl({
    exec,
    wasm: mod,
    classifyFn: workerClient?.classifyTier
      ? (ms, sw, dim, coarse, px) => workerClient.classifyTier(ms, sw, dim, coarse, px)
      : null,
    search: loc.search,
    hash: loc.hash,
    doc,
  });
  const defaultMaxMip = tierInfo.tier === "phone" ? tierInfo.settings.maxTextureMip : 2048;
  const parsedSurface = surfaceOptionsFromHash(
    loc.hash,
    loc.search,
    defaultMaxMip,
  );
  const effectiveSurface = initialSurface
    ? {
        ...parsedSurface,
        textures: initialSurface.textures ?? parsedSurface.textures,
        slowTex: initialSurface.slowTex ?? parsedSurface.slowTex,
      }
    : parsedSurface;
  const phoneOverride = tierInfo.tier === "phone" && tierInfo.source === "override";
  const wantRtGi =
    !phoneOverride && shouldUseRtGi(exec, { location: loc, enabled: !state.baked });
  const wantCausticTrace = exec?.backend === "webgpu" && wantCausticsForState(state);
  const probesHint = wantRtGi ? "lazy" : "eager";
  const lockedScale = renderScaleFromHash(loc.hash, loc.search);
  const pose = cameraPoseFromHash(loc.hash, loc.search);
  onStage?.("building");
  await yieldImpl();

  let view;
  if (workerClient) {
    view = workerClient;
    // Compile ReSTIR GI and caustic photon shaders on the main thread in parallel while the worker builds the room & BVH.
    const [initRes] = await Promise.all([
      view.init({
        state,
        probes: probesHint,
        scannedModels,
        bakeBytes: initialBakeBytes,
        tier: tierInfo.code,
        lockedScale,
        pose,
        surfaceDetail: effectiveSurface.textures !== "legacy",
        wantTracePack: wantRtGi || wantCausticTrace,
        gpuDriven,
      }),
      wantRtGi ? exec.ensureGiEngine?.() : Promise.resolve(null),
      wantCausticTrace ? exec.ensureCausticEngine?.().catch(() => null) : Promise.resolve(null),
    ]);
    state = { ...state, preset: initRes.preset ?? state.preset };
    await uploadAssetsImpl(exec, initRes.meshes, initRes.textures, { yieldTask: yieldImpl });
    await syncDemoRtGiImpl(exec, view, "full", {
      traceBytes: initRes.tracePack,
      enabled: !state.baked && !phoneOverride,
      location: loc,
    });
    await syncFlagshipCaustics(exec, view, state, { traceBytes: initRes.tracePack, doc });
  } else {
    view = new Flagship({ ...state, probes: probesHint });
    installFlagshipModels(view, state, scannedModels);
    view.setTier?.(tierInfo.code);
    if (lockedScale !== null) view.setRenderScale(lockedScale);
    await yieldImpl();
    advanceInitialCurtain(view, state);
    applyInitialCameraPose(view, state, pose);
    advanceInitialAdaptation(view, state);
    await syncBakedStateImpl(view, state, { baseUrl, yieldTask: yieldImpl });
    if (
      state.age != null &&
      state.use != null &&
      (Math.abs(state.age - 40) >= 0.5 || Math.abs(state.use - 0.5) > 1e-3)
    ) {
      view.setLivedIn?.(state.age, state.use);
    }
    view.setSurfaceDetail(effectiveSurface.textures !== "legacy");
    view.setGpuDriven?.(gpuDriven);
    await uploadAssetsImpl(exec, view.meshes(), view.textures(), { yieldTask: yieldImpl });
    await syncDemoRtGiImpl(exec, view, "full", {
      enabled: !state.baked && !phoneOverride,
      location: loc,
    });
    await syncFlagshipCaustics(exec, view, state, { doc });
  }

  if (typeof exec?.waitForPrewarm === "function") {
    if (!exec.prewarmSettled) onStage?.("compiling");
    await exec.waitForPrewarm();
  }

  return { state, view, exec, Flagship, scannedModels, lockedScale, tierInfo, initialSurface: effectiveSurface };
}

/** Creates the async preset/mode/seed rebuilder supporting both worker and main-thread views. */
export function createFlagshipRebuilder({
  doc,
  exec,
  Flagship,
  scannedModels,
  getState,
  setState,
  getView,
  setView,
  getTierInfo = () => null,
  surfaces,
  photo,
  loop,
  syncBaked,
  draw,
  settleStep = null,
  replaceHash,
  cancelSettle = null,
  onSettleHandle = null,
  onStage = null,
  loc = globalThis.location,
  baseUrl = import.meta.url,
  fetchBakeBytesImpl = fetchBakeBytes,
  uploadAssetsImpl = uploadAssetsTimeSliced,
  syncDemoRtGiImpl = syncDemoRtGi,
  settleDemoRtGiImpl = settleDemoRtGi,
  settleDemoRtGiProgressiveImpl = settleDemoRtGiProgressive,
  yieldImpl = yieldTask,
}) {
  return async function rebuild(patch) {
    cancelSettle?.();
    photo.stop();
    const prev = getState();
    const presetReset =
      patch.preset !== undefined && patch.preset !== prev.preset
        ? { lampOnly: false, lamp: 1 }
        : {};
    const state = { ...prev, ...presetReset, ...patch, to: null, adapt: 0 };
    setState(state);
    replaceHash(hashFromState(state));
    const presetOnly =
      prev.mode === "room" &&
      state.mode === "room" &&
      prev.seed === state.seed &&
      prev.preset !== state.preset;
    const tierInfo = getTierInfo();
    const phoneOverride = tierInfo?.tier === "phone" && tierInfo?.source === "override";
    const wantRtGi = !phoneOverride && shouldUseRtGi(exec, { location: loc, enabled: !state.baked });
    const wantCausticTrace = exec?.backend === "webgpu" && wantCausticsForState(state);
    const probesHint = wantRtGi ? "lazy" : "eager";
    let view = getView();
    if (view.isWorker) {
      if (!presetOnly) surfaces.cancel();
      const bakeBytes = wantBakeForState(state)
        ? await fetchBakeBytesImpl(state.preset, baseUrl)
        : null;
      const res = await view.rebuild({
        state,
        probes: probesHint,
        presetOnly,
        bakeBytes,
        tier: tierInfo?.code ?? null,
        surfaceDetail: surfaces.isDetailEnabled(),
        wantTracePack: wantRtGi || wantCausticTrace,
        traceMode: presetOnly ? "refit" : "full",
      });
      await uploadAssetsImpl(exec, res.meshes, res.textures, { yieldTask: yieldImpl });
      await syncDemoRtGiImpl(exec, view, presetOnly ? "refit" : "full", {
        traceBytes: res.tracePack,
        enabled: !state.baked && !phoneOverride,
        location: loc,
      });
      await syncFlagshipCaustics(exec, view, state, { traceBytes: res.tracePack, doc });
    } else {
      if (presetOnly) {
        view.setPreset(state.preset);
      } else {
        surfaces.cancel();
        view.free();
        view = new Flagship({ ...state, probes: probesHint });
        installFlagshipModels(view, state, scannedModels);
        if (tierInfo) view.setTier?.(tierInfo.code);
        view.setSurfaceDetail(surfaces.isDetailEnabled());
        const gdParam = new URLSearchParams(String(loc?.search || "").replace(/^\?/, "")).get("gpuDriven");
        view.setGpuDriven?.(exec?.backend === "webgpu" && gdParam !== "0" && gdParam !== "false");
        setView(view);
      }
      await syncBaked();
      if (
        state.age != null &&
        state.use != null &&
        (Math.abs(state.age - 40) >= 0.5 || Math.abs(state.use - 0.5) > 1e-3)
      ) {
        view.setLivedIn?.(state.age, state.use);
      }
      if (presetOnly) await uploadSceneMeshes(exec, view);
      else await uploadSceneAssets(exec, view);
      await syncDemoRtGiImpl(exec, view, presetOnly ? "refit" : "full", {
        enabled: !state.baked && !phoneOverride,
        location: loc,
      });
      await syncFlagshipCaustics(exec, view, state, { doc });
    }
    await yieldImpl();
    syncButtons(doc, { ...state, textures: surfaces.getOptions().textures }, exec, view.readouts?.());
    await draw();
    if (!presetOnly) surfaces.start();
    if (shouldBlockOnGiSettle(loc)) {
      await settleDemoRtGiImpl(exec, draw, {
        skip: state.baked,
        alreadyRendered: true,
        softwareFrames: 4,
        hardwareFrames: 12,
        location: loc,
      });
    } else {
      const handle = settleDemoRtGiProgressiveImpl(exec, settleStep ?? draw, {
        skip: state.baked,
        alreadyRendered: true,
        softwareFrames: 4,
        hardwareFrames: 12,
        location: loc,
        onProgress: ({ completed, total }) => onStage?.("settling-gi", { completed, total }),
        onDone: () => onStage?.("ready"),
      });
      onSettleHandle?.(handle);
    }
    loop.setAdapting(presetOnly && !state.lampOnly);
  };
}
