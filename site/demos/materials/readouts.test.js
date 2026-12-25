import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  SPECTRAL_PHOTO_HUD,
  fmt,
  ninthVerdict,
  photoProgressText,
  readoutText,
  spectroscopeHudText,
} from "./readouts.js";

describe("fmt", () => {
  // One decimal by default, padded so readouts do not jump in width: 63.66 shows as 63.7, 2 as 2.0.
  it("rounds to one decimal by default", () => {
    assert.equal(fmt(63.66), "63.7");
    assert.equal(fmt(2), "2.0");
  });

  // Whole numbers can be asked for, with thousands separators for big fluxes.
  it("formats whole numbers with separators", () => {
    assert.equal(fmt(800, 0), "800");
    assert.equal(fmt(1200, 0), "1,200");
  });
});

describe("readoutText", () => {
  const oneMetre = { lights: 1, lumens: 800, candela: 800 / (4 * Math.PI), lux: 800 / (4 * Math.PI), ev100: 4 };

  // An 800 lm bulb 1 m away: 63.7 cd and 63.7 lx, the inverse-square law at d = 1 where lux equals candela.
  it("shows the single bulb in real units", () => {
    assert.deepEqual(readoutText(oneMetre, { distance: 1, lights: 1 }), {
      lights: "1",
      lumens: "800 lm",
      candela: "63.7 cd",
      distance: "1.0 m",
      lux: "63.7 lx",
      ev: "EV 4",
    });
  });

  // At 2 m the same bulb gives a quarter of the lux, 15.9 lx, and the distance readout follows.
  it("shows a quarter of the light at twice the distance", () => {
    const t = readoutText({ ...oneMetre, lux: oneMetre.lux / 4 }, { distance: 2, lights: 1 });
    assert.equal(t.distance, "2.0 m");
    assert.equal(t.lux, "15.9 lx");
  });

  // With eight ring lights each sits at a different distance, so distance and lux show a dash instead of a misleading number.
  it("dashes distance and lux for the ring of lights", () => {
    const t = readoutText({ ...oneMetre, lights: 8, lumens: 150 }, { distance: 1, lights: 8 });
    assert.equal(t.lights, "8");
    assert.equal(t.lumens, "150 lm");
    assert.equal(t.distance, "—");
    assert.equal(t.lux, "—");
  });
});

describe("ninthVerdict", () => {
  // The decoder's refusal is shown as an error sentence ending in a full stop.
  it("reports a refusal as an error", () => {
    assert.deepEqual(ninthVerdict("a frame may carry at most 8 lights; this one had 9"), {
      text: "Refused: a frame may carry at most 8 lights; this one had 9.",
      error: true,
    });
  });

  // If the ninth light were ever accepted the page says so plainly rather than hiding the bug.
  it("flags an unexpected acceptance", () => {
    assert.deepEqual(ninthVerdict(null), { text: "Accepted (this should not happen).", error: false });
  });
});

describe("photoProgressText", () => {
  // Below 1 spp shows two decimal places while tracing the first pass.
  it("formats fractional progress below one sample", () => {
    assert.equal(photoProgressText(0.25, 32), "0.25 spp — tracing…");
    assert.equal(photoProgressText(-1, 32), "0.00 spp — tracing…");
  });

  // Mid-trace progress shows accumulated samples against the goal.
  it("formats in-progress multi-sample counts", () => {
    assert.equal(photoProgressText(4.5, 32), "4.5 / 32 spp — tracing…");
    assert.equal(photoProgressText(1.0, 1), "1.0 / 32 spp — tracing…");
  });

  // Once a target of at least 16 spp is reached the readout reports convergence.
  it("reports converged when reaching a target of at least sixteen samples", () => {
    assert.equal(photoProgressText(16, 16), "16 spp — converged");
    assert.equal(photoProgressText(32.2, 32), "32 spp — converged");
  });
});

describe("spectroscopeHudText", () => {
  // Static spectral photo banner names hero wavelength x3 and CIE 1931.
  it("exposes the spectral photo hud banner", () => {
    assert.equal(SPECTRAL_PHOTO_HUD, "Spectral photo: hero λ ×3 · CIE 1931");
  });

  // Monochrome lines display measured and predicted bend angles with two decimal places.
  it("formats monochrome measured and predicted bend angles", () => {
    assert.equal(spectroscopeHudText(66.342, 66.343, "d"), "Bent 66.34° · predicted 66.34°");
    assert.equal(spectroscopeHudText(Number.NaN, 69.157, "f"), "Predicted 69.16°");
  });

  // White light labels the prediction as the sodium d-line and handles non-finite inputs cleanly.
  it("labels d-line prediction for white light and handles non-finite values", () => {
    assert.equal(spectroscopeHudText(66.38, 66.343, "white"), "Bent 66.38° · predicted d-line 66.34°");
    assert.equal(spectroscopeHudText(Number.NaN, 66.343, "white"), "Predicted d-line 66.34°");
    assert.equal(spectroscopeHudText(Number.NaN, Number.NaN, "c"), "Predicted –");
  });
});
