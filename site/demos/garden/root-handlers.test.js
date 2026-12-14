import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createRootHandlers } from "./root-handlers.js";

function makeRootHarness(scene = "root-hydrotropism", readoutDrought = 0.25) {
  const state = { scene, drought: 0.5 };
  const calls = [];
  const sim = {
    setDrought: (d) => calls.push(["setDrought", d]),
    waterSoil: (x, d, a) => calls.push(["waterSoil", x, d, a]),
    stepRoots: (days) => calls.push(["stepRoots", days]),
    resetRoots: (mode) => calls.push(["resetRoots", mode]),
    readouts: () => ({ droughtLevel: readoutDrought }),
  };
  const handlers = createRootHandlers({
    getState: () => state,
    getSim: () => sim,
    commit: (g) => calls.push(["commit", g]),
    isGrowing: () => false,
  });
  return { state, calls, handlers };
}

describe("createRootHandlers", () => {
  // Updates state drought and forwards setDrought to the WASM simulation before committing.
  it("applies drought updates and commits", () => {
    const h = makeRootHarness();
    h.handlers.onDrought(0.95);
    assert.equal(h.state.drought, 0.95);
    assert.deepEqual(h.calls, [["setDrought", 0.95], ["commit", false]]);
  });

  // Pours water at normalized soil coordinates and synchronizes state drought from readouts.
  it("waters soil and syncs updated drought level from readouts", () => {
    const h = makeRootHarness("root-drought", 0.32);
    h.handlers.onWaterSoil(0.75, 0.35, 1.4);
    assert.equal(h.state.drought, 0.32);
    assert.deepEqual(h.calls, [["waterSoil", 0.75, 0.35, 1.4], ["commit", false]]);
  });

  // Steps coupled roots by dtDays and maps each root scene slug to its reset mode.
  it("steps roots and resets each root scene to its matching mode", () => {
    const h = makeRootHarness("root-competition", 0.1);
    h.handlers.onStepRoots(5.0);
    h.handlers.onResetRoots();
    assert.deepEqual(h.calls, [
      ["stepRoots", 5.0],
      ["commit", false],
      ["resetRoots", "competition"],
      ["commit", false],
    ]);
    assert.equal(h.state.drought, 0.1);

    const fallback = makeRootHarness("field-oak", 0);
    fallback.handlers.onResetRoots();
    assert.deepEqual(fallback.calls[0], ["resetRoots", "taproot"]);
  });
});
