import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  Fluids, FluidsError, POOLS, PRECONDITIONERS, READOUT_COUNT, ROOMS,
  poolReadoutsFromArray, preconditionerCode, readoutsFromArray,
} from "./simbiguity-fluids.js";

/**
 * A fake bridge: a small linear memory, an error message in it, and
 * exports that answer like the Rust side for one tank (handle 1) and one
 * room (handle 2).
 */
function fakeBridge() {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const bytes = new Uint8Array(memory.buffer);
  const message = new TextEncoder().encode("no such room or tank");
  bytes.set(message, 0);
  new Float64Array(memory.buffer, 64, READOUT_COUNT).set([1.5, 45, 12, 3e-9, 0.8, 0.25]);
  const calls = [];
  const w = {
    memory,
    fluids_last_error_ptr: () => 0,
    fluids_last_error_len: () => message.length,
    fluids_tank_new: () => 1,
    fluids_room_new: (kind) => { calls.push(["room", kind]); return 2; },
    fluids_advance: (h, steps) => { calls.push(["advance", h, steps]); return h === 99 ? -1 : 0; },
    fluids_readouts: () => READOUT_COUNT,
    fluids_readouts_ptr: () => 64,
    fluids_tank_stir: (...a) => { calls.push(["stir", ...a]); return 0; },
    fluids_tank_swirl: (h, s) => { calls.push(["swirl", h, s]); return 0; },
    fluids_room_volume_dim: (h, a) => [24, 40, 24][a],
    fluids_pool_new: (kind) => { calls.push(["pool", kind]); return 3; },
    fluids_pool_drop: (h, fx) => { calls.push(["drop", h, fx]); return 0; },
    fluids_free: () => 0,
  };
  return { w, calls };
}

describe("readoutsFromArray", () => {
  // The six numbers the bridge writes are named in Rust's order.
  it("names the six slots in order", () => {
    assert.deepEqual(readoutsFromArray([1, 2, 3, 4, 5, 6]), {
      time: 1, steps: 2, iterations: 3, divergence: 4, smoke: 5, fastest: 6,
    });
  });

  // A short buffer means the JS and Rust sides disagree; that is an error, not undefined readouts.
  it("refuses a short buffer", () => {
    assert.throws(() => readoutsFromArray([1, 2, 3]), RangeError);
  });
});

describe("ROOMS", () => {
  // The scene numbers match RoomKind in the Rust bridge: candle 0, draught 1, kettle 2.
  it("numbers the scenes like the bridge", () => {
    assert.deepEqual({ ...ROOMS }, { candle: 0, draught: 1, kettle: 2 });
  });
});

describe("Fluids", () => {
  // A room is built by scene number, and an unknown name is refused before reaching WASM.
  it("builds rooms by name", () => {
    const { w, calls } = fakeBridge();
    const fluids = new Fluids(w);
    fluids.room("kettle");
    assert.deepEqual(calls, [["room", 2]]);
    assert.throws(() => fluids.room("volcano"), FluidsError);
  });

  // A negative status becomes a FluidsError carrying the engine's own message from linear memory.
  it("turns a failure code into the engine's message", () => {
    const { w } = fakeBridge();
    const fluids = new Fluids(w);
    assert.throws(() => fluids.check(-1), (e) => e instanceof FluidsError && e.message === "no such room or tank");
    assert.equal(fluids.check(5), 5);
  });

  // Readouts are read straight out of WASM memory and named.
  it("reads readouts out of memory", () => {
    const { w } = fakeBridge();
    const r = new Fluids(w).tank().readouts();
    assert.equal(r.time, 1.5);
    assert.equal(r.iterations, 12);
    assert.equal(r.fastest, 0.25);
  });

  // The tank passes stirs and swirls through with their numbers unchanged; swirl defaults to 0.3 m/s.
  it("passes stirs and swirls through", () => {
    const { w, calls } = fakeBridge();
    const tank = new Fluids(w).tank();
    tank.stir(0.5, 0.25, 1, -1, 0.15);
    tank.swirl();
    assert.deepEqual(calls, [["stir", 1, 0.5, 0.25, 1, -1, 0.15], ["swirl", 1, 0.3]]);
  });

  // A room reports its smoke volume's size in cells.
  it("reports volume dimensions", () => {
    const { w } = fakeBridge();
    assert.deepEqual(new Fluids(w).room("candle").volumeDims(), [24, 40, 24]);
  });

  // A liquid scene is built by its number, and an unknown name is refused before reaching WASM.
  it("builds pools by name", () => {
    const { w, calls } = fakeBridge();
    const fluids = new Fluids(w);
    fluids.pool("drain");
    assert.deepEqual(calls, [["pool", 1]]);
    assert.throws(() => fluids.pool("ocean"), FluidsError);
  });

  // A pool reads the same six-slot buffer but names it with the pool's own meanings.
  it("reads a pool's own readouts", () => {
    const { w } = fakeBridge();
    const r = new Fluids(w).pool("fill").readouts();
    assert.equal(r.time, 1.5);
    assert.equal(r.litres, 45);
    assert.equal(r.fastest, 0.25);
  });

  // Dropping a pebble passes the spot, a fraction of the width, through unchanged.
  it("passes pebble drops through", () => {
    const { w, calls } = fakeBridge();
    new Fluids(w).pool("ripple").drop(0.3);
    assert.deepEqual(calls, [["pool", 2], ["drop", 3, 0.3]]);
  });
});

