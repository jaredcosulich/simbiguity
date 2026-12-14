import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createGardenHandlers } from "./handlers.js";
import { defaultSceneState } from "./state.js";

function makeHarness(initial = defaultSceneState("field-oak")) {
  let state = { ...initial };
  const log = [];
  let timerFn = null;
  let timerId = 0;

  const sim = {
    setSpecies: (s) => log.push(["setSpecies", s]),
    setCompetition: (c) => log.push(["setCompetition", c]),
    setAge: (a) => log.push(["setAge", a]),
    growYear: () => log.push(["growYear"]),
    setSeason: (d, t) => log.push(["setSeason", d, t]),
    setSunHour: (h) => log.push(["setSunHour", h]),
    setWind: (w) => log.push(["setWind", w]),
    stepWind: (dt) => log.push(["stepWind", dt]),
    setFallMode: (m) => log.push(["setFallMode", m]),
    dropSingle: (k) => log.push(["dropSingle", k]),
    setDrought: (d) => log.push(["setDrought", d]),
    waterSoil: (x, d, a) => log.push(["waterSoil", x, d, a]),
    stepRoots: (days) => log.push(["stepRoots", days]),
    resetRoots: (mode) => log.push(["resetRoots", mode]),
    readouts: () => ({ droughtLevel: 0.2 }),
  };

  const ctrl = createGardenHandlers({
    getState: () => state,
    setState: (next) => { state = next; },
    getSim: () => sim,
    rebuild: () => log.push(["rebuild"]),
    draw: () => log.push(["draw"]),
    drawProbe: () => log.push(["drawProbe"]),
    updateHash: () => log.push(["hash"]),
    sync: (g) => log.push(["sync", g]),
    schedule: (fn) => { timerFn = fn; return ++timerId; },
    cancel: () => { timerFn = null; log.push(["cancel"]); },
    defer: (fn) => fn(),
  });

  return {
    ctrl,
    log,
    getState: () => state,
    tick: () => timerFn?.(),
  };
}

