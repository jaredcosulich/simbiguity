import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { READOUT, readoutText } from "./readouts.js";

describe("READOUT", () => {
  // ABI readout slot indices are contiguous from 0 through 10.
  it("maps contiguous ABI slots from zero through ten", () => {
    assert.deepEqual(Object.values(READOUT), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
  });
});

describe("readoutText", () => {
  // Shattered specimen readouts format with units, floor label and piece counts.
  it("formats fractured specimen readouts with engineering units", () => {
    const text = readoutText({
      time: 0.804,
      dropHeight: 0.75,
      floorId: 0,
      totalPieces: 12,
      fractureCount: 1,
      peakStressMpa: 184.64,
      strengthMpa: 52.31,
      impactEnergyJ: 1.184,
      glassPieces: 11,
      porcelainPieces: 0,
      brassPieces: 1,
    });
    assert.deepEqual(text, {
      time: "0.80 s",
      floor: "Stone (granite)",
      totalPieces: "12",
      glassPieces: "11",
      porcelainPieces: "–",
      brassPieces: "1",
      peakStress: "184.6 MPa",
      strength: "52.3 MPa",
      impactEnergy: "1.18 J",
    });
  });

  // Unbroken specimen on wool carpet shows below threshold stress and dashes for absent materials.
  it("formats unbroken carpet drop readouts cleanly", () => {
    const text = readoutText({
      time: 0.95,
      dropHeight: 0.75,
      floorId: 2,
      totalPieces: 1,
      fractureCount: 0,
      peakStressMpa: 0,
      strengthMpa: 0,
      impactEnergyJ: 0,
      glassPieces: 1,
      porcelainPieces: 0,
      brassPieces: 0,
    });
    assert.equal(text.floor, "Wool carpet");
    assert.equal(text.peakStress, "below threshold");
    assert.equal(text.strength, "–");
    assert.equal(text.impactEnergy, "0.00 J");
  });

  // Out-of-range floor index falls back to Stone without throwing.
  it("falls back to stone floor label on out of range floor id", () => {
    const text = readoutText({
      time: 0,
      dropHeight: 0.5,
      floorId: 9,
      totalPieces: 0,
      fractureCount: 0,
      peakStressMpa: 0,
      strengthMpa: 0,
      impactEnergyJ: 0,
      glassPieces: 0,
      porcelainPieces: 0,
      brassPieces: 0,
    });
    assert.equal(text.floor, "Stone (granite)");
    assert.equal(text.glassPieces, "–");
  });
});
