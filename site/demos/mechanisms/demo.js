import { boot } from "../../js/boot.js";
import { loadPhysics } from "../../js/engines/physics.js";
import { FramePacer, startFrameLoop } from "../../js/frame-pacer.js";
import { pickExecutor } from "../../js/renderer-select.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, showReadouts, syncPause } from "./controls.js";
import { mechanismsApi } from "./mechanisms.js";
import { stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const { bridge } = await loadPhysics(
    new URL("../../pkg/simbiguity_physics_wasm.wasm", import.meta.url),
  );
  const Mechanisms = mechanismsApi(bridge.exports);
  const exec = await pickExecutor(canvas, {
    webglAttributes: { antialias: true, preserveDrawingBuffer: true },
  });
  const room = new Mechanisms();
  for (const m of room.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);

  let state = stateFromHash(location.hash);
  room.preset(state.preset);
  room.pause(state.paused);
  syncPause(document, state.paused);
  showReadouts(document, room.readouts());
  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    room.preset(state.preset);
    room.pause(state.paused);
    syncPause(document, state.paused);
    showReadouts(document, room.readouts());
  });
  bindControls(document, {
    onAct: (name) => {
      room.act(name);
      showReadouts(document, room.readouts());
    },
    onPause: () => {
      state.paused = !state.paused;
      room.pause(state.paused);
      syncPause(document, state.paused);
    },
  });

  startFrameLoop((dt, scale) => {
    room.frame(dt);
    showReadouts(document, room.readouts());
    const dpr = window.devicePixelRatio * scale;
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
    if (room.idle(w, h)) return false;
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(room.encode(w, h));
  }, new FramePacer());

  document.body.dataset.ready = "true";
}

boot(main);
