import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  decodeReadouts,
  ENGINE,
  EXPORTS,
  loadStigmergy,
  SCENE_CODES,
  sceneCodeFor,
  stigmergyFromExports,
} from "./stigmergy.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const mem = new ArrayBuffer(4096);
  const readoutsView = new Float64Array(mem, 128, 16);
  readoutsView[0] = 0;
  readoutsView[1] = 25;
  readoutsView[2] = 0.85;
  readoutsView[3] = 85;
  readoutsView[4] = 15;
  readoutsView[5] = 42;
  readoutsView[8] = 0.91;
  readoutsView[9] = 2.0;

  const calls = [];
  const w = {
    memory: { buffer: mem },
    calls,
  };
  for (const name of EXPORTS) w[name] = () => 0;
  w.stigmergy_abi_version = () => version;
  w.stigmergy_width = () => 4;
  w.stigmergy_height = () => 4;
  w.stigmergy_trail_a_ptr = () => 256;
  w.stigmergy_trail_b_ptr = () => 512;
  w.stigmergy_trail_b_len = () => 16;
  w.stigmergy_obstacles_ptr = () => 768;
  w.stigmergy_agents_count = () => 0;
  w.stigmergy_markers_count = () => 0;
  w.stigmergy_tubes_count = () => 0;
  w.stigmergy_readouts_len = () => 16;
  w.stigmergy_readouts_ptr = () => 128;
  w.stigmergy_fingerprint = () => 123456n;
  w.stigmergy_new = (...args) => {
    calls.push(["new", ...args]);
    return 0;
  };
  w.stigmergy_step = (n) => {
    calls.push(["step", n]);
    return 0;
  };
  w.stigmergy_move_food = (x, z) => {
    calls.push(["move_food", x, z]);
    return 0;
  };
  w.stigmergy_paint_obstacle = (x, z, r, b) => {
    calls.push(["paint", x, z, r, b]);
    return 0;
  };
  w.stigmergy_set_params = (p1, p2) => {
    calls.push(["params", p1, p2]);
    return 0;
  };
  return Object.assign(w, overrides);
}

describe("sceneCodeFor", () => {
  // Resolves valid scene slugs and numeric codes and throws on unknown inputs
  it("maps valid scene names and numeric codes and rejects invalid scenes", () => {
    assert.equal(sceneCodeFor("double-bridge"), SCENE_CODES["double-bridge"]);
    assert.equal(sceneCodeFor("foraging"), 1);
    assert.equal(sceneCodeFor("slime-mould"), 2);
    assert.equal(sceneCodeFor("maze"), 3);
    assert.equal(sceneCodeFor(2), 2);
    assert.throws(() => sceneCodeFor("unknown"), /unknown stigmergy scene/);
    assert.throws(() => sceneCodeFor(9), /unknown stigmergy scene/);
  });
});

describe("decodeReadouts", () => {
  // Decodes double-bridge and foraging readouts into named fields with safe defaults
  it("decodes ant colony readouts for scene codes 0 and 1", () => {
    const buf = new Float64Array(16);
    buf[0] = 0;
    buf[1] = 120;
    buf[2] = 0.88;
    buf[3] = 88;
    buf[4] = 12;
    buf[5] = 14;
    buf[6] = 99986;
    buf[7] = 19;
    buf[8] = 0.93;
    buf[9] = 2.0;
    buf[10] = 0.015;
    buf[11] = 420.5;
    buf[12] = 310.2;
    buf[13] = 320;
    buf[14] = 78;
    buf[15] = 24;
    const out = decodeReadouts(buf);
    assert.equal(out.steps, 120);
    assert.equal(out.shortBranchShare, 0.88);
    assert.equal(out.shortBranchAnts, 88);
    assert.equal(out.longBranchAnts, 12);
    assert.equal(out.foodDelivered, 14);
    assert.equal(out.agentCount, 320);
  });

  // Verifies scene code 2 decodes slime-mould network metrics (food count, agent count, and peak trail concentration) from the shared readout buffer.
  it("decodes slime mould readouts for scene code 2", () => {
    const buf = new Float64Array(16);
    buf[0] = 2;
    buf[1] = 60;
    buf[2] = 5120;
    buf[3] = 18.5;
    buf[4] = 8;
    buf[10] = 0.055;
    buf[11] = 6.0;
    buf[13] = 2400;
    const out = decodeReadouts(buf);
    assert.equal(out.sceneCode, 2);
    assert.equal(out.foodCount, 8);
    assert.equal(out.agentCount, 2400);
    assert.equal(out.peakTrail, 18.5);
  });

  // Decodes adaptive tube maze readouts for scene code 3
  it("decodes maze tube readouts for scene code 3", () => {
    const buf = new Float64Array(16);
    buf[0] = 3;
    buf[1] = 160;
    buf[2] = 110;
    buf[3] = 110;
    buf[4] = 1.0;
    buf[5] = 11;
    buf[6] = 43;
    buf[7] = 0.99;
    buf[8] = 110;
    buf[9] = 1.0;
    buf[10] = 1.0;
    const out = decodeReadouts(buf);
    assert.equal(out.sceneCode, 3);
    assert.equal(out.activeLength, 110);
    assert.equal(out.shortestLength, 110);
    assert.equal(out.lengthRatio, 1.0);
    assert.equal(out.activeEdges, 11);
    assert.equal(out.totalEdges, 43);
  });
});

describe("stigmergyFromExports", () => {
  // Validates ABI contract, invokes scene operations, and returns typed snapshot views
  it("wraps WASM exports and dispatches scene commands cleanly", () => {
    assert.equal(ENGINE, "stigmergy");
    assert.equal(ABI_VERSION, 1);
    const raw = fakeExports(ABI_VERSION);
    const api = stigmergyFromExports(raw);

    const snap = api.createScene({ scene: "double-bridge", ratio: 2.0, evap: 0.015, seed: 42 });
    assert.equal(snap.width, 4);
    assert.equal(snap.height, 4);
    assert.equal(snap.trailA.length, 16);
    assert.equal(snap.trailB.length, 16);
    assert.equal(snap.obstacles.length, 16);
    assert.equal(snap.readouts.steps, 25);
    assert.equal(snap.fingerprint, 123456n);

    api.step(10);
    api.moveFood(70, 45);
    api.paintObstacle(30, 20, 2.5, true);
    api.clearObstacles();
    api.setParams(0.02, 0.1);
    assert.deepEqual(raw.calls[0], ["new", 0, 2.0, 0.015, 42]);
    assert.deepEqual(raw.calls[1], ["step", 10]);
    assert.deepEqual(raw.calls[2], ["move_food", 70, 45]);
    assert.deepEqual(raw.calls[3], ["paint", 30, 20, 2.5, 1]);
    assert.deepEqual(raw.calls[4], ["paint", 0, 0, -1, 0]);
    assert.deepEqual(raw.calls[5], ["params", 0.02, 0.1]);
  });

  // Rejects mismatched ABI version before invoking any scene calls
  it("refuses an unsupported ABI version", () => {
    assert.throws(() => stigmergyFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadStigmergy", () => {
  // Rejects an empty WASM binary lacking stigmergy_abi_version
  it("refuses a wasm binary that is not a stigmergy bridge", async () => {
    await assert.rejects(loadStigmergy(EMPTY_WASM), BridgeVersionError);
  });
});
