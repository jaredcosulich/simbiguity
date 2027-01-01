import { boot } from "../../js/boot.js";
import { effectiveDprForTier, resolveDeviceTier } from "../../js/device-tier.js";
import { pickExecutor } from "../../js/engines/bridge.js";
import { loadHouse } from "../../js/engines/house.js";
import { createAutoPhotoMode, readPhotoUrlFlags } from "../../js/photo-mode.js";
import { fetchScannedModels } from "../../js/scanned-models.js";
import { createSurfaceController } from "../../js/surface-controller.js";
import { surfaceOptionsFromHash } from "../../js/texture-assets.js";
import { createDemoTourController } from "../../js/tour-player.js";
import { settleDemoRtGi, syncDemoRtGi } from "../../js/wgpu-gi-demo.js";
import { FramePacer } from "../../js/webgl2-executor.js";
import {
  createExposureLoop,
  syncHouseUi,
  wireHouseInteractions,
} from "./controls.js";
import {
  applyHouseState, buildHouseView, createHouseDrawLoop, HOUSE_SCANNED_MODEL_IDS, yieldTask,
} from "./session.js";
import { createHouseSoundController } from "./sound.js";
import { hashFromState, stateFromHash } from "./state.js";

function createHouseStateTransitions({
  House, scannedModels, exec, photoMode, surfaces, soundCtrl, drawLoop,
  getView, setView, getState, setState, apply, draw, kickExposureLoop, writeHash,
}) {
  const remember = () => {
    const p = getView().pose();
    setState({ ...getState(), at: { x: p.x, z: p.z, yaw: p.yaw, pitch: p.pitch } });
    writeHash();
  };

  async function rebuildForSeed(nextSeed) {
    photoMode.notifyMotion();
    surfaces.cancel();
    getView().free();
    const nextView = await buildHouseView(House, nextSeed, scannedModels, exec);
    setView(nextView);
    soundCtrl.refreshLayout();
    drawLoop.resetFrameMs();
    apply();
    await draw();
    surfaces.start();
    kickExposureLoop();
  }

  async function go(next) {
    photoMode.notifyMotion();
    remember();
    const prev = getState();
    const seedChanged = next.seed !== undefined && next.seed !== prev.seed;
    const updated = { ...prev, ...next };
    setState(updated);
    writeHash();
    if (seedChanged) {
      await rebuildForSeed(updated.seed);
      return;
    }
    apply();
    if (next.closed !== undefined && next.closed !== prev.closed) {
      await syncDemoRtGi(exec, getView(), "refit");
    }
    await draw();
    kickExposureLoop();
  }

  return { remember, rebuildForSeed, go };
}

function createHouseTour({ getView, draw, photoMode }) {
  return createDemoTourController({
    tourUrl: new URL("./tour.json", import.meta.url),
    button: document.getElementById("tour"),
    cancelTarget: window,
    doc: document,
    search: location.search,
    applyPose: ([x, _y, z, yawDeg, pitchDeg]) => {
      const v = getView();
      v.setPose(x, z, yawDeg, pitchDeg);
      v.stepExposure(1 / 60);
    },
    renderFrame: () => draw(),
    onStart: () => photoMode.notifyMotion(),
  });
}

