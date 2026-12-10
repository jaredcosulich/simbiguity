import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { READOUT, readoutText } from "./readouts.js";

describe("READOUT", () => {
  // ABI readout slot indices are contiguous from 0 through 7.
  it("maps contiguous ABI slots from zero through seven", () => {
    assert.deepEqual(Object.values(READOUT), [0, 1, 2, 3, 4, 5, 6, 7]);
  });
});

describe("readoutText", () => {
  // Typical numeric readouts format with engineering units and fixed decimals.
  it("formats typical engineering measurements with units", () => {
    const text = readoutText({
      time: 1.256,
      squash: 29.44,
      volumeError: 0.427,
      primaryDeflection: 90.84,
      secondaryDeflection: 0.12,
      plasticStrain: 1.5034,
      tets: 1080.2,
    });
    assert.deepEqual(text, {
      time: "1.26 s",
      squash: "29.4 %",
      volumeError: "0.43 %",
      primaryDeflection: "90.8 mm",
      secondaryDeflection: "0.1 mm",
      plasticStrain: "1.503 %",
      tets: "1080",
    });
  });

  // Zero values format cleanly without negative zero or NaN artifacts.
  it("formats zeroed measurements cleanly", () => {
    const text = readoutText({
      time: 0,
      squash: 0,
      volumeError: 0,
      primaryDeflection: 0,
      secondaryDeflection: 0,
      plasticStrain: 0,
      tets: 0,
    });
    assert.equal(text.time, "0.00 s");
    assert.equal(text.squash, "0.0 %");
    assert.equal(text.plasticStrain, "0.000 %");
    assert.equal(text.tets, "0");
  });
});
