import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  EROSION_DEFAULTS,
  EROSION_PRESETS,
  bindErosionControls,
  clampStorm,
  clampYears,
  combinedHash,
  erodedReadoutText,
  erosionStateFromHash,
  formatChannelSteepness,
  formatErosionTime,
  syncErosionControls,
} from "./erosion.js";

describe("clampYears", () => {
  // Rounds finite values inside the supported geological span.
  it("rounds finite geological year values", () => {
    assert.equal(clampYears(250_000.4), 250_000);
    assert.equal(clampYears(0), 0);
  });

  // Clamps negative, excessive, and non-finite inputs to safe endpoints.
  it("clamps negative, oversized and non-finite years", () => {
    assert.equal(clampYears(-500), 0);
    assert.equal(clampYears(9_000_000), 5_000_000);
    assert.equal(clampYears(Number.NaN), 0);
    assert.equal(clampYears(Number.POSITIVE_INFINITY), 0);
  });
});

describe("clampStorm", () => {
  // Rounds valid storm durations in seconds and clamps bounds.
  it("clamps storm seconds to 0 through 600", () => {
    assert.equal(clampStorm(42.6), 43);
    assert.equal(clampStorm(-10), 0);
    assert.equal(clampStorm(999), 600);
    assert.equal(clampStorm(Number.NaN), 0);
  });
});

describe("erosionStateFromHash", () => {
  // Returns frozen defaults when the hash is empty or selects a non-erosion world.
  it("returns defaults for empty or base-world hashes", () => {
    assert.deepEqual(erosionStateFromHash(""), EROSION_DEFAULTS);
    assert.deepEqual(erosionStateFromHash("#world=hills&hour=12"), EROSION_DEFAULTS);
  });

  // Parses valid erosion presets, years, storm seconds and integer seeds.
  it("parses plateau years, storm seconds and custom seeds", () => {
    assert.deepEqual(
      erosionStateFromHash("#world=plateau&years=1000000&seed=7"),
      { preset: "plateau", years: 1_000_000, storm: 0, seed: 7 },
    );
    assert.deepEqual(
      erosionStateFromHash("#world=storm&storm=120&seed=-3"),
      { preset: "storm", years: 0, storm: 120, seed: 42 },
    );
    assert.equal(EROSION_PRESETS.includes("mesa"), true);
    assert.equal(EROSION_PRESETS.includes("basin"), true);
  });
});

describe("combinedHash", () => {
  // Delegates to base landscape state when no erosion preset is active.
  it("serializes base state when erosion preset is null", () => {
    const h = combinedHash(
      { hour: 17.75, turbidity: 2.0, view: "walk", world: "hills", rings: false, noFloat: false },
      EROSION_DEFAULTS,
    );
    assert.equal(h.includes("hour=17.75"), true);
    assert.equal(h.includes("years="), false);
  });

  // Serializes geological years or storm seconds and omits default seed.
  it("serializes active erosion presets with years or storm and non-default seed", () => {
    const base = { hour: 10, turbidity: 2.0, view: "fly", world: "hills", rings: false, noFloat: false };
    const hPlateau = combinedHash(base, { preset: "plateau", years: 500_000, storm: 0, seed: 42 });
    assert.equal(hPlateau.includes("world=plateau"), true);
    assert.equal(hPlateau.includes("years=500000"), true);
    assert.equal(hPlateau.includes("seed="), false);

    const hStorm = combinedHash(base, { preset: "storm", years: 0, storm: 90, seed: 9 });
    assert.equal(hStorm.includes("world=storm"), true);
    assert.equal(hStorm.includes("storm=90"), true);
    assert.equal(hStorm.includes("seed=9"), true);
  });
});

describe("formatErosionTime", () => {
  // Formats storm seconds, raw years, thousands of years and millions of years.
  it("formats storm seconds, years, kyr and Myr cleanly", () => {
    assert.equal(formatErosionTime("storm", 0, 84.6), "85 s storm");
    assert.equal(formatErosionTime("plateau", 0, 0), "0 yr");
    assert.equal(formatErosionTime("plateau", 250_000, 0), "250 kyr");
    assert.equal(formatErosionTime("mesa", 1_250_000, 0), "1.25 Myr");
  });
});

describe("formatChannelSteepness", () => {
  // Formats geological k_s beside steady-state U/K and hides the metric in storm mode or on non-finite values.
  it("formats geological channel steepness and returns dash for storm or invalid inputs", () => {
    assert.equal(formatChannelSteepness("plateau", 55.56, 55.555), "k_s = 55.6 m (U/K = 55.6 m)");
    assert.equal(formatChannelSteepness("mesa", 12.34, 0.0), "k_s = 12.3 m (U/K = 0.0 m)");
    assert.equal(formatChannelSteepness("storm", 55.56, 55.56), "–");
    assert.equal(formatChannelSteepness("plateau", Number.NaN, 55.56), "–");
    assert.equal(formatChannelSteepness("plateau", 55.56, Number.POSITIVE_INFINITY), "–");
  });
});