async function main() {
  const canvas = document.getElementById("view");
  const photoCanvas = document.getElementById("photo-view");
  let state = stateFromHash(location.hash || location.search.replace(/^\?/, "#"));
  const modelsBaseUrl = new URL("../../models/", import.meta.url);
  const [{ House }, exec, scannedModels] = await Promise.all([
    loadHouse(new URL("../../pkg/simbiguity_house_wasm.wasm", import.meta.url)),
    pickExecutor(canvas),
    fetchScannedModels(HOUSE_SCANNED_MODEL_IDS, modelsBaseUrl),
  ]);
  const tierInfo = await resolveDeviceTier({
    exec,
    doc: document,
    search: location.search,
    hash: location.hash,
  });
  await yieldTask();

  let view = await buildHouseView(House, state.seed, scannedModels, exec);
  const configureResolutionGovernor = (v) => {
    v.setResolutionBounds?.(tierInfo.settings.minScale, tierInfo.settings.maxScale);
  };
  configureResolutionGovernor(view);
  const pacer = new FramePacer({
    minScale: tierInfo.settings.minScale,
    maxScale: tierInfo.settings.maxScale,
    governor: ({ costMs, intervalMs, gpuMs }) => view.stepResolution(costMs, intervalMs, gpuMs),
  });
  const getEffectiveDpr = () => effectiveDprForTier(exec, window.devicePixelRatio, tierInfo.settings);
  let surfaces = null;
  const show = (frameMs = drawLoop.getFrameMs()) => {
    const activeScale = view.renderScale?.() ?? pacer.scale;
    syncHouseUi(document, view, { ...state, textures: surfaces.getOptions().textures }, frameMs, activeScale);
  };
  const drawLoop = createHouseDrawLoop({
    canvas,
    exec,
    pacer,
    getView: () => view,
    getDevicePixelRatio: getEffectiveDpr,
    onAfterDraw: (frameMs) => show(frameMs),
    onTextureNeeds: (needs) => surfaces?.onFrame?.(needs),
  });
  const draw = (intervalMs = null) => drawLoop.draw(intervalMs);
  const requestRedraw = (intervalMs = null) => drawLoop.requestRedraw(intervalMs);
  const photoFlags = readPhotoUrlFlags(location);
  const photoMode = createAutoPhotoMode({
    getView: () => view,
    photoCanvas,
    liveCanvas: canvas,
    doc: document,
    hudId: "r-photo",
    allowFallback: photoFlags.allowFallback,
    forceUnavailable: photoFlags.forceUnavailable,
    onResumeLive: () => requestRedraw(),
  });
  const defaultMaxMip = tierInfo.tier === "phone" ? tierInfo.settings.maxTextureMip : 2048;
  surfaces = createSurfaceController({
    doc: document,
    exec,
    getView: () => view,
    initialOptions: surfaceOptionsFromHash(location.hash, location.search, defaultMaxMip),
    assetsBaseUrl: new URL("../../assets/materials/", import.meta.url),
    // preload:lazy — background procedural texture upgrade worker only
    wasmUrl: new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url),
    onSyncUi: () => show(),
    onRedraw: () => requestRedraw(),
    onImmediateRedraw: () => draw(),
  });

  const soundCtrl = createHouseSoundController({
    getView: () => view,
    getState: () => state,
    doc: document,
  });

  const writeHash = () => {
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
  };
  const apply = () => {
    applyHouseState(view, state, surfaces.isDetailEnabled());
    soundCtrl.syncDoors();
  };

  const viewProxy = {
    look: (dy, dp) => view.look(dy, dp),
    walk: (f, s) => view.walk(f, s),
    stepExposure: (dt) => {
      const lum = drawLoop.getLatestLum?.();
      if (lum && lum.rgb && typeof view.stepExposureRgb === "function") {
        view.stepExposureRgb(lum.rgb, dt);
      } else {
        view.stepExposure(dt);
      }
    },
    readouts: () => view.readouts(),
  };
  const exposureLoop = createExposureLoop(viewProxy, requestRedraw);
  const kickExposureLoop = () => exposureLoop.kick();
  const { remember, rebuildForSeed, go } = createHouseStateTransitions({
    House, scannedModels, exec, photoMode, surfaces, soundCtrl, drawLoop,
    getView: () => view,
    setView: (next) => {
      view = next;
      configureResolutionGovernor(view);
      pacer.scale = view.renderScale?.() ?? tierInfo.settings.maxScale;
    },
    getState: () => state,
    setState: (next) => { state = next; },
    apply, draw, kickExposureLoop, writeHash,
  });

  wireHouseInteractions({
    doc: document,
    win: window,
    canvas,
    viewProxy,
    tierInfo,
    pacer,
    surfaces,
    defaultMaxMip,
    getEffectiveDpr,
    getState: () => state,
    setState: (next) => { state = next; },
    writeHash,
    apply,
    remember,
    go,
    rebuildForSeed,
    draw,
    requestRedraw,
    kickExposureLoop,
    onSound: soundCtrl.toggle,
    onMotion: () => photoMode.notifyMotion(),
  });
  const tourCtrl = createHouseTour({ getView: () => view, draw, photoMode });

  globalThis.__simbiguityStepFrame = () => draw();
  apply();
  await syncDemoRtGi(exec, view, "full");
  await draw();
  await settleDemoRtGi(exec, draw, { alreadyRendered: true });
  kickExposureLoop();
  document.body.dataset.ready = "true";
  surfaces.start();
  void tourCtrl.autoStartIfRequested();
}

boot(main);
