import { boot } from "../../js/boot.js";
import { loadPhysics } from "../../js/engines/physics.js";
import { FramePacer, startFrameLoop } from "../../js/frame-pacer.js";
import { pickExecutor } from "../../js/renderer-select.js";
import { canvasPixel, canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, showReadouts, syncPause, syncSound } from "./controls.js";
import { handsApi } from "./hands.js";
import { createHandsSoundController } from "./sound.js";
import { stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const { bridge } = await loadPhysics(
    new URL("../../pkg/simbiguity_physics_wasm.wasm", import.meta.url),
  );
  const Hands = handsApi(bridge.exports);
  const exec = await pickExecutor(canvas, {
    webglAttributes: { antialias: true, preserveDrawingBuffer: true },
  });
  const room = new Hands();
  for (const m of room.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);

  const state = stateFromHash(location.hash);
  room.preset(state.preset);
  room.pause(state.paused);
  syncPause(document, state.paused);
  const sound = createHandsSoundController({
    getReadouts: () => room.readouts(),
  });
  syncSound(document, false);
  const pixel = (e) => {
    const [x, y] = canvasPixel(canvas.getBoundingClientRect(), canvas.width, canvas.height, e.clientX, e.clientY);
    return [x, y, canvas.width, canvas.height];
  };
  bindControls(document, canvas, room, pixel, {
    onPreset: (name) => room.preset(name),
    onPause: () => {
      state.paused = !state.paused;
      room.pause(state.paused);
      syncPause(document, state.paused);
    },
    onSound: () => {
      void sound.toggle().then((on) => syncSound(document, on));
    },
  });

  startFrameLoop((dt, scale) => {
    room.frame(dt);
    showReadouts(document, room.readouts());
    sound.frame();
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
