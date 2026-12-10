import { boot } from "../../js/boot.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { loadCircuit3D } from "../../js/simbiguity-render.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { showFailure } from "./failure-card.js";
import { fitCanvas } from "./fit-canvas.js";
import { renderLog } from "./log-list.js";
import { bindPicker, markPressed } from "./model-picker.js";
import { renderFileName, renderReadouts } from "./readouts-panel.js";
import { failedReason, failureLog, hashFromState, logLines, stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const { Model } = await loadCircuit3D(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  const exec = await WebGL2Executor.create(gl);
  const models = new URL("../../models/", import.meta.url);

  let state = stateFromHash(location.hash);
  let view = null;
  let loading = 0;

  function draw() {
    if (!view) return;
    exec.execute(view.frame(...fitCanvas(canvas, window.devicePixelRatio)));
  }

  const logList = document.getElementById("log");

  async function rebuild() {
    const ticket = ++loading;
    markPressed(document, state.model);
    renderFileName(document, state.model);
    const bytes = new Uint8Array(await (await fetch(new URL(`${state.model}.sbmesh`, models))).arrayBuffer());
    const log = await fetch(new URL(`${state.model}.import.txt`, models))
      .then((r) => (r.ok ? r.text() : ""))
      .catch(() => "");
    if (ticket !== loading) return;

    view?.free();
    view = null;
    try {
      view = Model.fromBytes(bytes);
    } catch (e) {
      showFailure(document, canvas, failedReason(e.message));
      renderReadouts(document, null);
      renderLog(logList, failureLog(log, bytes.length));
      document.body.dataset.ready = "true";
      return;
    }
    showFailure(document, canvas, null);
    for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    for (const t of view.textures()) exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    draw();
    renderReadouts(document, view.readouts());
    renderLog(logList, logLines(log));
    document.body.dataset.ready = "true";
  }

  function go(next) {
    state = { ...state, ...next };
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    rebuild();
  }

  bindPicker(document, (model) => go({ model }));
  bindOrbitZoom(canvas, () => view, draw);
  new ResizeObserver(draw).observe(canvas);
  window.addEventListener("hashchange", () => { state = stateFromHash(location.hash); rebuild(); });

  await rebuild();
}

boot(main);
