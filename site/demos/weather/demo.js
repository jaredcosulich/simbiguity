import { boot } from "../../js/boot.js";
import { createFrameScheduler } from "../../js/frame-scheduler.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { loadRender } from "../../js/engines/render.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain } from "../camera/unsupported.js";
import { bindControls, bindHour, pressedStates, syncControls, syncHour } from "../sun/controls.js";
import { TICK_SLICE, tickSlices } from "./hold.js";
import { altitudeText, cloudReadoutText, readoutText, writeReadouts } from "./readouts.js";
import { seedFromInput } from "./seed.js";
import {
  CHOICES, SPEEDS, VIEWS, advanceHour, defaultAltitudeForView, hashFromState, mergeWeatherState,
  stateFromHash,
} from "./state.js";

const ALL_CHOICES = Object.freeze({ ...CHOICES, view: VIEWS, speed: SPEEDS });

async function main() {
  const canvas = document.getElementById("view");
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  const { Weather } = await loadRender(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  let state = stateFromHash(location.hash);
  const yieldTask = () => new Promise((r) => setTimeout(r, 0));
  const exec = await WebGL2Executor.create(gl, state.noFloat ? { floatTargets: false } : {});
  await yieldTask();
  const view = new Weather(state);
  for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
  const vol = view.cloudVolume();
  if (vol) exec.uploadVolume(0, vol.size, vol.size, vol.size, vol.data, true);
  await yieldTask();
  const slider = document.getElementById("hour");
  const seed = document.getElementById("seed");
  const altRow = document.getElementById("alt-row");
  const altSlider = document.getElementById("alt");
  const altOut = document.getElementById("alt-out");
  let lastView = "room";

  function syncAltUi(info) {
    const mode = state.view ?? "room";
    const outdoor = mode !== "room";
    altRow.hidden = !outdoor;
    if (!outdoor) return;
    const alt = state.alt ?? defaultAltitudeForView(mode, info);
    altSlider.value = String(alt);
    altOut.textContent = altitudeText(alt);
  }

  function draw() {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    drawOrExplain(exec, view.frame(w, h), document.getElementById("unsupported"));
    writeReadouts(document, readoutText(view.readouts()));
    const info = view.cloudInfo();
    if (info) writeReadouts(document, cloudReadoutText(info));
  }

  function syncUi(updateWeather = true) {
    const mode = state.view ?? "room";
    const speed = state.speed ?? "1";
    if (updateWeather) view.set(state);
    if (mode !== lastView) {
      view.setView(mode);
      lastView = mode;
    }
    if (mode !== "room" && state.alt !== null && state.alt !== undefined) {
      view.setAltitude(state.alt);
    }
    syncHour(slider, document.getElementById("time"), state.hour);
    syncControls(document, pressedStates({ ...state, view: mode, speed }, ALL_CHOICES));
    syncAltUi(view.cloudInfo());
    seed.value = String(state.seed);
    seed.disabled = state.sky !== "seeded";
  }

  const scheduler = createFrameScheduler({ draw });

  function render() {
    syncUi(true);
    scheduler.requestRedraw();
  }

  function go(next, { replace = true } = {}) {
    state = mergeWeatherState(state, next);
    if (replace) history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);
    render();
  }

  bindControls(document, Object.keys(ALL_CHOICES), go);
  bindHour(slider, go);
  altSlider.addEventListener("input", () => {
    const a = Number(altSlider.value);
    if (Number.isFinite(a)) go({ alt: a });
  });
  seed.addEventListener("change", () => {
    const v = seedFromInput(seed.value);
    if (v !== null) go({ seed: v });
  });

  bindOrbitZoom(canvas, () => view, () => scheduler.requestRedraw());
  new ResizeObserver(() => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) scheduler.requestRedraw();
  }).observe(canvas);
  window.addEventListener("hashchange", () => { state = stateFromHash(location.hash); render(); });

  if (state.t !== null) {
    // A held moment: sync view, run the curtain, rain and cloud drift
    // in bounded chunks yielding to the event loop, then draw once cleanly.
    syncUi(false);
    const slices = tickSlices(state.t);
    for (let i = 0; i < slices.length; i++) {
      view.tick(slices[i]);
      if ((i + 1) % 30 === 0) await yieldTask();
    }
    await yieldTask();
    draw();
  } else {
    syncUi(false);
    draw();
    let last = performance.now();
    const loop = (now) => {
      const dt = Math.min(TICK_SLICE, (now - last) / 1000);
      last = now;
      const mult = Number(state.speed ?? "1");
      if (mult > 0) {
        view.tick(dt);
        if (mult > 1) {
          state = { ...state, hour: advanceHour(state.hour, dt, mult) };
          view.set(state);
          syncHour(slider, document.getElementById("time"), state.hour);
        }
      }
      draw();
      requestAnimationFrame(loop);
    };
    requestAnimationFrame(loop);
  }
  document.body.dataset.ready = "true";
}

boot(main);
