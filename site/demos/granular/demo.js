import { boot } from "../../js/boot.js";
import { loadPhysics } from "../../js/engines/physics.js";
import { FramePacer, startFrameLoop } from "../../js/frame-pacer.js";
import { pickExecutor } from "../../js/renderer-select.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { bindControls, showReadouts, syncControls } from "./controls.js";
import { granularApi } from "./granular.js";
import { defaultMoistureForMaterial, stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const { bridge } = await loadPhysics(
    new URL("../../pkg/simbiguity_physics_wasm.wasm", import.meta.url),
  );
  const Granular = granularApi(bridge.exports);
  const exec = await pickExecutor(canvas, {
    webglAttributes: { antialias: true, preserveDrawingBuffer: true },
  });
  await new Promise((r) => setTimeout(r, 0));
  const demo = new Granular();

  function uploadAll() {
    for (const m of demo.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
  }

  const hashState = stateFromHash(location.hash);
  const ui = {
    preset: hashState.preset,
    material: hashState.material ?? "dry-sand",
    moisture: hashState.moisture ?? (hashState.preset === "damp-sand" ? 0.25 : 0.0),
    paused: true,
  };

  function refresh(forcedPaused = null) {
    uploadAll();
    const r = demo.readouts();
    ui.moisture = r.moisture;
    if (forcedPaused !== null) {
      ui.paused = forcedPaused;
      demo.pause(ui.paused);
    }
    syncControls(document, ui);
    showReadouts(document, r);
  }

  function applyPreset(name, overrides = {}) {
    ui.preset = name;
    demo.preset(name);
    if (overrides.material) {
      ui.material = overrides.material;
      demo.setMaterial(overrides.material);
    }
    if (overrides.moisture !== undefined && overrides.moisture !== null) {
      ui.moisture = overrides.moisture;
      demo.setMoisture(overrides.moisture);
    }
    if (overrides.steps !== undefined && overrides.steps !== null) {
      demo.seek(overrides.steps);
    }
    const paused = overrides.paused !== undefined && overrides.paused !== null ? overrides.paused : true;
    refresh(paused);
  }

  applyPreset(hashState.preset, {
    material: hashState.material,
    moisture: hashState.moisture,
    steps: hashState.steps,
    paused: hashState.paused,
  });
  await new Promise((r) => setTimeout(r, 0));

  bindControls(document, canvas, demo, {
    onPreset: (name) => applyPreset(name),
    onMaterial: (material) => {
      ui.material = material;
      ui.moisture = defaultMoistureForMaterial(material);
      demo.setMaterial(material);
      refresh(false);
    },
    onMoisture: (moisture) => {
      ui.moisture = moisture;
      demo.setMoisture(moisture);
      ui.paused = false;
      demo.pause(false);
      syncControls(document, ui);
      showReadouts(document, demo.readouts());
    },
    onReset: () => {
      demo.reset();
      refresh(false);
    },
    onPause: () => {
      ui.paused = !ui.paused;
      demo.pause(ui.paused);
      syncControls(document, ui);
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
