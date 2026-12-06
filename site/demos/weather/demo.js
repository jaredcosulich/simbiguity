import { boot } from "../../js/boot.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { loadCircuit3D } from "../../js/simbiguity-render.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain } from "../camera/unsupported.js";
import { bindControls, bindHour, pressedStates, syncControls, syncHour } from "../sun/controls.js";
import { TICK_SLICE, tickSlices } from "./hold.js";
import { readoutText, writeReadouts } from "./readouts.js";
import { seedFromInput } from "./seed.js";
import { CHOICES, hashFromState, stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  const { Weather } = await loadCircuit3D(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  let state = stateFromHash(location.hash);
  const exec = await WebGL2Executor.create(gl, state.noFloat ? { floatTargets: false } : {});
  const view = new Weather(state);
  for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
  const slider = document.getElementById("hour");
  const seed = document.getElementById("seed");

  function draw() {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    drawOrExplain(exec, view.frame(w, h), document.getElementById("unsupported"));
    writeReadouts(document, readoutText(view.readouts()));
  }

  function render() {
    view.set(state);
    draw();
    syncHour(slider, document.getElementById("time"), state.hour);
    syncControls(document, pressedStates(state, CHOICES));
    seed.value = String(state.seed);
    seed.disabled = state.sky !== "seeded";
  }

  function go(next, { replace = true } = {}) {
    state = { ...state, ...next };
    if (replace) history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    render();
  }

  bindControls(document, Object.keys(CHOICES), go);
  bindHour(slider, go);
  seed.addEventListener("change", () => {
    const v = seedFromInput(seed.value);
    if (v !== null) go({ seed: v });
  });

  bindOrbitZoom(canvas, () => view, draw);
  new ResizeObserver(draw).observe(canvas);
  window.addEventListener("hashchange", () => { state = stateFromHash(location.hash); render(); });

  render();
  if (state.t !== null) {
    // A held moment: run the curtain and rain exactly `t` seconds, then stop.
    for (const dt of tickSlices(state.t)) view.tick(dt);
    draw();
  } else {
    let last = performance.now();
    const loop = (now) => {
      view.tick(Math.min(TICK_SLICE, (now - last) / 1000));
      last = now;
      draw();
      requestAnimationFrame(loop);
    };
    requestAnimationFrame(loop);
  }
  document.body.dataset.ready = "true";
}

boot(main);
