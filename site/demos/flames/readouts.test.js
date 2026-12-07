import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { doorLabel, flameRows, fuelRows, litLabel } from "./readouts.js";

const candle = {
  door: "shut",
  lit: true,
  rows: [
    ["Light given", "12.6 lm (about 1 candle)"],
    ["Heat given", "80 W"],
  ],
  fuel: { name: "paraffin wax candle", basis: "measured", source: "Hamins 2005" },
};

describe("flames readouts", () => {
  // The bridge has already formatted the table; the page shows it as is.
  it("passes the bridge's rows straight through", () => {
    assert.deepEqual(flameRows(candle), candle.rows);
  });

  // The fuel's source is one row: what it is, how sure, and where from.
  it("makes one source row for the fuel", () => {
    assert.deepEqual(fuelRows(candle), [["paraffin wax candle", "measured", "Hamins 2005"]]);
  });

  // The door button says what the door is doing, and is hidden (null)
  // in scenes with no door.
  it("labels the door, or hides it", () => {
    assert.equal(doorLabel(candle), "Door shut");
    assert.equal(doorLabel({ ...candle, door: "open" }), "Door open");
    assert.equal(doorLabel({ ...candle, door: null }), null);
  });

  // The status line says whether the flame is burning.
  it("says burning or out", () => {
    assert.equal(litLabel(candle), "burning");
    assert.equal(litLabel({ ...candle, lit: false }), "out");
  });
});
