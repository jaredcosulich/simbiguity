import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { circuitRows, finRows, finStripGradient, gaugeRows, heaterLabel, probeRows } from "./readouts.js";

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

describe("finRows", () => {
  // Scenes without cooling-fin metrics produce no comparison rows.
  it("returns an empty list when fin data is absent", () => {
    assert.deepEqual(finRows(ROOM), []);
  });

  // Cooling-fin readouts pair simulated and formula values row by row.
  it("pairs simulated and closed-form cooling fin metrics", () => {
    const rows = finRows({
      fin: {
        simHeat: "2.54 W",
        formulaHeat: "2.54 W",
        simTip: "84.5 °C",
        formulaTip: "84.5 °C",
        simEfficiency: "0.86",
        formulaEfficiency: "0.86",
        mL: "0.71",
      },
    });
    assert.deepEqual(rows, [
      ["Heat flow", "2.54 W", "2.54 W"],
      ["Tip temperature", "84.5 °C", "84.5 °C"],
      ["Fin efficiency η", "0.86", "0.86"],
      ["Dimensionless mL", "0.71", "—"],
    ]);
  });
});

describe("finStripGradient", () => {
  // Missing or empty profiles yield no gradient; a single point returns one colour.
  it("handles empty and single-point profiles", () => {
    assert.equal(finStripGradient([]), "none");
    assert.equal(finStripGradient(null), "none");
    assert.equal(finStripGradient([100]), "rgb(217, 56, 24)");
  });

  // A cooling profile maps hot base to copper-red and cool ambient to slate-blue.
  it("builds a right-flowing gradient from hot base to cool tip", () => {
    const css = finStripGradient([100, 62.5, 25]);
    assert.equal(
      css,
      "linear-gradient(to right, rgb(217, 56, 24) 0.0%, rgb(240, 168, 48) 50.0%, rgb(59, 130, 182) 100.0%)",
    );
  });
});
