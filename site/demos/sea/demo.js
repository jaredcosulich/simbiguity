import { boot } from "../../js/boot.js";
import { isMtDisabled, pickExecutor, preferWorker } from "../../js/engines/bridge.js";
import { createFrameScheduler } from "../../js/frame-scheduler.js";
import { loadWaves } from "../../js/engines/waves.js";
import { acquireGpuSimContext } from "../../js/gpu-sim.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain } from "../camera/unsupported.js";
import { bindControls } from "./controls.js";
import { createSeaBenchHook } from "./bench-hook.js";
import { createSeaController, yieldTask } from "./controller.js";
import { stateFromHash } from "./state.js";

async function main() {
  const canvas = document.getElementById("view");
  const cpuCanvas = document.getElementById("view-cpu");
  const unsupported = document.getElementById("unsupported");

  const initialState = stateFromHash(location.hash);
  const useWorker = preferWorker();
  const mtDisabled = isMtDisabled(location.search, location.hash);
  const { waves, isWorker, threads = 1 } = await loadWaves(
    new URL("../../pkg/simbiguity_waves_wasm.wasm", import.meta.url),
    { worker: useWorker, threads: useWorker, mtDisabled },
  );
  const isolated = Boolean(globalThis.crossOriginIsolated);
  if (document.body?.dataset) {
    document.body.dataset.simThread = isWorker ? "worker" : "main";
    document.body.dataset.simThreads = String(threads);
    document.body.dataset.crossOriginIsolated = String(isolated);
  }
  const exec = await pickExecutor(
    canvas,
    initialState.noFloat ? { floatTargets: false } : {},
  );
  await yieldTask();
  const gpuCtx = await acquireGpuSimContext({ exec, hash: location.hash });

  let cpuExecPromise = null;
  const ensureCpuExec = () => {
    if (cpuExecPromise) return cpuExecPromise;
    cpuExecPromise = (async () => {
      if (!cpuCanvas) return null;
      await yieldTask();
      try {
        return await pickExecutor(cpuCanvas, {
          search: "?webgpu=0",
          expose: false,
          webglAttributes: { antialias: false, preserveDrawingBuffer: true },
          ...(initialState.noFloat ? { floatTargets: false } : {}),
        });
      } catch {
        return null;
      }
    })();
    return cpuExecPromise;
  };
  await yieldTask();

  const measureCanvas = () =>
    canvasSize(canvas.clientWidth, canvas.clientHeight, Math.min(window.devicePixelRatio || 1, 1.5));

  const ctrl = createSeaController({
    doc: document,
    canvas,
    cpuCanvas,
    unsupported,
    exec,
    ensureCpuExec,
    gpuCtx,
    waves,
    drawFrame: drawOrExplain,
    measureCanvas,
  });

  bindControls(document, {
    onPatch: (patch) => { void ctrl.applyParams(patch); },
    onPreset: (preset) => { void ctrl.selectPreset(preset); },
    onToggleWeather: () => { void ctrl.toggleWeather(); },
    onReset: () => { void ctrl.resetView(); },
    onGpuRes: (res) => { void ctrl.setGpuResolution(res); },
    onToggleCompare: () => { void ctrl.toggleCompare(); },
    onToggleCpu: () => { void ctrl.toggleCpuFallback(); },
  });

  const scheduler = createFrameScheduler({ draw: () => ctrl.draw() });

  bindOrbitZoom(canvas, () => ctrl, () => {
    if (ctrl.isFrozen()) scheduler.requestRedraw();
  });
  if (cpuCanvas) {
    bindOrbitZoom(cpuCanvas, () => ctrl, () => {
      if (ctrl.isFrozen()) scheduler.requestRedraw();
    });
  }

  window.addEventListener("hashchange", () => { void ctrl.handleHashChange(); });

  window.__seaBench = createSeaBenchHook({ ctrl, waves, threads, isolated });

  await ctrl.initialize();
  document.body.dataset.ready = "true";

  new ResizeObserver(() => {
    const [w, h] = measureCanvas();
    if (canvas.width !== w || canvas.height !== h) scheduler.requestRedraw();
  }).observe(canvas);
}

boot(main);
