import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { circuitRows, gaugeRows, heaterLabel, probeRows } from "./readouts.js";

// A trimmed copy of what the bridge's `thermal_readouts` writes for the room.
const ROOM = {
  time: "1 min 00 s",
  heater: "on",
  heaterWatts: "1500 W",
  probes: [{ name: "room air", celsius: "8.4 °C", color: "#d9401a" }],
  gauges: [{ name: "out in draughts", watts: "4.0 W" }],
  circuit: [
    { part: "room air", as: "capacitor", value: "48163 J/K" },
    { part: "out in draughts", as: "resistor", value: "0.07 K/W" },
  ],
};

describe("table rows", () => {
  // Each table only rearranges the bridge's already-formatted words.
  it("arranges probes, gauges and the circuit into rows", () => {
    assert.deepEqual(probeRows(ROOM), [["#d9401a", "room air", "8.4 °C"]]);
    assert.deepEqual(gaugeRows(ROOM), [["out in draughts", "4.0 W"]]);
    assert.deepEqual(circuitRows(ROOM), [
      ["room air", "capacitor", "48163 J/K"],
      ["out in draughts", "resistor", "0.07 K/W"],
    ]);
  });
});

describe("heaterLabel", () => {
  // The button names the heat and its power while on, and says off when off.
  it("labels the switch by its state", () => {
    assert.equal(heaterLabel(ROOM), "Heat on (1500 W)");
    assert.equal(heaterLabel({ ...ROOM, heater: "off" }), "Heat off");
  });

  // A scene with nothing to switch (the tea) has no button at all.
  it("is null without a heater", () => {
    assert.equal(heaterLabel({ ...ROOM, heater: null }), null);
  });
});
