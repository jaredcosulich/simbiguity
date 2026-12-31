// Unit tests for site/demos/material-catalog/format.js: number formatters,
// swatch CSS backgrounds, sensory taglines, and floor clearcoat copy.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  fmt,
  fmtDensity,
  fmtK,
  formatClearcoatNote,
  sensoryTagline,
  swatchBackground,
} from "./format.js";

describe("fmt", () => {
  // Formats finite numbers to fixed decimals and renders null, undefined, or NaN as an en-dash.
  it("formats numbers and falls back to en-dash", () => {
    assert.equal(fmt(0.456, 2), "0.46");
    assert.equal(fmt(3, 0), "3");
    assert.equal(fmt(null), "–");
    assert.equal(fmt(undefined), "–");
    assert.equal(fmt(NaN), "–");
  });
});

describe("fmtDensity", () => {
  // Formats dense solids with grouped integers, light gases with two decimals, and invalid values as en-dash.
  it("formats solid and gas densities and handles invalid input", () => {
    assert.equal(fmtDensity(2700), "2,700 kg/m³");
    assert.equal(fmtDensity(1.225), "1.23 kg/m³");
    assert.equal(fmtDensity(Infinity), "–");
  });
});

describe("fmtK", () => {
  // Adapts conductivity decimal precision across insulators, stone, and metals.
  it("adapts precision for metals, stone, and insulators", () => {
    assert.equal(fmtK(401), "401 W/(m·K)");
    assert.equal(fmtK(2.8), "2.80 W/(m·K)");
    assert.equal(fmtK(0.04), "0.040 W/(m·K)");
    assert.equal(fmtK(NaN), "–");
  });
});

describe("swatchBackground", () => {
  // Generates distinct CSS backgrounds for gases, liquids, metals, and dielectrics.
  it("builds CSS gradients for gas, liquid, metal, and dielectric entries", () => {
    assert.match(swatchBackground({ phase: "gas", look: null }), /#e7f0f8/);
    assert.match(swatchBackground({ phase: "liquid", look: null }), /#d7e4ef/);
    const metalBg = swatchBackground({
      phase: "solid",
      metal: true,
      look: { albedo: [0.9, 0.7, 0.4], roughness: 0.2, ior: 1.5 },
    });
    assert.match(metalBg, /radial-gradient/);
    assert.match(metalBg, /linear-gradient\(135deg/);
    const woodBg = swatchBackground({
      phase: "solid",
      metal: false,
      look: { albedo: [0.3, 0.2, 0.1], roughness: 0.55, ior: 1.5 },
    });
    assert.match(woodBg, /linear-gradient\(160deg/);
  });
});

describe("sensoryTagline", () => {
  // Summarizes warmth, grip, and sound absorption across copper, marble, wool, and air.
  it("describes touch warmth, grip, and acoustics accurately", () => {
    assert.equal(
      sensoryTagline({
        heat: { conductivity: 400 },
        mechanics: { friction: 0.8 },
        sound: { absorption: [0.01, 0.01, 0.01, 0.02, 0.02, 0.02] },
      }),
      "feels icy to touch · high grip · reflects nearly all sound",
    );
    assert.equal(
      sensoryTagline({
        heat: { conductivity: 2.8 },
        mechanics: { friction: 0.5 },
        sound: { absorption: [0.05, 0.08, 0.1, 0.1, 0.1, 0.1] },
      }),
      "feels cool underfoot · steady grip · moderate damping",
    );
    assert.equal(
      sensoryTagline({
        heat: { conductivity: 0.04 },
        mechanics: { friction: 0.3 },
        sound: { absorption: [0.1, 0.2, 0.3, 0.4, 0.5, 0.6] },
      }),
      "strongly insulating · low grip · absorbs high notes",
    );
    assert.equal(
      sensoryTagline({
        heat: { conductivity: 0.17 },
        mechanics: { friction: null },
        sound: { absorption: null },
      }),
      "feels warm & grounded · fluid · transmits bulk sound",
    );
  });
});

describe("formatClearcoatNote", () => {
  // Distinguishes water-film buildup, pre-existing base clearcoat, and uncoated dry surfaces.
  it("explains added water film, base catalog clearcoat, and uncoated surfaces", () => {
    assert.match(
      formatClearcoatNote({ clearcoat: 0 }, { clearcoat: 0.6 }, "raw"),
      /water film/i,
    );
    assert.match(
      formatClearcoatNote({ clearcoat: 0.75 }, { clearcoat: 0.75 }, "raw"),
      /Base catalog clearcoat \(0\.75\)/,
    );
    assert.match(
      formatClearcoatNote({ clearcoat: 0 }, { clearcoat: 0 }, "raw"),
      /No clearcoat/,
    );
  });
});