describe("POOLS", () => {
  // The liquid scene numbers match PoolKind in the Rust bridge: fill 0, drain 1, ripple 2.
  it("numbers the liquid scenes like the bridge", () => {
    assert.deepEqual({ ...POOLS }, { fill: 0, drain: 1, ripple: 2 });
  });
});

describe("poolReadoutsFromArray", () => {
  // The six numbers a pool writes are named in Rust's order: time, litres, level, jet, Torricelli, fastest.
  it("names the six pool slots in order", () => {
    assert.deepEqual(poolReadoutsFromArray([1, 2, 3, 4, 5, 6]), {
      time: 1, litres: 2, level: 3, jet: 4, torricelli: 5, fastest: 6,
    });
  });

  // A short buffer means the two sides disagree, so it is an error.
  it("refuses a short pool buffer", () => {
    assert.throws(() => poolReadoutsFromArray([1, 2]), RangeError);
  });
});

describe("preconditionerCode", () => {
  // Maps multigrid to 0, mic0 to 1, and defaults unknown or missing names to multigrid.
  it("maps preconditioner names to bridge codes", () => {
    assert.equal(PRECONDITIONERS.multigrid, 0);
    assert.equal(PRECONDITIONERS.mic0, 1);
    assert.equal(preconditionerCode("multigrid"), 0);
    assert.equal(preconditionerCode("mic0"), 1);
    assert.equal(preconditionerCode(undefined), 0);
    assert.equal(preconditionerCode("unknown"), 0);
  });
});

