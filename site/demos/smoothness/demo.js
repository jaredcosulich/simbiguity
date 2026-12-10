import { boot } from "../../js/boot.js";
import { FramePacer, WebGL2Executor, startFrameLoop } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, syncControls } from "./controls.js";
import { readoutElements, readoutText, textDue, writeReadouts } from "./readouts.js";
import { smoothApi } from "./smooth.js";
import { hashFromState, stateFromHash, toggled } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  const { instance } = await WebAssembly.instantiateStreaming(
    fetch(new URL("../../pkg/simbiguity_physics_wasm.wasm", import.meta.url)), {},
  );
  const Smooth = smoothApi(instance.exports);
  const exec = await WebGL2Executor.create(gl);
  const view = new Smooth();
  for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);

  let state = stateFromHash(location.hash);
  function apply() {
    view.set("taa", state.taa);
    view.set("interpolate", state.interpolate);
    view.set("drift", state.drift);
    view.set("paused", state.paused);
    if (state.heavy) view.set("heavy", true);
    syncControls(document, state);
  }
  const pacer = new FramePacer();
  bindControls(document, (key) => {
    // The heavy moment is a step up in work, not a stutter: start the
    // frame statistics over so they describe the new scene.
    if (key === "heavy") pacer.reset();
    state = toggled(state, key);
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    apply();
  });
  apply();

  const out = readoutElements(document);
  let shown = 0;
  startFrameLoop((dt, scale) => {
    view.frame(dt);
    // Readouts are written even on idle frames, so a paused page (which
    // stops drawing once its picture settles) still shows its numbers.
    if (textDue(performance.now(), shown)) {
      shown = performance.now();
      writeReadouts(out, readoutText(view.readouts(), pacer.stats()));
    }
    const dpr = window.devicePixelRatio * scale;
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
    if (view.idle(w, h)) return false;
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(view.encode(w, h));
  }, pacer, { gpuTimer: exec.gpuTimer });

  document.body.dataset.ready = "true";
}

boot(main);
