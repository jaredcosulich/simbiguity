// controller.js — stateful WebGL2/WASM loop and UI interaction controller for
// the 3D Evolution & Peppered Moth woodland showcase.

import { canvasSize } from "../circuit-3d/pointer.js";
import { drawAlleleChart } from "./allele-chart.js";
import { bindControls, syncControls, syncInputs } from "./controls.js";
import { writeReadouts } from "./readouts.js";
import { defaultStateForPreset, hashFromState, stateFromHash } from "./state.js";

/** Live generation cadence (ms) so software WebGL stays responsive. */
export const LIVE_STEP_INTERVAL_MS = 320;

/** Generations advanced per live animation tick. */
export const LIVE_STEP_GENS = 1;

/** Uploads every dynamic bark/floor texture owned by `sim` to WebGL2. */
export function uploadSceneTextures(sim, exec) {
  for (const t of sim.textures()) {
    exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  }
}

/** Uploads meshes when `sim.meshVersion()` advances, returning the latest version. */
export function syncSceneMeshes(sim, exec, uploadedVersion) {
  const v = sim.meshVersion();
  if (v !== uploadedVersion) {
    for (const m of sim.meshes()) {
      exec.uploadMesh(m.id, m.vertices, m.indices, m.surface, null, m.skin ?? null);
    }
    return v;
  }
  return uploadedVersion;
}

function buildHandlers(ctx) {
  return {
    onPreset: (preset) => {
      ctx.go({ ...defaultStateForPreset(preset), still: false });
    },
    onStepGens: (gens) => {
      ctx.getSim()?.advance(gens);
      ctx.syncFromReadouts();
      ctx.draw();
    },
    onTogglePause: () => ctx.togglePause(),
    onRestart: () => {
      ctx.go({ ...defaultStateForPreset(ctx.getState().preset), still: false });
    },
    onYear: (year) => {
      const sim = ctx.getSim();
      if (!sim) return;
      sim.setYear(year);
      ctx.syncFromReadouts();
      ctx.refreshFrame();
    },
    onSoot: (soot) => {
      const sim = ctx.getSim();
      if (!sim) return;
      const next = { ...ctx.getState(), soot };
      ctx.setState(next);
      sim.setSoot(soot);
      ctx.refreshFrame();
    },
    onPopulation: (n) => {
      const sim = ctx.getSim();
      if (!sim) return;
      const next = { ...ctx.getState(), n };
      ctx.setState(next);
      sim.setPopulation(n);
      syncInputs(ctx.doc, next);
      ctx.draw();
    },
    onPredation: (predation) => {
      const sim = ctx.getSim();
      if (!sim) return;
      const next = { ...ctx.getState(), predation };
      ctx.setState(next);
      sim.setPredation(predation);
      ctx.draw();
    },
    onDominance: (dominance) => {
      const sim = ctx.getSim();
      if (!sim) return;
      const next = { ...ctx.getState(), dominance };
      ctx.setState(next);
      sim.setDominance(dominance);
      syncInputs(ctx.doc, next);
      ctx.draw();
    },
    onMigration: (migration) => {
      const sim = ctx.getSim();
      if (!sim) return;
      const next = { ...ctx.getState(), migration };
      ctx.setState(next);
      sim.setMigration(migration);
      ctx.draw();
    },
  };
}

/** Enriches cline-mode readouts with Nagylaki width and closed-form profile via the bridge. */
export function enrichClineTheoryReadouts(sim, r) {
  if (
    !r ||
    r.preset !== "cline" ||
    typeof sim?.stepClineWidth !== "function" ||
    !Number.isFinite(r.clineSelectionS) ||
    r.clineSelectionS <= 0
  ) {
    return r;
  }
  const theoryWidth = sim.stepClineWidth(r.migration, r.clineSelectionS);
  if (Number.isFinite(theoryWidth)) {
    r.clineTheoryWidth = theoryWidth;
  }
  if (
    typeof sim.stepClineFrequency === "function" &&
    Array.isArray(r.cline) &&
    r.cline.length > 0 &&
    (!Array.isArray(r.clineTheory) || r.clineTheory.length !== r.cline.length)
  ) {
    const split = r.cline.length / 2;
    r.clineTheory = r.cline.map((_, i) =>
      sim.stepClineFrequency(r.migration, r.clineSelectionS, i + 0.5 - split),
    );
  }
  return r;
}