describe("scaled Fluids factories and debug helpers", () => {
  // When scaled exports exist and options are passed, room/tank/pool forward resolution, solver, band, debug and iteration queries.
  it("forwards scaled options, pool debug toggle and lastIterations", () => {
    const { w, calls } = fakeBridge();
    w.fluids_room_new_scaled = (k, nx, p) => { calls.push(["room_scaled", k, nx, p]); return 2; };
    w.fluids_tank_new_scaled = (s, p) => { calls.push(["tank_scaled", s, p]); return 1; };
    w.fluids_pool_new_scaled = (k, s, p, b) => { calls.push(["pool_scaled", k, s, p, b]); return 3; };
    w.fluids_pool_set_debug = (h, en) => { calls.push(["pool_debug", h, en]); return 0; };
    w.fluids_last_iterations = (h) => { calls.push(["last_iters", h]); return 14; };

    const fluids = new Fluids(w);
    const room = fluids.room("candle", { nx: 64, preconditioner: "mic0" });
    const tank = fluids.tank({ scale: 2, preconditioner: "multigrid" });
    const pool = fluids.pool("fill", { scale: 2, preconditioner: "multigrid", narrowBand: 0 });
    pool.setDebug(true);
    assert.equal(room.lastIterations(), 14);
    assert.equal(tank.lastIterations(), 14);
    assert.deepEqual(calls, [
      ["room_scaled", 0, 64, 1],
      ["tank_scaled", 2, 0],
      ["pool_scaled", 0, 2, 0, 0],
      ["pool_debug", 3, 1],
      ["last_iters", 2],
      ["last_iters", 1],
    ]);
  });

  // Builds 3D liquid surface sessions (unscaled and scaled), forwards orbit/zoom/drop/frame/dims/meshes, and validates scene names.
  it("builds 3D liquid surface sessions and forwards surface exports", () => {
    const { w, calls } = fakeBridge();
    new Uint32Array(w.memory.buffer, 256, 3).set([7, 8, 9]);
    w.fluids_surface_new = (k) => { calls.push(["surface", k]); return 4; };
    w.fluids_surface_new_scaled = (k, s, p) => { calls.push(["surface_scaled", k, s, p]); return 5; };
    w.fluids_surface_dim = (h, a) => [12, 10, 12][a];
    w.fluids_surface_encode = (h, wd, ht) => { calls.push(["surface_encode", h, wd, ht]); return 3; };
    w.fluids_surface_commands_ptr = () => 256;
    w.fluids_surface_orbit = (h, dy, dp) => { calls.push(["surface_orbit", h, dy, dp]); return 0; };
    w.fluids_surface_zoom = (h, f) => { calls.push(["surface_zoom", h, f]); return 0; };
    w.fluids_surface_drop = (h, fx, fz) => { calls.push(["surface_drop", h, fx, fz]); return 0; };
    w.fluids_mesh_count = () => 1;
    w.fluids_mesh_vertices_ptr = () => 0;
    w.fluids_mesh_vertices_len = () => 0;
    w.fluids_mesh_indices_ptr = () => 0;
    w.fluids_mesh_indices_len = () => 0;

    const fluids = new Fluids(w);
    assert.throws(() => fluids.surface("ocean"), FluidsError);
    const s1 = fluids.surface("fill");
    assert.deepEqual(s1.gridDims(), [12, 10, 12]);
    assert.equal(s1.meshes().length, 1);
    assert.deepEqual(Array.from(s1.frame(320, 240)), [7, 8, 9]);
    assert.equal(s1.readouts().litres, 45);
    s1.orbit(10, -5);
    s1.zoom(0.9);
    s1.drop(0.4, 0.6);

    const s2 = fluids.surface("ripple", { scale: 2, preconditioner: "mic0" });
    s2.drop(0.3);
    assert.deepEqual(calls, [
      ["surface", 0],
      ["surface_encode", 4, 320, 240],
      ["surface_orbit", 4, 10, -5],
      ["surface_zoom", 4, 0.9],
      ["surface_drop", 4, 0.4, 0.6],
      ["surface_scaled", 2, 2, 1],
      ["surface_drop", 5, 0.3, 0.5],
    ]);
  });

  // Builds cylinder-wake tanks and forwards setReynolds, strouhal, and williamsonStrouhal exports.
  it("builds cylinder wake tanks and reads Strouhal exports", () => {
    const { w, calls } = fakeBridge();
    w.fluids_tank_new_cylinder = (re, s, p) => { calls.push(["tank_cylinder", re, s, p]); return 6; };
    w.fluids_tank_set_reynolds = (h, re) => { calls.push(["set_re", h, re]); return 0; };
    w.fluids_tank_strouhal = (h) => { calls.push(["st", h]); return 0.164; };
    w.fluids_tank_williamson_strouhal = (h) => { calls.push(["w_st", h]); return 0.164335; };

    const fluids = new Fluids(w);
    const tank = fluids.cylinderWake({ re: 100, scale: 2, preconditioner: "mic0" });
    tank.setReynolds(150);
    assert.equal(tank.strouhal(), 0.164);
    assert.equal(tank.williamsonStrouhal(), 0.164335);
    assert.deepEqual(calls, [
      ["tank_cylinder", 100, 2, 1],
      ["set_re", 6, 150],
      ["st", 6],
      ["w_st", 6],
    ]);
  });
});
