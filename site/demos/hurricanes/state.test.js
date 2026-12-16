import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { hashFromState, PRESET_INFO, stateFromHash } from "./state.js";

describe("stateFromHash", () => {
  // Returns orbit defaults when hash is empty or preset slug is unrecognized.
  it("falls back to orbit defaults on empty or invalid hash", () => {
    const empty = stateFromHash("");
    assert.equal(empty.preset, "orbit");
    assert.equal(empty.sst, PRESET_INFO.orbit.defaultSst);
    assert.equal(empty.lat, PRESET_INFO.orbit.defaultLat);
    assert.equal(empty.view, "orbit");
    assert.equal(empty.landfall, false);
    assert.equal(empty.still, false);

    const bogus = stateFromHash("#preset=unknown&sst=NaN&lat=999&landfall=maybe");
    assert.equal(bogus.preset, "orbit");
    assert.equal(bogus.sst, PRESET_INFO.orbit.defaultSst);
    assert.equal(bogus.lat, 45);
    assert.equal(bogus.landfall, false);
  });

  // Parses preset overrides, clamps numeric ranges, and decodes boolean flags cleanly.
  it("parses and clamps hurricane hash overrides", () => {
    const s = stateFromHash(
      "#preset=landfall&sst=33.5&outflow=-75&lat=-25&speed=12&view=eye&landfall=0&hours=24&still=1",
    );
    assert.equal(s.preset, "landfall");
    assert.equal(s.sst, 33.5);
    assert.equal(s.outflow, -75);
    assert.equal(s.lat, -25);
    assert.equal(s.speed, 12);
    assert.equal(s.view, "eye");
    assert.equal(s.landfall, false);
    assert.equal(s.hours, 24);
    assert.equal(s.still, true);
  });
});

describe("hashFromState", () => {
  // Omits default parameters for compact hashes and round-trips non-default values.
  it("serializes only non-default overrides and round-trips cleanly", () => {
    const defaults = stateFromHash("#preset=southern");
    assert.equal(hashFromState(defaults), "#preset=southern");

    const custom = {
      preset: "sst-warm",
      sst: 32.5,
      outflow: -70.0,
      lat: 18.0,
      speed: 6.5,
      view: "eye",
      landfall: true,
      hours: 12,
      still: true,
    };
    const encoded = hashFromState(custom);
    const decoded = stateFromHash(encoded);
    assert.deepEqual(decoded, custom);
  });
});
