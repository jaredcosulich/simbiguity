// Pure scene lifecycle, camera presets, click routing, and control-bar actions
// for the 3D Earthquakes & Building Resonance demo.

import {
  handleTerrainPickWorker,
  stepAnimationFrameWorker,
  stepInitialSceneWorker,
} from "./worker-scene-actions.js";

/** Applies the near-epicentre or 40 km far-field camera framing. */
export function applyCameraPreset(engine, state) {
  if (state.scene !== "town" && state.scene !== "waves") return null;
  if (state.cameraView === "far") {
    return engine.setCamera(15.0, 0.2, 0.0, 0.55, 0.34, 24.0);
  }
  return engine.setCamera(3.0, -0.5, 0.0, 0.42, 0.40, 42.0);
}

/** Creates and pre-steps the requested quakes scene deterministically from `state`. */
export function stepInitialScene(engine, state) {
  if (engine.isWorker) return stepInitialSceneWorker(engine, state);
  engine.setTimeScale(state.timeScale);
  engine.setVisualGain(state.visualGain);

  if (state.scene === "block") {
    engine.createScene({
      scene: "block",
      paramA: state.blocks,
      paramB: state.speed,
      seed: state.seed,
    });
    return engine.step(state.steps > 0 ? state.steps : 160, 0.05);
  }
  if (state.scene === "ofc") {
    engine.createScene({
      scene: "ofc",
      paramA: state.alpha,
      paramB: 16000,
      seed: state.seed,
    });
    return engine.step(state.steps > 0 ? state.steps : 10, 0.05);
  }
  if (state.scene === "triangulate") {
    engine.createScene({
      scene: "triangulate",
      paramA: state.magnitude,
      paramB: 0,
      seed: state.seed,
    });
    engine.triggerQuake(state.epiX, state.epiY, state.magnitude);
    engine.setTimeScale(1.0);
    const s = engine.step(state.steps > 0 ? state.steps : 90, 0.25);
    engine.setTimeScale(state.timeScale);
    return s;
  }
  if (state.scene === "waves") {
    engine.createScene({
      scene: "waves",
      paramA: state.magnitude,
      paramB: 0,
      seed: state.seed,
    });
    engine.setTimeScale(1.0);
    const s = engine.step(state.steps > 0 ? state.steps : 50, 0.2);
    engine.setTimeScale(state.timeScale);
    return s;
  }
  engine.createScene({
    scene: "town",
    paramA: state.magnitude,
    paramB: 10.0,
    seed: state.seed,
  });
  engine.setTimeScale(1.0);
  const s = engine.step(state.steps > 0 ? state.steps : 46, 0.12);
  engine.setTimeScale(state.timeScale);
  return s;
}

/** Advances one live animation step for the active scene. */
export function stepAnimationFrame(engine, state, snap) {
  if (engine.isWorker) return stepAnimationFrameWorker(engine, state, snap);
  if (state.scene === "block" || state.scene === "ofc") {
    return engine.step(1, 1 / 30);
  }
  if (state.scene === "triangulate") {
    if (snap && snap.readouts.timeS >= snap.readouts.windowS) {
      engine.triggerQuake(snap.readouts.trueX, snap.readouts.trueY, state.magnitude);
    }
    return engine.step(1, 0.35);
  }
  if (snap && snap.readouts.timeS >= snap.readouts.windowS) {
    const ex = state.scene === "town" ? -10.0 : 0.0;
    engine.triggerQuake(ex, 0.0, state.magnitude);
  }
  return engine.step(1, 0.22);
}

/** Routes a 3D terrain pick `{ xKm, yKm }` to the appropriate engine action. */
export function handleTerrainPick(engine, state, snap, hit, stationState) {
  if (!snap || !hit) return null;
  if (engine.isWorker) return handleTerrainPickWorker(engine, state, snap, hit, stationState);
  if (state.scene === "triangulate") {
    const xKm = hit.xKm / 0.16;
    const yKm = hit.yKm / 0.16;
    if (state.tool === "station") {
      const next = engine.setStation(stationState.index, xKm, yKm);
      stationState.index = (stationState.index + 1) % 3;
      return next;
    }
    state.epiX = xKm;
    state.epiY = yKm;
    engine.triggerQuake(xKm, yKm, state.magnitude);
    return engine.step(30, 0.25);
  }
  if (state.scene === "ofc") {
    const gx = Math.round(((hit.xKm + 20) / 40) * (snap.gridWidth || 36));
    const gy = Math.round(((hit.yKm + 20) / 40) * (snap.gridHeight || 36));
    return engine.triggerQuake(gx, gy, 0);
  }
  if (state.scene === "town" || state.scene === "waves") {
    engine.triggerQuake(hit.xKm, hit.yKm, state.magnitude);
    return engine.step(12, 0.15);
  }
  return null;
}

