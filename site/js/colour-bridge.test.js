import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { Colour } from "./colour-bridge.js";

const encoder = new TextEncoder();

/** Fake `simbiguity-colour-wasm` exports over a small linear memory. */
function fakeExports() {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const bytes = new Uint8Array(memory.buffer);
  const calls = [];
  const answer = (name, ...args) => {
    calls.push([name, ...args]);
    const b = encoder.encode(JSON.stringify({ scene: name, args }));
    bytes.set(b, 0);
    return b.length;
  };
  const error = encoder.encode("invalid parameter: steps must be 1 to 40");
  bytes.set(error, 4096);
  return {
    calls,
    w: {
      memory,
      colour_text_ptr: () => 0,
      colour_last_error_ptr: () => 4096,
      colour_last_error_len: () => error.length,
      colour_metamerism: (k) => answer("metamerism", k),
      colour_mixing: (k, n) => (n === 0 ? -2 : answer("mixing", k, n)),
      colour_blackbody: (a, b, n) => answer("blackbody", a, b, n),
      colour_fading: (a, k) => answer("fading", a, k),
      colour_palette: (k) => answer("palette", k),
    },
  };
}

describe("Colour", () => {
  // Each scene method calls its export with the same numbers and parses the
  // JSON the bridge wrote into its text buffer.
  it("reads each scene's JSON from WASM memory", () => {
    const { w, calls } = fakeExports();
    const c = new Colour(w);
    assert.deepEqual(c.metamerism(2200), { scene: "metamerism", args: [2200] });
    assert.deepEqual(c.mixing(0, 10), { scene: "mixing", args: [0, 10] });
    assert.deepEqual(c.blackbody(1500, 10000, 120), { scene: "blackbody", args: [1500, 10000, 120] });
    assert.deepEqual(c.fading(0.5, 1900), { scene: "fading", args: [0.5, 1900] });
    assert.deepEqual(c.palette(0), { scene: "palette", args: [0] });
    assert.equal(calls.length, 5);
  });

  // A negative length is the bridge refusing: the error carries Rust's reason.
  it("throws the bridge's reason on a refusal", () => {
    const { w } = fakeExports();
    assert.throws(() => new Colour(w).mixing(0, 0), /steps must be 1 to 40/);
  });
});
