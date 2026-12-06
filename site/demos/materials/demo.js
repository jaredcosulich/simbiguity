import { boot } from "../../js/boot.js";
import { loadCircuit3D } from "../../js/simbiguity-render.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { ninthVerdict, readoutText } from "./readouts.js";
import { hashFromState, stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const { Materials } = await loadCircuit3D(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  const exec = await WebGL2Executor.create(gl);

  let state = stateFromHash(location.hash);
  let view = null;

  function rebuild() {
    view?.free();
    view = new Materials({ distance: state.distance, lights: state.lights });
    for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
    render();
  }

  function draw() {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(view.frame(w, h));
  }

  function render() {
    draw();
    for (const [key, text] of Object.entries(readoutText(view.readouts(), state))) {
      document.getElementById(`r-${key}`).textContent = text;
    }
    for (const b of document.querySelectorAll("[data-distance]")) {
      b.setAttribute("aria-pressed", String(Number(b.dataset.distance) === state.distance && state.lights === 1));
    }
    for (const b of document.querySelectorAll("[data-lights]")) {
      b.setAttribute("aria-pressed", String(Number(b.dataset.lights) === state.lights));
    }
    const verdict = document.getElementById("ninth-verdict");
    if (state.ninth) {
      const { text, error } = ninthVerdict(Materials.checkLights(9));
      verdict.hidden = false;
      verdict.textContent = text;
      verdict.classList.toggle("error", error);
    } else {
      verdict.hidden = true;
    }
  }

  function go(next) {
    state = { ...state, ...next };
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    rebuild();
  }

  for (const b of document.querySelectorAll("[data-distance]")) {
    b.addEventListener("click", () => go({ distance: Number(b.dataset.distance), lights: 1 }));
  }
  for (const b of document.querySelectorAll("[data-lights]")) {
    b.addEventListener("click", () => go({ lights: Number(b.dataset.lights) }));
  }
  document.getElementById("ninth").addEventListener("click", () => go({ ninth: true }));

  let drag = null;
  canvas.addEventListener("pointerdown", (e) => { drag = { x: e.clientX, y: e.clientY }; canvas.setPointerCapture(e.pointerId); });
  canvas.addEventListener("pointerup", () => { drag = null; });
  canvas.addEventListener("pointermove", (e) => {
    if (!drag) return;
    view.orbit(-(e.clientX - drag.x) * 0.4, (e.clientY - drag.y) * 0.4);
    drag = { x: e.clientX, y: e.clientY };
    draw();
  });
  canvas.addEventListener("wheel", (e) => { e.preventDefault(); view.zoom(e.deltaY > 0 ? 1.1 : 1 / 1.1); draw(); }, { passive: false });
  new ResizeObserver(draw).observe(canvas);
  window.addEventListener("hashchange", () => { state = stateFromHash(location.hash); rebuild(); });

  rebuild();
  document.body.dataset.ready = "true";
}

boot(main);
