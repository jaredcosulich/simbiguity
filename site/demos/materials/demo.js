import { boot } from "../../js/boot.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { loadCircuit3D } from "../../js/simbiguity-render.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { ninthVerdict, readoutText } from "./readouts.js";
import { createPhotoController } from "./photo-controller.js";
import {
  hashWithPhoto,
  photoStateFromHash,
  scenePresetId,
  stateFromHash,
} from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const photoToggle = document.getElementById("photo-toggle");
  const photoSplit = document.getElementById("photo-split");

  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const { Materials } = await loadCircuit3D(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  const exec = await WebGL2Executor.create(gl);

  let state = stateFromHash(location.hash);
  let photoState = photoStateFromHash(location.hash);
  let view = null;

  const photo = createPhotoController(
    {
      photoCanvas: document.getElementById("photo-view"),
      viewport: document.getElementById("viewport"),
      splitLine: document.getElementById("split-line"),
      labelLive: document.getElementById("label-live"),
      labelPhoto: document.getElementById("label-photo"),
      viewHint: document.getElementById("view-hint"),
      photoToggle,
      photoControls: document.getElementById("photo-controls"),
      photoSplit,
      photoSplitValue: document.getElementById("photo-split-value"),
      photoProgress: document.getElementById("photo-progress"),
    },
    () => view,
    () => photoState,
  );

  function rebuild({ waitForPhoto = false } = {}) {
    photo.stop();
    view?.free();
    view = new Materials({ distance: state.distance, lights: state.lights });
    const preset = scenePresetId(photoState.scene);
    if (preset !== 0) view.setPhotoScene(preset);
    for (const m of view.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
    render();
    photo.updateChrome();
    if (photoState.photo) {
      photo.start(waitForPhoto);
    } else {
      document.body.dataset.ready = "true";
    }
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
      b.setAttribute("aria-pressed", String(photoState.scene === "materials" && Number(b.dataset.distance) === state.distance && state.lights === 1));
    }
    for (const b of document.querySelectorAll("[data-lights]")) {
      b.setAttribute("aria-pressed", String(photoState.scene === "materials" && Number(b.dataset.lights) === state.lights));
    }
    for (const b of document.querySelectorAll("[data-scene]")) {
      b.setAttribute("aria-pressed", String(b.dataset.scene === photoState.scene));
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

  function syncUrl() {
    history.replaceState(null, "", hashWithPhoto(state, photoState) || location.pathname + location.search);
  }

  function go(next, nextPhoto = {}) {
    state = { ...state, ...next };
    photoState = { ...photoState, ...nextPhoto };
    syncUrl();
    rebuild();
  }

  for (const b of document.querySelectorAll("[data-distance]")) {
    b.addEventListener("click", () => go({ distance: Number(b.dataset.distance), lights: 1 }, { scene: "materials" }));
  }
  for (const b of document.querySelectorAll("[data-lights]")) {
    b.addEventListener("click", () => go({ lights: Number(b.dataset.lights) }, { scene: "materials" }));
  }
  for (const b of document.querySelectorAll("[data-scene]")) {
    b.addEventListener("click", () => go({}, { scene: b.dataset.scene }));
  }
  document.getElementById("ninth").addEventListener("click", () => go({ ninth: true }));

  photoToggle.addEventListener("click", () => {
    photoState = { ...photoState, photo: !photoState.photo, spp: null };
    syncUrl();
    photo.updateChrome();
    if (photoState.photo) photo.start(false);
  });

  photoSplit.addEventListener("input", () => {
    photoState = { ...photoState, split: Number(photoSplit.value) / 100 };
    photo.applySplit();
    syncUrl();
  });

  const frozenCamera = { orbit() {}, zoom() {} };
  bindOrbitZoom(canvas, () => (photoState.photo ? frozenCamera : view), draw);
  new ResizeObserver(draw).observe(canvas);
  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    photoState = photoStateFromHash(location.hash);
    rebuild({ waitForPhoto: photoState.photo && photoState.spp !== null });
  });

  rebuild({ waitForPhoto: photoState.photo && photoState.spp !== null });
}

boot(main);
