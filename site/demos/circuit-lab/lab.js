import { boot } from "../../js/boot.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { loadCircuits } from "../../js/engines/circuits.js";
import { BoardView } from "./components/board-view.js";
import { ExperimentControls } from "./components/experiment-controls.js";
import { ScopeView } from "./components/scope-view.js";
import { EXPERIMENTS } from "./experiments.js";
import { formatReadouts, readProbeValues, resolveExperimentName } from "./readouts.js";
import { readState, writeState } from "./state.js";

export { formatReadouts, resolveExperimentName };

/** Formats a Circuit Lab experiment readout map into labelled lines for display. */
export function formatLabReadouts(readouts) {
  return formatReadouts(readouts);
}

async function main() {
  const { Circuit } = await loadCircuits(new URL("../../pkg/simbiguity_circuits_wasm.wasm", import.meta.url));
  const boardView = new BoardView("board-canvas");
  await boardView.init();
  
  const scopeView = new ScopeView(document.getElementById("scope-canvas"));
  const bounceCanvas = document.getElementById("bounce-canvas");
  
  let loopId = null;
  let currentStop = null;
  let currentCircuit = null;
  
  const controls = new ExperimentControls(
    "experiment-select",
    "error-text",
    "readouts-container",
    (expName, params) => {
      writeState(expName, params);
      loadExperiment(expName, params);
    }
  );
  
  function loadExperiment(name, params) {
    if (currentStop) { currentStop(); currentStop = null; }
    if (loopId) { cancelAnimationFrame(loopId); loopId = null; }
    if (currentCircuit) currentCircuit.free();
    
    const resolvedName = resolveExperimentName(name);
    const exp = EXPERIMENTS[resolvedName];
    if (!exp) return;

    scopeView.reset();
    if (controls.renderControls) {
      controls.renderControls(exp.controls, resolvedName, params);
    }
    
    currentCircuit = new Circuit();
    let setupData;
    
    try {
      setupData = exp.setup(currentCircuit, params);
      boardView.loadLayout(setupData.layout);
      controls.clearError();
      scopeView.drawBounceDiagram(bounceCanvas, setupData.bounceDiagram || null);
    } catch (e) {
      controls.showError(e.message);
      return;
    }
    
    let last = performance.now();
    let timerId = null;
    const stepSize = setupData.sampleTime || 1e-4;
    let lastStep = null;
    const warmup = setupData.warmupSteps || 0;
    for (let i = 0; i < warmup; i++) {
      lastStep = currentCircuit.step(stepSize);
    }
    const stopLoop = () => {
      if (loopId) { cancelAnimationFrame(loopId); loopId = null; }
      if (timerId) { clearTimeout(timerId); timerId = null; }
    };
    const loop = (now) => {
      loopId = null;
      const dt = Math.min(1 / 30, Math.max(0, (now - last) / 1000));
      last = now;

      if (!setupData.isDc) {
        const simDt = dt * (params.timeScale || 1.0);
        let remaining = simDt;
        const maxIters = boardView.isSoftware ? 200 : 800;
        let iters = 0;
        while (remaining > 0 && iters++ < maxIters) {
          lastStep = currentCircuit.step(stepSize);
          remaining -= stepSize;
        }
      }

      boardView.renderFrame(dt);

      const s1 = readProbeValues(setupData.probes[0]);
      const s2 = readProbeValues(setupData.probes[1]);

      scopeView.draw(s1, s2, {
        timeDiv: params.timeDiv || setupData.scopeDefaults?.timeDiv || 0.001,
        voltsDiv: params.voltsDiv || setupData.scopeDefaults?.voltsDiv || 1,
        triggerLevel: params.triggerLevel || 0,
        triggerMode: setupData.scopeDefaults?.triggerMode,
        yOffset: setupData.scopeDefaults?.yOffset || 0,
        sampleTime: stepSize
      });

      controls.updateReadouts(formatLabReadouts(setupData.readouts(lastStep, [s1, s2])));
      if (document.body?.dataset && document.body.dataset.ready !== "true") {
        document.body.dataset.ready = "true";
      }

      if (boardView.isSoftware) {
        timerId = setTimeout(() => { loopId = requestAnimationFrame(loop); }, 16);
      } else {
        loopId = requestAnimationFrame(loop);
      }
    };
    // Render one frame immediately so readouts and 3D board populate right away.
    loop(performance.now());
    currentStop = stopLoop;
  }
  
  const initialState = readState();
  const initialExp = resolveExperimentName(initialState.experiment);
  if (controls.setExperiment) controls.setExperiment(initialExp, initialState.params);
  loadExperiment(initialExp, initialState.params);
  markReadyAfterFirstFrame();
}

if (typeof document !== "undefined") {
  boot(main);
}