describe("createGardenHandlers", () => {
  // Switching scenes resets state to scene defaults and triggers an asynchronous rebuild.
  it("resets state on scene switch and updates species competition and age", () => {
    const h = makeHarness();
    h.ctrl.handlers.onScene("autumn-maple");
    assert.equal(h.getState().scene, "autumn-maple");
    assert.ok(h.log.some(([k]) => k === "rebuild"));

    h.log.length = 0;
    h.ctrl.handlers.onSpecies("pine");
    assert.equal(h.getState().species, "pine");
    assert.deepEqual(h.log.slice(0, 4), [
      ["setSpecies", "pine"],
      ["setCompetition", "alone"],
      ["setSeason", 288, 6.5],
      ["setSunHour", 16.0],
    ]);

    h.ctrl.handlers.onCompetition("stand");
    assert.equal(h.getState().competition, "stand");
    h.ctrl.handlers.onAge(12);
    assert.equal(h.getState().age, 12);
    h.ctrl.handlers.onStepYear();
    assert.equal(h.getState().age, 13);
    h.ctrl.handlers.onResetSeedling();
    assert.equal(h.getState().age, 1);
  });

  // Toggling growth animation restarts from year 1 when already mature and stops cleanly at year 50 or on second toggle.
  it("animates growth year by year and stops at maturity or pause", () => {
    const h = makeHarness({ ...defaultSceneState("field-oak"), age: 50 });
    h.ctrl.handlers.onToggleGrow();
    assert.equal(h.ctrl.isGrowing(), true);
    assert.equal(h.getState().age, 1);

    h.tick();
    assert.equal(h.getState().age, 2);

    h.ctrl.handlers.onToggleGrow();
    assert.equal(h.ctrl.isGrowing(), false);

    // Advance to maturity (age 50) stops the timer automatically.
    h.getState().age = 49;
    h.ctrl.handlers.onToggleGrow();
    h.tick();
    assert.equal(h.getState().age, 50);
    h.tick();
    assert.equal(h.ctrl.isGrowing(), false);
  });

  // Season sliders and presets forward day of year, temperature, and sun hour without stopping growth.
  it("forwards season and sun hour updates while preserving growth state", () => {
    const h = makeHarness({ ...defaultSceneState("field-oak"), age: 10 });
    h.ctrl.handlers.onToggleGrow();
    h.ctrl.handlers.onDoy(280);
    assert.equal(h.getState().doy, 280);
    assert.equal(h.ctrl.isGrowing(), true);

    h.ctrl.handlers.onTemp(7.5);
    assert.equal(h.getState().temp, 7.5);
    h.ctrl.handlers.onSeasonPreset(112, 13);
    assert.equal(h.getState().doy, 112);
    assert.equal(h.getState().temp, 13);
    h.ctrl.handlers.onHour(17.2);
    assert.equal(h.getState().hour, 17.2);
    h.ctrl.stopGrow();
    assert.equal(h.ctrl.isGrowing(), false);
  });

  // Wind speed updates forward setWind and stepWind appropriately in live, still, and calm modes.
  it("forwards wind speed changes and steps wind for live and still modes", () => {
    const h = makeHarness({ ...defaultSceneState("field-oak"), still: false });
    h.ctrl.handlers.onWind(12);
    assert.equal(h.getState().wind, 12);
    assert.deepEqual(h.log.slice(0, 2), [["setWind", 12], ["stepWind", 0.05]]);

    h.log.length = 0;
    h.getState().still = true;
    h.ctrl.handlers.onWind(24);
    assert.deepEqual(h.log.slice(0, 2), [["setWind", 24], ["stepWind", 1.8]]);

    h.log.length = 0;
    h.ctrl.handlers.onWind(0);
    assert.deepEqual(h.log[0], ["setWind", 0]);
    assert.ok(!h.log.some(([k]) => k === "stepWind"));

    h.log.length = 0;
    h.ctrl.handlers.onDrought(0.8);
    assert.equal(h.getState().drought, 0.8);
    assert.deepEqual(h.log[0], ["setDrought", 0.8]);
    h.ctrl.handlers.onStepRoots(5);
    assert.ok(h.log.some(([k, v]) => k === "stepRoots" && v === 5));
  });

  // Fall mode switches redraw the 3D scene while single-drop probe updates call drawProbe without a 3D redraw.
  it("handles fall mode and single-drop probe updates", () => {
    const h = makeHarness(defaultSceneState("autumn-fall"));
    h.ctrl.handlers.onFallMode("compare");
    assert.equal(h.getState().fallMode, "compare");
    assert.deepEqual(h.log[0], ["setFallMode", "compare"]);
    assert.ok(h.log.some(([k]) => k === "draw"));

    h.log.length = 0;
    h.ctrl.handlers.onDropSingle("samara");
    assert.equal(h.getState().probeKind, "samara");
    assert.deepEqual(h.log, [
      ["dropSingle", "samara"],
      ["hash"],
      ["sync", false],
      ["drawProbe"],
    ]);
  });

  // Cut-the-trunk callbacks delegate through createTrunkHandlers and update trunk state cleanly.
  it("delegates cut-trunk view species drought and shift callbacks", () => {
    const h = makeHarness({ ...defaultSceneState("field-oak"), species: "maple" });
    h.ctrl.handlers.onCutTrunk();
    assert.equal(h.getState().scene, "cut-trunk");
    assert.equal(h.getState().species, "maple");
    h.ctrl.handlers.onTrunkView("plank");
    assert.equal(h.getState().trunkView, "plank");
    h.ctrl.handlers.onDroughtStart(30);
    assert.equal(h.getState().droughtStart, 30);
    h.ctrl.handlers.onDroughtSeverity(0.5);
    assert.equal(h.getState().droughtSeverity, 0.5);
    h.ctrl.handlers.onSampleShift(18);
    assert.equal(h.getState().sampleShift, 18);
  });
});
