import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createTrunkHandlers } from "./trunk-handlers.js";
import { defaultSceneState } from "./state.js";

function makeHarness(initial = defaultSceneState("field-oak")) {
  let state = { ...initial };
  const log = [];
  const handlers = createTrunkHandlers({
    getState: () => state,
    setState: (next) => { state = next; },
    stopGrow: () => log.push(["stopGrow"]),
    commit: (g) => log.push(["commit", g]),
    updateHash: () => log.push(["hash"]),
    sync: (g) => log.push(["sync", g]),
    defer: (fn) => fn(),
    rebuild: () => log.push(["rebuild"]),
  });
  return { handlers, log, getState: () => state };
}

describe("createTrunkHandlers", () => {
  // Switches into the cut-trunk scene while preserving the active tree species and rebuilding.
  it("switches to cut-trunk preserving species and triggers rebuild", () => {
    const h = makeHarness({ ...defaultSceneState("birch-seasons"), species: "birch" });
    h.handlers.onCutTrunk();
    assert.equal(h.getState().scene, "cut-trunk");
    assert.equal(h.getState().species, "birch");
    assert.deepEqual(h.log, [["stopGrow"], ["hash"], ["sync", false], ["rebuild"]]);
  });

  // Updates trunk view mode, species, drought window, severity, and sample shift cleanly.
  it("updates trunk view species drought and sample shift state", () => {
    const h = makeHarness(defaultSceneState("cut-trunk"));
    h.handlers.onTrunkView("cross-date");
    assert.equal(h.getState().trunkView, "cross-date");

    h.handlers.onTrunkSpecies("pine");
    assert.equal(h.getState().species, "pine");

    h.handlers.onDroughtStart(52.4);
    assert.equal(h.getState().droughtStart, 52);

    h.handlers.onDroughtSeverity(0.6);
    assert.equal(h.getState().droughtSeverity, 0.6);

    h.handlers.onSampleShift(31.7);
    assert.equal(h.getState().sampleShift, 32);

    assert.equal(h.log.filter(([k]) => k === "commit").length, 5);
  });
});
