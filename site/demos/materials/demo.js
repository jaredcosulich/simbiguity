import { boot } from "../../js/boot.js";
import { pickExecutor } from "../../js/engines/bridge.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { readPhotoUrlFlags } from "../../js/photo-mode.js";
import { loadRender } from "../../js/engines/render.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { createGlassControls } from "./glass-controls.js";
import { createMetalControls } from "./metal-controls.js";
import { bindPanelControls, syncPanelControls } from "./panel-controls.js";
import { createPhotoController } from "./photo-controller.js";
import {
  hashWithPhoto,
  metalIndex,
  orbitPoseFromHash,
  parseDemoHash,
  scenePresetId,
} from "./state.js";

function collectPhotoElements(doc, photoToggle, photoSplit) {
  return {
    photoCanvas: doc.getElementById("photo-view"),
    viewport: doc.getElementById("viewport"),
    splitLine: doc.getElementById("split-line"),
    labelLive: doc.getElementById("label-live"),
    labelPhoto: doc.getElementById("label-photo"),
    viewHint: doc.getElementById("view-hint"),
    photoToggle,
    photoControls: doc.getElementById("photo-controls"),
    photoSplit,
    photoSplitValue: doc.getElementById("photo-split-value"),
    photoProgress: doc.getElementById("photo-progress"),
  };
}

function uploadViewTextures(exec, view) {
  for (const t of view.textures()) {
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  }
}

function uploadViewAssets(exec, view) {
  for (const m of view.meshes()) {
    exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
  }
  uploadViewTextures(exec, view);
}

function applySceneState(view, photoState, glassState, metalFilmState) {
  const preset = scenePresetId(photoState.scene);
  if (preset !== 0) view.setPhotoScene(preset);
  if (photoState.scene === "glass") {
    view.setGlass(glassState.ior, glassState.roughness, glassState.tint);
  }
  if (photoState.scene === "temper") {
    view.setMetalFilm(metalIndex(metalFilmState.metal), metalFilmState.film);
  }
  const pose = orbitPoseFromHash(location.hash);
  if (pose.yaw !== 0 || pose.pitch !== 0) {
    view.orbit(pose.yaw, pose.pitch);
  }
}

async function main() {
  const canvas = document.getElementById("view");
  const photoToggle = document.getElementById("photo-toggle");
  const photoSplit = document.getElementById("photo-split");

  const { Materials } = await loadRender(new URL("../../pkg/simbiguity_render_wasm.wasm", import.meta.url));
  const exec = await pickExecutor(canvas);
  await new Promise((resolve) => requestAnimationFrame(resolve));

  let { state, photoState, glassState, metalFilmState } = parseDemoHash(location.hash);
  let view = null;

  const photoFlags = readPhotoUrlFlags(location);
  const photo = createPhotoController(
    collectPhotoElements(document, photoToggle, photoSplit),
    () => view,
    () => photoState,
    {
      auto: true,
      liveCanvas: canvas,
      doc: document,
      allowFallback: photoFlags.allowFallback,
      forceUnavailable: photoFlags.forceUnavailable,
    },
  );

  function syncUrl() {
    history.replaceState(
      null,
      "",
      hashWithPhoto(state, photoState, glassState, metalFilmState) || location.pathname + location.search,
    );
  }

  function draw() {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, Math.min(window.devicePixelRatio || 1, 1.5));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(view.frame(w, h));
  }

  const glass = createGlassControls(document, {
    getScene: () => photoState.scene,
    getState: () => glassState,
    onChange: (next) => {
      glassState = next;
      syncUrl();
      if (view && photoState.scene === "glass") {
        photo.stop();
        view.setGlass(glassState.ior, glassState.roughness, glassState.tint);
        draw();
        if (photoState.photo) photo.start(false);
      }
    },
  });

  const metalFilm = createMetalControls(document, {
    getScene: () => photoState.scene,
    getState: () => metalFilmState,
    onChange: (next, { metalChanged }) => {
      metalFilmState = next;
      syncUrl();
      if (view && photoState.scene === "temper") {
        photo.stop();
        view.setMetalFilm(metalIndex(metalFilmState.metal), metalFilmState.film);
        if (metalChanged) uploadViewTextures(exec, view);
        draw();
        if (photoState.photo) photo.start(false);
      }
    },
  });

  function render() {
    draw();
    syncPanelControls(document, {
      readouts: view.readouts(),
      state,
      photoState,
      checkLights: Materials.checkLights,
    });
  }

  function rebuild({ waitForPhoto = false } = {}) {
    photo.stop();
    view?.free();
    view = new Materials({ distance: state.distance, lights: state.lights });
    applySceneState(view, photoState, glassState, metalFilmState);
    uploadViewAssets(exec, view);
    glass.sync();
    metalFilm.sync();
    render();
    photo.updateChrome();
    if (photoState.photo) {
      photo.start(waitForPhoto);
    } else {
      document.body.dataset.ready = "true";
    }
  }

  function go(next, nextPhoto = {}) {
    state = { ...state, ...next };
    photoState = { ...photoState, ...nextPhoto };
    syncUrl();
    rebuild();
  }

  bindPanelControls(document, go);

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

  rebuild({ waitForPhoto: photoState.photo && photoState.spp !== null });

  const frozenCamera = { orbit() {}, zoom() {} };
  bindOrbitZoom(canvas, () => (photoState.photo ? frozenCamera : view), () => {
    photo.notifyMotion();
    draw();
  });
  new ResizeObserver(() => {
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) draw();
  }).observe(canvas);
  window.addEventListener("hashchange", () => {
    ({ state, photoState, glassState, metalFilmState } = parseDemoHash(location.hash));
    rebuild({ waitForPhoto: photoState.photo && photoState.spp !== null });
  });
}

boot(main);