describe("erodedReadoutText", () => {
  // Formats camera position, relief, sun time, transmittances, solver label, elapsed time and channel steepness.
  it("formats geological and storm eroded readouts", () => {
    const sample = {
      eye: { x: 12.4, y: 560.2, z: 1180.1 },
      hour: 10.5,
      sunElevationDeg: 41.2,
      transmittance4km: [0.91, 0.86, 0.77],
      transmittance10kmG: 0.68,
      clipmapRings: 6,
      clipmapVertices: 12345,
      elapsedYears: 1_000_000,
      elapsedStormSeconds: 45,
      reliefMeters: 184.7,
      channelSteepnessKs: 55.56,
      expectedSteepnessUOverK: 55.56,
    };
    const geo = erodedReadoutText(sample, "plateau");
    assert.equal(geo["r-pos"], "12 m, 1180 m");
    assert.equal(geo["r-alt"], "560 m · 185 m relief");
    assert.equal(geo["r-sun"], "10:30 (41.2°)");
    assert.equal(geo["r-inst"], "Stream power");
    assert.equal(geo["r-years"], "1.00 Myr");
    assert.equal(geo["r-ks"], "k_s = 55.6 m (U/K = 55.6 m)");

    const storm = erodedReadoutText(sample, "storm");
    assert.equal(storm["r-inst"], "Virtual pipes");
    assert.equal(storm["r-years"], "45 s storm");
    assert.equal(storm["r-ks"], "–");
  });
});

function fakeErosionDoc() {
  const listeners = [];
  const makeEl = (extra = {}) => ({
    dataset: {},
    attrs: {},
    textContent: "",
    setAttribute(k, v) { this.attrs[k] = v; },
    addEventListener(type, fn) { listeners.push({ el: this, type, fn }); },
    ...extra,
  });

  const byId = {
    "r-years": makeEl({ textContent: "1.00 Myr" }),
    "r-ks": makeEl({ textContent: "k_s = 55.6 m (U/K = 55.6 m)" }),
    "erode-toggle": makeEl(),
    "erode-step": makeEl(),
    "erode-jump": makeEl(),
  };

  const groups = {
    "[data-erosion-world]": [
      makeEl({ dataset: { erosionWorld: "plateau" } }),
      makeEl({ dataset: { erosionWorld: "storm" } }),
    ],
    "[data-world]": [
      makeEl({ dataset: { world: "hills" } }),
    ],
  };

  return {
    doc: {
      getElementById: (id) => byId[id] ?? null,
      querySelectorAll: (sel) => groups[sel] ?? [],
    },
    byId,
    groups,
    listeners,
  };
}

describe("syncErosionControls", () => {
  // Updates button labels and aria-pressed flags for inactive, geological, storm and running states.
  it("syncs labels and aria-pressed across inactive, geological and storm states", () => {
    const { doc, byId, groups } = fakeErosionDoc();

    syncErosionControls(doc, EROSION_DEFAULTS, false);
    assert.equal(byId["r-years"].textContent, "–");
    assert.equal(byId["r-ks"].textContent, "–");
    assert.equal(byId["erode-toggle"].textContent, "Erode");
    assert.equal(byId["erode-step"].textContent, "+100 kyr");
    assert.equal(byId["erode-jump"].textContent, "+1 Myr");

    syncErosionControls(doc, { preset: "storm", years: 0, storm: 20, seed: 42 }, false);
    assert.equal(groups["[data-world]"][0].attrs["aria-pressed"], "false");
    assert.deepEqual(
      groups["[data-erosion-world]"].map((b) => b.attrs["aria-pressed"]),
      ["false", "true"],
    );
    assert.equal(byId["erode-toggle"].textContent, "Run storm");
    assert.equal(byId["erode-step"].textContent, "+20 s storm");
    assert.equal(byId["erode-jump"].textContent, "+120 s storm");

    syncErosionControls(doc, { preset: "plateau", years: 100_000, storm: 0, seed: 42 }, true);
    assert.equal(byId["erode-toggle"].textContent, "Pause erosion");
    assert.equal(byId["erode-toggle"].attrs["aria-pressed"], "true");
  });
});

describe("bindErosionControls", () => {
  // Dispatches preset selection, toggle, step and jump callbacks when buttons are clicked.
  it("wires preset, toggle, step and jump click handlers", () => {
    const { doc, listeners } = fakeErosionDoc();
    const events = [];
    bindErosionControls(doc, {
      onSelectPreset: (p) => events.push(["preset", p]),
      onToggleErode: () => events.push(["toggle"]),
      onStep: () => events.push(["step"]),
      onJump: () => events.push(["jump"]),
    });
    for (const l of listeners) l.fn();
    assert.deepEqual(events, [
      ["preset", "plateau"],
      ["preset", "storm"],
      ["toggle"],
      ["step"],
      ["jump"],
    ]);
  });
});
