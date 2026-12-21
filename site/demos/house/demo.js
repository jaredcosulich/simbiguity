import { boot } from "../../js/boot.js";
import { pickExecutor } from "../../js/engines/bridge.js";
import { loadHouse } from "../../js/engines/house.js";
import { fetchScannedModels } from "../../js/scanned-models.js";
import { createSurfaceController, surfaceOptionsChanged } from "../../js/surface-controller.js";
import { surfaceOptionsFromHash } from "../../js/texture-assets.js";
import { settleDemoRtGi, syncDemoRtGi } from "../../js/wgpu-gi-demo.js";
import { FramePacer } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindHouseControls, bindWalkLookInput, createExposureLoop, syncHouseUi } from "./controls.js";
import {
  applyHouseState, buildHouseView, createHouseDrawLoop, HOUSE_SCANNED_MODEL_IDS, yieldTask,
} from "./session.js";
import {
  FEATURE_DOOR, hashFromState, START, stateFromHash, toggleDoor,
} from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  let state = stateFromHash(location.hash || location.search.replace(/^\?/, "#"));
  const modelsBaseUrl = new URL("../../models/", import.meta.url);
  const [{ House }, exec, scannedModels] = await Promise.all([
    loadHouse(new URL("../../pkg/simbiguity_house_wasm.wasm", import.meta.url)),
    pickExecutor(canvas),
    fetchScannedModels(HOUSE_SCANNED_MODEL_IDS, modelsBaseUrl),
  ]);
  await yieldTask();

  let view = await buildHouseView(House, state.seed, scannedModels, exec);
  const pacer = new FramePacer();
  const show = (frameMs = drawLoop.getFrameMs()) => {
    syncHouseUi(document, view, { ...state, textures: surfaces.getOptions().textures }, frameMs, pacer.scale);
  };
  const drawLoop = createHouseDrawLoop({
    canvas,
    exec,
    pacer,
    getView: () => view,
    onAfterDraw: (frameMs) => show(frameMs),
  });
  const draw = (intervalMs = null) => drawLoop.draw(intervalMs);
  const requestRedraw = (intervalMs = null) => drawLoop.requestRedraw(intervalMs);
  const surfaces = createSurfaceController({
    doc: document,
    exec,
    getView: () => view,
    initialOptions: surfaceOptionsFromHash(location.hash, location.search),
    assetsBaseUrl: new URL("../../assets/materials/", import.meta.url),
    wasmUrl: new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url),
    onSyncUi: () => show(),
    onRedraw: () => requestRedraw(),
    onImmediateRedraw: () => draw(),
  });

  const writeHash = () => {
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
  };
  const apply = () => applyHouseState(view, state, surfaces.isDetailEnabled());
  const remember = () => {
    const p = view.pose();
    state = { ...state, at: { x: p.x, z: p.z, yaw: p.yaw, pitch: p.pitch } };
    writeHash();
  };

  const viewProxy = {
    look: (dy, dp) => view.look(dy, dp),
    walk: (f, s) => view.walk(f, s),
    stepExposure: (dt) => view.stepExposure(dt),
    readouts: () => view.readouts(),
  };
  const exposureLoop = createExposureLoop(viewProxy, requestRedraw);
  const kickExposureLoop = () => exposureLoop.kick();

  async function rebuildForSeed(nextSeed) {
    surfaces.cancel();
    view.free();
    view = await buildHouseView(House, nextSeed, scannedModels, exec);
    drawLoop.resetFrameMs();
    apply();
    await draw();
    surfaces.start();
    kickExposureLoop();
  }

  async function go(next) {
    remember();
    const prevClosed = state.closed;
    const seedChanged = next.seed !== undefined && next.seed !== state.seed;
    state = { ...state, ...next };
    writeHash();
    if (seedChanged) {
      await rebuildForSeed(state.seed);
      return;
    }
    apply();
    if (next.closed !== undefined && next.closed !== prevClosed) {
      await syncDemoRtGi(exec, view, "refit");
    }
    await draw();
    kickExposureLoop();
  }

  bindWalkLookInput(canvas, viewProxy, { draw: requestRedraw, remember: () => { remember(); kickExposureLoop(); } });
  bindHouseControls(document, {
    onDoor: () => void go({ closed: toggleDoor(state.closed, FEATURE_DOOR) }),
    onView: (map) => void go({ map }),
    onBob: () => void go({ bob: !state.bob }),
    onAf: () => void go({ af: !state.af }),
    onTextures: (mode) => void surfaces.applyMode(mode),
    onSeed: (seed) => void go({ seed }),
    onReset: async () => {
      state = { ...state, at: { ...START } };
      writeHash();
      apply();
      await draw();
      kickExposureLoop();
    },
  });

  globalThis.__simbiguityStepFrame = () => draw();
  apply();
  await syncDemoRtGi(exec, view, "full");
  await draw();
  await settleDemoRtGi(exec, draw, { alreadyRendered: true });
  kickExposureLoop();
  document.body.dataset.ready = "true";
  surfaces.start();

  new ResizeObserver(() => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio * pacer.scale);
    if (canvas.width !== w || canvas.height !== h) requestRedraw();
  }).observe(canvas);
  window.addEventListener("hashchange", () => {
    const prevSeed = state.seed;
    state = stateFromHash(location.hash || location.search.replace(/^\?/, "#"));
    const nextSurface = surfaceOptionsFromHash(location.hash, location.search);
    const changed = surfaceOptionsChanged(surfaces.getOptions(), nextSurface);
    if (state.seed !== prevSeed) {
      if (changed) surfaces.setOptions(nextSurface);
      void rebuildForSeed(state.seed);
      return;
    }
    apply();
    if (changed) void surfaces.applyMode(nextSurface);
    else requestRedraw();
  });
}

boot(main);
