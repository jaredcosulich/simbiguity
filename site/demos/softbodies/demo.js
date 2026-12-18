import { boot } from "../../js/boot.js";
import { loadPhysics } from "../../js/engines/physics.js";
import { FramePacer, WebGL2Executor, startFrameLoop } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, showReadouts, syncButtons } from "./controls.js";
import { softBodiesApi } from "./softbodies.js";
import { defaultPausedForPreset, stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const { bridge } = await loadPhysics(
    new URL("../../pkg/simbiguity_physics_wasm.wasm", import.meta.url),
  );
  const SoftBodies = softBodiesApi(bridge.exports);
  const exec = await WebGL2Executor.create(gl);
  await new Promise((r) => setTimeout(r, 0));
  const demo = new SoftBodies();

  function uploadAll() {
    for (const m of demo.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
  }

  const hashState = stateFromHash(location.hash);
  const ui = {
    preset: hashState.preset,
    paused: false,
    pressing: true,
  };

  function applyPreset(name, forcedPaused = null) {
    ui.preset = name;
    demo.preset(name);
    uploadAll();
    const r = demo.readouts();
    ui.pressing = r.pressing === 1;
    ui.paused = forcedPaused !== null
      ? forcedPaused
      : defaultPausedForPreset(name);
    demo.pause(ui.paused);
    syncButtons(document, ui);
    showReadouts(document, r);
  }

  applyPreset(hashState.preset, hashState.paused);
  await new Promise((r) => setTimeout(r, 0));

  bindControls(document, canvas, demo, {
    onPreset: (name) => applyPreset(name, null),
    onPause: () => {
      ui.paused = !ui.paused;
      demo.pause(ui.paused);
      syncButtons(document, ui);
    },
    onPress: () => {
      ui.pressing = !ui.pressing;
      demo.press(ui.pressing);
      ui.paused = false;
      demo.pause(false);
      syncButtons(document, ui);
    },
  });

  startFrameLoop((dt, scale) => {
    demo.frame(dt);
    showReadouts(document, demo.readouts());
    const dpr = window.devicePixelRatio * scale;
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
    if (demo.idle(w, h)) return false;
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(demo.encode(w, h));
  }, new FramePacer());

  document.body.dataset.ready = "true";
}

boot(main);
