import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  applyCameraPreset,
  createControlHandlers,
  handleTerrainPick,
  stepAnimationFrame,
  stepInitialScene,
} from "./scene-controller.js";

function makeFakeEngine() {
  const log = [];
  const snap = {
    gridWidth: 36,
    gridHeight: 36,
    readouts: { timeS: 10, windowS: 45, trueX: 12, trueY: -8 },
  };
  return {
    log,
    snap,
    setTimeScale: (v) => log.push(["timeScale", v]),
    setVisualGain: (v) => log.push(["visualGain", v]),
    setCamera: (...a) => log.push(["camera", ...a]),
    createScene: (cfg) => { log.push(["create", cfg.scene]); return snap; },
    step: (n, dt) => { log.push(["step", n, dt]); return snap; },
    setParams: (...a) => { log.push(["params", ...a]); return snap; },
    triggerQuake: (...a) => { log.push(["trigger", ...a]); return snap; },
    setStation: (...a) => { log.push(["station", ...a]); return snap; },
    snapshot: () => snap,
  };
}

describe("applyCameraPreset", () => {
  // Applies near and far camera presets for town and waves and ignores other scenes
  it("frames near and far viewpoints on town and waves scenes", () => {
    const eng = makeFakeEngine();
    applyCameraPreset(eng, { scene: "town", cameraView: "far" });
    applyCameraPreset(eng, { scene: "waves", cameraView: "near" });
    applyCameraPreset(eng, { scene: "ofc", cameraView: "far" });
    assert.equal(eng.log.length, 2);
    assert.equal(eng.log[0][1], 15.0);
    assert.equal(eng.log[1][1], 3.0);
  });
});

describe("stepInitialScene", () => {
  // Initializes and deterministically pre-steps every quakes scene preset
  it("creates and steps block, ofc, triangulate, waves, and town presets", () => {
    for (const scene of ["block", "ofc", "triangulate", "waves", "town"]) {
      const eng = makeFakeEngine();
      const s = stepInitialScene(eng, {
        scene,
        blocks: 1,
        speed: 0.28,
        alpha: 0.22,
        magnitude: 6.0,
        timeScale: 0.4,
        visualGain: 12,
        seed: 42,
        steps: 0,
        epiX: 18,
        epiY: -12,
      });
      assert.equal(s, eng.snap);
      assert.ok(eng.log.some((c) => c[0] === "create" && c[1] === scene));
      assert.ok(eng.log.some((c) => c[0] === "step"));
    }
  });
});

describe("stepAnimationFrame", () => {
  // Advances frames per scene and automatically replays when time reaches window end
  it("steps live scenes and triggers replay at window completion", () => {
    const eng = makeFakeEngine();
    stepAnimationFrame(eng, { scene: "block", magnitude: 6.0 }, eng.snap);
    stepAnimationFrame(
      eng,
      { scene: "triangulate", magnitude: 6.2 },
      { readouts: { timeS: 60, windowS: 60, trueX: 18, trueY: -12 } },
    );
    stepAnimationFrame(
      eng,
      { scene: "town", magnitude: 6.0 },
      { readouts: { timeS: 45, windowS: 45 } },
    );
    assert.ok(eng.log.some((c) => c[0] === "trigger" && c[1] === 18));
    assert.ok(eng.log.some((c) => c[0] === "trigger" && c[1] === -10));
  });
});

describe("handleTerrainPick", () => {
  // Routes 3D terrain hits to station move, epicentre trigger, OFC cell stress, or town quake
  it("dispatches terrain picks across triangulate, ofc, town, and block scenes", () => {
    const eng = makeFakeEngine();
    const stIdx = { index: 0 };
    const st = { scene: "triangulate", tool: "station", magnitude: 6.0, epiX: 0, epiY: 0 };
    handleTerrainPick(eng, st, eng.snap, { xKm: 1.6, yKm: -1.6 }, stIdx);
    assert.equal(stIdx.index, 1);

    st.tool = "trigger";
    handleTerrainPick(eng, st, eng.snap, { xKm: 3.2, yKm: 1.6 }, stIdx);
    assert.equal(Math.round(st.epiX), 20);

    handleTerrainPick(eng, { scene: "ofc" }, eng.snap, { xKm: 0, yKm: 0 }, stIdx);
    handleTerrainPick(eng, { scene: "town", magnitude: 6.5 }, eng.snap, { xKm: -5, yKm: 2 }, stIdx);
    assert.equal(handleTerrainPick(eng, { scene: "block" }, eng.snap, { xKm: 0, yKm: 0 }, stIdx), null);
    assert.ok(eng.log.some((c) => c[0] === "station"));
    assert.ok(eng.log.some((c) => c[0] === "trigger" && c[1] === -5));
  });
});

describe("createControlHandlers", () => {
  // Wires all control callbacks to state mutation, engine params, and redraws
  it("invokes engine updates, camera switches, and replay callbacks", () => {
    const eng = makeFakeEngine();
    let state = {
      scene: "town",
      blocks: 1,
      speed: 0.28,
      alpha: 0.22,
      magnitude: 6.0,
      timeScale: 0.4,
      visualGain: 12,
      cameraView: "near",
      tool: "trigger",
      steps: 10,
      play: true,
    };
    let snap = eng.snap;
    let draws = 0;
    let builds = 0;
    const handlers = createControlHandlers({
      engine: eng,
      getState: () => state,
      setState: (s) => { state = s; },
      getSnap: () => snap,
      setSnap: (s) => { snap = s; },
      syncControls: () => {},
      syncUrl: () => {},
      scheduleNext: () => {},
      clearStepTimer: () => {},
      draw: () => { draws += 1; },
      build: () => { builds += 1; },
    });

    handlers.onTogglePlay();
    assert.equal(state.play, false);
    handlers.onStep();
    handlers.onMagnitude(6.8);
    handlers.onTimeScale(0.25);
    handlers.onVisualGain(18);
    handlers.onCameraView("far");
    handlers.onTool("station");
    handlers.onReplay();
    handlers.onSelectBlocks(12, 0.18);
    handlers.onReset();

    assert.equal(state.cameraView, "far");
    assert.equal(state.tool, "station");
    assert.equal(state.blocks, 12);
    assert.ok(draws >= 5);
    assert.equal(builds, 2);
  });
});
