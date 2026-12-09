import { boot } from "../../js/boot.js";
import { loadCircuit3D } from "../../js/simbiguity-render.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain } from "../camera/unsupported.js";
import { bindControls, syncControls } from "./controls.js";
import { KEY_TURN_RAD_PER_SEC, bindDragLook, bindWalkKeys } from "./input.js";
import { readoutText, writeReadouts } from "./readouts.js";
import { hashFromState, stateFromHash } from "./state.js";

const yieldTask = () => new Promise((r) => setTimeout(r, 0));

async function main() {
  const canvas = document.getElementById("view");
  const unsupported = document.getElementById("unsupported");
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  const { Landscape } = await loadCircuit3D(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  let state = stateFromHash(location.hash);

  const exec = await WebGL2Executor.create(gl, state.noFloat ? { floatTargets: false } : {});
  await yieldTask();
  const view = new Landscape(state);
  await yieldTask();
  for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
  for (const t of view.textures()) exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  await yieldTask();

  function applyState() {
    view.setSky(state.hour, state.turbidity);
    view.setView(state.view);
    view.setWorld(state.world);
    view.setDebugRings(state.rings);
  }

  function draw() {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    drawOrExplain(exec, view.frame(w, h), unsupported);
    writeReadouts(document, readoutText(view.readouts()));
  }

  function updateState(patch) {
    state = { ...state, ...patch };
    history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    applyState();
    syncControls(document, state);
    draw();
  }

  bindControls(
    document,
    updateState,
    () => updateState({ rings: !state.rings }),
    () => { view.reset(); draw(); },
  );
  bindDragLook(canvas, (dYaw, dPitch) => { view.look(dYaw, dPitch); draw(); });
  bindWalkKeys(window, ({ forward, strafe, turn }, dt) => {
    if (turn !== 0) view.look(turn * KEY_TURN_RAD_PER_SEC * dt, 0);
    if (forward !== 0 || strafe !== 0) view.step(forward, strafe, dt);
    draw();
  });

  new ResizeObserver(() => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) draw();
  }).observe(canvas);
  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    applyState();
    syncControls(document, state);
    draw();
  });

  syncControls(document, state);
  draw();
  document.body.dataset.ready = "true";
}

boot(main);
