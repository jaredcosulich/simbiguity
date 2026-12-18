import { boot } from "../../js/boot.js";
import { pickExecutor } from "../../js/engines/bridge.js";
import { loadHouse } from "../../js/engines/house.js";
import { createSurfaceController, surfaceOptionsChanged } from "../../js/surface-controller.js";
import { surfaceOptionsFromHash } from "../../js/texture-assets.js";
import { settleDemoRtGi, syncDemoRtGi } from "../../js/wgpu-gi-demo.js";
import { FramePacer } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindHouseControls, bindWalkLookInput, createExposureLoop, syncHouseUi } from "./controls.js";
import {
  BOB_METRES, FEATURE_DOOR, hashFromState, pushSample, START, stateFromHash, toggleDoor,
} from "./state.js";

const yieldTask = () => new Promise((r) => setTimeout(r, 0));

async function main() {
  const canvas = document.getElementById("view");
  const [{ House }, exec] = await Promise.all([
    loadHouse(new URL("../../pkg/simbiguity_house_wasm.wasm", import.meta.url)),
    pickExecutor(canvas),
  ]);
  await yieldTask();

  const view = new House();
  await yieldTask();
  for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
  await yieldTask();
  for (const t of view.textures()) exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  await yieldTask();
  let state = stateFromHash(location.hash || location.search.replace(/^\?/, "#"));
  let frameMs = [];
  const pacer = new FramePacer();
  const surfaces = createSurfaceController({
    doc: document,
    exec,
    getView: () => view,
    initialOptions: surfaceOptionsFromHash(location.hash, location.search),
    assetsBaseUrl: new URL("../../assets/materials/", import.meta.url),
    wasmUrl: new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url),
    onSyncUi: () => show(),
    onRedraw: () => void draw(),
    onImmediateRedraw: () => draw(),
  });

  function writeHash() {
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
  }

  function apply() {
    view.setPose(state.at.x, state.at.z, state.at.yaw, state.at.pitch);
    for (let i = 0; i < view.doorCount(); i++) view.setDoor(i, !state.closed.includes(i));
    view.setView(state.map ? "map" : "walk");
    view.setHeadBob(state.bob ? BOB_METRES : 0);
    view.setAutofocus(true, state.af ? 1.8 : 8.0);
    view.setSurfaceDetail(surfaces.isDetailEnabled());
  }

  function sizeCanvas() {
    const dpr = window.devicePixelRatio * pacer.scale;
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    return [w, h];
  }

  function show() {
    syncHouseUi(document, view, { ...state, textures: surfaces.getOptions().textures }, frameMs, pacer.scale);
  }

  let drawing = false;
  let redrawQueued = false;

  async function draw(intervalMs = null) {
    if (drawing) {
      redrawQueued = true;
      return;
    }
    drawing = true;
    try {
      const [w, h] = sizeCanvas();
      const t0 = performance.now();
      const words = view.frame(w, h);
      frameMs = pushSample(frameMs, performance.now() - t0);
      await exec.executePaced(words);
      if (intervalMs !== null) {
        pacer.frame(performance.now() - t0, intervalMs, exec.lastGpuMs());
      }
      show();
    } finally {
      drawing = false;
      if (redrawQueued) {
        redrawQueued = false;
        void draw();
      }
    }
  }

  function remember() {
    const p = view.pose();
    state = { ...state, at: { x: p.x, z: p.z, yaw: p.yaw, pitch: p.pitch } };
    writeHash();
  }

  const exposureLoop = createExposureLoop(view, draw);
  const kickExposureLoop = () => exposureLoop.kick();

  async function go(next) {
    remember();
    const prevClosed = state.closed;
    state = { ...state, ...next };
    writeHash();
    apply();
    if (next.closed !== undefined && next.closed !== prevClosed) {
      await syncDemoRtGi(exec, view, "refit");
    }
    await draw();
    kickExposureLoop();
  }

  bindWalkLookInput(canvas, view, { draw, remember: () => { remember(); kickExposureLoop(); } });
  bindHouseControls(document, {
    onDoor: () => void go({ closed: toggleDoor(state.closed, FEATURE_DOOR) }),
    onView: (map) => void go({ map }),
    onBob: () => void go({ bob: !state.bob }),
    onAf: () => void go({ af: !state.af }),
    onTextures: (mode) => void surfaces.applyMode(mode),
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
    const dpr = window.devicePixelRatio * pacer.scale;
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
    if (canvas.width !== w || canvas.height !== h) draw();
  }).observe(canvas);
  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash || location.search.replace(/^\?/, "#"));
    const nextSurface = surfaceOptionsFromHash(location.hash, location.search);
    const changed = surfaceOptionsChanged(surfaces.getOptions(), nextSurface);
    apply();
    if (changed) void surfaces.applyMode(nextSurface);
    else draw();
  });
}

boot(main);
