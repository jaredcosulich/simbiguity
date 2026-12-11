import { boot } from "../../js/boot.js";
import { loadHouse } from "../../js/house-bridge.js";
import { FramePacer, WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindHouseControls, bindWalkLookInput, createExposureLoop, syncHouseUi } from "./controls.js";
import {
  BOB_METRES, FEATURE_DOOR, hashFromState, pushSample, START, stateFromHash, toggleDoor,
} from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const { House } = await loadHouse(new URL("../../pkg/simbiguity_house_wasm.wasm", import.meta.url));
  const exec = await WebGL2Executor.create(gl);

  const view = new House();
  for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
  for (const t of view.textures()) exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  let state = stateFromHash(location.hash);
  let frameMs = [];
  const pacer = new FramePacer();

  function writeHash() {
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
  }

  function apply() {
    view.setPose(state.at.x, state.at.z, state.at.yaw, state.at.pitch);
    for (let i = 0; i < view.doorCount(); i++) view.setDoor(i, !state.closed.includes(i));
    view.setView(state.map ? "map" : "walk");
    view.setHeadBob(state.bob ? BOB_METRES : 0);
    view.setAutofocus(true, state.af ? 1.8 : 8.0);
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
    syncHouseUi(document, view, state, frameMs, pacer.scale);
  }

  function draw(intervalMs = null) {
    const [w, h] = sizeCanvas();
    const t0 = performance.now();
    const words = view.frame(w, h);
    frameMs = pushSample(frameMs, performance.now() - t0);
    exec.execute(words);
    pacer.frame(performance.now() - t0, intervalMs, exec.lastGpuMs());
    show();
  }

  function remember() {
    const p = view.pose();
    state = { ...state, at: { x: p.x, z: p.z, yaw: p.yaw, pitch: p.pitch } };
    writeHash();
  }

  const exposureLoop = createExposureLoop(view, draw);
  const kickExposureLoop = () => exposureLoop.kick();

  function go(next) {
    remember();
    state = { ...state, ...next };
    writeHash();
    apply();
    draw();
    kickExposureLoop();
  }

  bindWalkLookInput(canvas, view, { draw, remember: () => { remember(); kickExposureLoop(); } });
  bindHouseControls(document, {
    onDoor: () => go({ closed: toggleDoor(state.closed, FEATURE_DOOR) }),
    onView: (map) => go({ map }),
    onBob: () => go({ bob: !state.bob }),
    onAf: () => go({ af: !state.af }),
    onReset: () => {
      state = { ...state, at: { ...START } };
      writeHash();
      apply();
      draw();
      kickExposureLoop();
    },
  });

  apply();
  draw();
  kickExposureLoop();
  document.body.dataset.ready = "true";

  new ResizeObserver(() => {
    const dpr = window.devicePixelRatio * pacer.scale;
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
    if (canvas.width !== w || canvas.height !== h) draw();
  }).observe(canvas);
  window.addEventListener("hashchange", () => { state = stateFromHash(location.hash); apply(); draw(); });
}

boot(main);