/** Builds the callback table passed to `Controls`. */
export function createControlHandlers(ctx) {
  const applySnapAndDraw = (res) => {
    if (res && typeof res.then === "function") {
      void res.then((s) => {
        if (s) ctx.setSnap(s);
        ctx.draw();
      });
      return;
    }
    if (res) ctx.setSnap(res);
    ctx.draw();
  };

  return {
    onTogglePlay: () => {
      const state = ctx.getState();
      state.play = !state.play;
      ctx.syncControls();
      if (state.play) ctx.scheduleNext();
      else ctx.clearStepTimer();
    },
    onStep: () => {
      const state = ctx.getState();
      if (state.scene === "ofc") applySnapAndDraw(ctx.engine.step(20, 1 / 30));
      else if (state.scene === "block") applySnapAndDraw(ctx.engine.step(60, 1 / 30));
      else applySnapAndDraw(ctx.engine.step(10, 0.2));
    },
    onReset: () => {
      ctx.getState().steps = 0;
      ctx.build();
    },
    onSelectBlocks: (blocks, speed) => {
      const state = ctx.getState();
      if (state.blocks === blocks) return;
      ctx.setState({ ...state, blocks, speed });
      ctx.build();
    },
    onSpeed: (speed) => {
      const state = ctx.getState();
      state.speed = speed;
      ctx.syncControls();
      if (state.scene === "block") {
        applySnapAndDraw(ctx.engine.setParams(state.speed, -1, -1));
      }
    },
    onAlpha: (alpha) => {
      const state = ctx.getState();
      state.alpha = alpha;
      ctx.syncControls();
      if (state.scene === "ofc") ctx.build();
    },
    onMagnitude: (magnitude) => {
      const state = ctx.getState();
      state.magnitude = magnitude;
      ctx.syncControls();
      if (state.scene === "town" || state.scene === "triangulate" || state.scene === "waves") {
        applySnapAndDraw(ctx.engine.setParams(state.magnitude, -1, -1));
      }
    },
    onTimeScale: (timeScale) => {
      ctx.getState().timeScale = timeScale;
      ctx.engine.setTimeScale(timeScale);
      ctx.syncControls();
    },
    onVisualGain: (visualGain) => {
      ctx.getState().visualGain = visualGain;
      const done = ctx.engine.setVisualGain(visualGain);
      ctx.syncControls();
      if (done && typeof done.then === "function") {
        void done.then(() => applySnapAndDraw(ctx.engine.snapshot()));
      } else {
        applySnapAndDraw(ctx.engine.snapshot());
      }
    },
    onCameraView: (cameraView) => {
      const state = ctx.getState();
      state.cameraView = cameraView;
      ctx.syncControls();
      const done = applyCameraPreset(ctx.engine, state);
      ctx.syncUrl();
      if (done && typeof done.then === "function") {
        void done.then(() => ctx.draw());
      } else {
        ctx.draw();
      }
    },
    onTool: (tool) => {
      ctx.getState().tool = tool;
      ctx.syncControls();
    },
    onReplay: () => {
      const snap = ctx.getSnap();
      const state = ctx.getState();
      if (!snap) return;
      let res = null;
      if (state.scene === "triangulate") {
        res = ctx.engine.triggerQuake(snap.readouts.trueX, snap.readouts.trueY, state.magnitude);
      } else if (state.scene === "town") {
        res = ctx.engine.triggerQuake(-10.0, 0.0, state.magnitude);
      } else if (state.scene === "waves") {
        res = ctx.engine.triggerQuake(0.0, 0.0, state.magnitude);
      }
      applySnapAndDraw(res);
      ctx.scheduleNext();
    },
  };
}
