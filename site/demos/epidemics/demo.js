// demo.js — interactive Epidemics on Contact Networks showcase powered by simbiguity-epidemics-wasm.

import { loadEpidemics } from "../../js/engines/epidemics.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { drawCurveChart } from "./chart-view.js";
import { showStatus, syncControls, wireControls } from "./controls.js";
import { drawVillage, pickVillager } from "./network-view.js";
import { renderReadouts } from "./readouts.js";
import { STEP_DT, formatHash, parseHash, stateForScene, stepsForTime } from "./state.js";

const byId = (id) => document.getElementById(id);

let api = null;
let sceneHandle = null;
let geom = null;
let hitLayout = null;
let state = parseHash(window.location.hash);
let rafId = 0;

function stopLoop() {
  if (rafId) {
    cancelAnimationFrame(rafId);
    rafId = 0;
  }
}

function updateHash() {
  const next = formatHash(state);
  if (window.location.hash !== next) {
    history.replaceState(null, "", next);
  }
}

function renderCurrent() {
  if (!sceneHandle) return;
  const snap = sceneHandle.snapshot();
  hitLayout = drawVillage(byId("village-canvas"), geom, snap, state);
  drawCurveChart(byId("curve-canvas"), snap, state);
  renderReadouts(document, snap, state);
  return snap;
}

function rebuildScene(advanceToStateTime = true) {
  stopLoop();
  syncControls(document, state);
  updateHash();
  if (!api) return;

  if (sceneHandle) {
    sceneHandle.free();
    sceneHandle = null;
  }
  sceneHandle = api.scene({
    scene: state.scene,
    network: state.network,
    r0: state.r0,
    vax: state.vax,
    strategy: state.strategy,
    dist: state.dist,
    isolate: state.isolate,
    seed: state.seed,
  });
  geom = sceneHandle.networkGeometry();

  if (advanceToStateTime && state.t > 0) {
    const steps = stepsForTime(state.t);
    if (steps > 0) sceneHandle.step(STEP_DT, steps);
  }
  renderCurrent();
  if (state.play) startLoop();
}

function startLoop() {
  stopLoop();
  const tick = () => {
    if (!state.play || !sceneHandle) return;
    sceneHandle.step(STEP_DT, 1);
    const snap = renderCurrent();
    state.t = snap.readouts.time;
    const stillActive =
      snap.readouts.infected > 0 ||
      snap.readouts.cmpInfected > 0 ||
      snap.readouts.time < 6;
    if (!stillActive || snap.readouts.time >= 100) {
      state.play = false;
      syncControls(document, state);
      updateHash();
      return;
    }
    rafId = requestAnimationFrame(tick);
  };
  rafId = requestAnimationFrame(tick);
}

async function main() {
  const villageCanvas = byId("village-canvas");
  villageCanvas?.addEventListener("click", (e) => {
    if (!sceneHandle || !hitLayout) return;
    const rect = villageCanvas.getBoundingClientRect();
    const personId = pickVillager(hitLayout, geom, e.clientX - rect.left, e.clientY - rect.top);
    if (personId === null) return;
    const action = e.shiftKey ? 1 : 0;
    sceneHandle.togglePerson(personId, action);
    renderCurrent();
    showStatus(
      document,
      action === 1
        ? `Introduced infection at villager #${personId}.`
        : `Vaccinated villager #${personId}.`,
    );
  });

  wireControls(document, window, {
    onSelectScene: (sceneKey) => {
      state = stateForScene(sceneKey);
      rebuildScene(true);
    },
    onTogglePlay: () => {
      if (!state.play && sceneHandle) {
        const snap = sceneHandle.snapshot();
        if (snap.readouts.infected === 0 && snap.readouts.cmpInfected === 0) {
          state.t = 0;
          state.play = true;
          rebuildScene(false);
          return;
        }
      }
      state.play = !state.play;
      syncControls(document, state);
      updateHash();
      if (state.play) startLoop();
      else stopLoop();
    },
    onStepDays: () => {
      if (!sceneHandle) return;
      sceneHandle.step(STEP_DT, Math.round(5 / STEP_DT));
      const snap = renderCurrent();
      state.t = snap.readouts.time;
      updateHash();
    },
    onNewSeed: () => {
      state.seed = ((state.seed + 1) % 997) + 1;
      rebuildScene(true);
      showStatus(document, `Re-seeded outbreak with seed ${state.seed}.`);
    },
    onReset: () => {
      state.t = 0;
      state.play = false;
      rebuildScene(false);
      showStatus(document, "Reset outbreak to day 0.");
    },
    onParamChange: (key, value) => {
      state[key] = value;
      rebuildScene(true);
    },
    onHashChange: (hash) => {
      state = parseHash(hash);
      rebuildScene(true);
    },
  });

  try {
    api = await loadEpidemics(
      new URL("../../pkg/simbiguity_epidemics_wasm.wasm", import.meta.url),
    );
    rebuildScene(true);
    markReadyAfterFirstFrame();
  } catch (err) {
    showStatus(document, `Could not load epidemics WASM bridge: ${err?.message ?? err}`);
  }
}

main();