/** Applies any non-default URL/UI state parameters onto a fresh scene. */
export function applyStateToScene(sim, state) {
  const defaults = defaultStateForPreset(state.preset);
  if (state.n !== defaults.n) sim.setPopulation(state.n);
  if (Math.abs(state.predation - defaults.predation) > 1e-4) {
    sim.setPredation(state.predation);
  }
  if (Math.abs(state.dominance - defaults.dominance) > 1e-4) {
    sim.setDominance(state.dominance);
  }
  if (Math.abs(state.migration - defaults.migration) > 1e-4) {
    sim.setMigration(state.migration);
  }
  if (state.yearExplicit) {
    sim.setYear(state.year);
  } else if (state.sootExplicit) {
    sim.setSoot(state.soot);
  }
  if (state.gen > 0) {
    sim.advance(state.gen);
  }
}

function createStepScheduler({ win, isPaused, getSim, getPreset, onStep }) {
  let stepTimer = null;
  const clear = () => {
    if (stepTimer !== null) {
      win.clearTimeout(stepTimer);
      stepTimer = null;
    }
  };
  const runOne = () => {
    stepTimer = null;
    if (isPaused() || !getSim()) return;
    const preset = getPreset();
    if (preset === "drift-lab" || preset === "cline") {
      onStep();
      if (!isPaused()) stepTimer = win.setTimeout(runOne, LIVE_STEP_INTERVAL_MS);
    }
  };
  const schedule = () => {
    clear();
    const preset = getPreset();
    if (!isPaused() && getSim() && (preset === "drift-lab" || preset === "cline")) {
      stepTimer = win.setTimeout(runOne, LIVE_STEP_INTERVAL_MS);
    }
  };
  return { clear, schedule };
}

/**
 * Creates the controller managing the active `EvolutionScene`, GPU mesh and
 * texture synchronization, live stepping timer, and DOM control bindings.
 */
export function createEvolutionController({
  canvas,
  chartCanvas,
  evolution,
  exec,
  doc = document,
  win = window,
}) {
  let state = stateFromHash(win.location.hash);
  let sim = null;
  let paused = state.still;
  let uploadedVersion = -1;

  const draw = () => {
    if (!sim) return;
    uploadedVersion = syncSceneMeshes(sim, exec, uploadedVersion);
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, win.devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    exec.execute(sim.frame(w, h));
    const r = enrichClineTheoryReadouts(sim, sim.readouts());
    writeReadouts(doc, r);
    drawAlleleChart(chartCanvas, r);
  };

  const refreshFrame = () => {
    if (!sim) return;
    uploadSceneTextures(sim, exec);
    draw();
  };

  const syncFromReadouts = () => {
    if (!sim) return;
    const r = sim.readouts();
    state = {
      ...state,
      year: r.year,
      soot: r.soot,
      n: r.n,
      predation: r.predation,
      dominance: r.dominance,
      migration: r.migration,
    };
    syncInputs(doc, state);
  };

  const scheduler = createStepScheduler({
    win,
    isPaused: () => paused,
    getSim: () => sim,
    getPreset: () => state.preset,
    onStep: () => {
      sim.advance(LIVE_STEP_GENS);
      draw();
    },
  });

  const updateHash = () => {
    const nextHash = hashFromState(state);
    win.history.replaceState(null, "", nextHash);
  };

  const rebuild = () => {
    sim?.free();
    uploadedVersion = -1;
    sim = evolution.scene(state.preset);
    applyStateToScene(sim, state);
    syncFromReadouts();
    syncControls(doc, state, paused);
    uploadSceneTextures(sim, exec);
    draw();
    scheduler.schedule();
  };

  const go = (patch) => {
    state = { ...state, ...patch, sootExplicit: false, yearExplicit: false };
    paused = state.still;
    updateHash();
    rebuild();
  };

  const togglePause = () => {
    paused = !paused;
    syncControls(doc, state, paused);
    scheduler.schedule();
  };

  const applyHash = (hash) => {
    state = stateFromHash(hash);
    paused = state.still;
    rebuild();
  };

  bindControls(
    doc,
    buildHandlers({
      doc,
      getState: () => state,
      setState: (s) => {
        state = s;
      },
      getSim: () => sim,
      go,
      draw,
      refreshFrame,
      syncFromReadouts,
      togglePause,
    }),
  );

  return {
    getSim: () => sim,
    getState: () => state,
    draw,
    rebuild,
    applyHash,
    togglePause,
    dispose: () => {
      scheduler.clear();
      sim?.free();
      sim = null;
    },
  };
}
