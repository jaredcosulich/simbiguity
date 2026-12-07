import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { Fluids, FluidsError, READOUT_COUNT, ROOMS, loadFluids, readoutsFromArray } from "./simbiguity-fluids.js";

describe("loadFluids", () => {
  // Loading fetches the .wasm file, instantiates it with no imports (the bridge needs none) and wraps its exports.
  it("fetches and instantiates the bridge", async () => {
    const empty = Uint8Array.of(0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00);
    const originalFetch = globalThis.fetch;
    let asked = null;
    globalThis.fetch = async (url) => { asked = url; return new Response(empty); };
    try {
      const fluids = await loadFluids("pkg/simbiguity_fluids_wasm.wasm");
      assert.ok(fluids instanceof Fluids);
      assert.equal(asked, "pkg/simbiguity_fluids_wasm.wasm");
    } finally {
      globalThis.fetch = originalFetch;
    }
  });
});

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
});
