import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { fmt, formatMetered, readoutText, verdict, writeReadouts } from "./readouts.js";

describe("formatMetered", () => {
  // Fractional shutter speeds format as reciprocal seconds alongside rounded ISO.
  it("formats fractional shutter speeds and ISO", () => {
    assert.equal(formatMetered(1 / 30, 1470.2), "1/30 s · ISO 1470");
    assert.equal(formatMetered(1 / 64, 100), "1/64 s · ISO 100");
  });

  // Long exposures of 0.5 s or longer format as decimal seconds.
  it("formats long exposures as decimal seconds", () => {
    assert.equal(formatMetered(0.5, 25600), "0.5 s · ISO 25600");
    assert.equal(formatMetered(2.25, 1600), "2.3 s · ISO 1600");
  });

  // Non-positive or non-finite inputs fall back to a dash.
  it("returns a dash for invalid shutter or ISO", () => {
    assert.equal(formatMetered(0, 100), "–");
    assert.equal(formatMetered(1 / 60, Number.NaN), "–");
    assert.equal(formatMetered(-0.1, 400), "–");
  });
});

describe("writeReadouts", () => {
  // Each entry lands in the element whose id is `r-` plus its key.
  it("writes each text into its r- element", () => {
    const els = { "r-ev": {}, "r-wall": {} };
    writeReadouts({ getElementById: (id) => els[id] }, { ev: "EV 6.2", wall: "0.050 (within range)" });
    assert.equal(els["r-ev"].textContent, "EV 6.2");
    assert.equal(els["r-wall"].textContent, "0.050 (within range)");
  });
});

describe("fmt", () => {
  // Numbers of 10 and up are rounded and grouped with a thin space, the
  // way the page writes 12 665 cd/m².
  it("groups large numbers with spaces", () => {
    assert.equal(fmt(12665.15), "12 665");
    assert.equal(fmt(6000), "6 000");
    assert.equal(fmt(10), "10");
  });

  // Below 10 the requested number of decimals is kept.
  it("keeps decimals below ten", () => {
    assert.equal(fmt(0.02, 2), "0.02");
    assert.equal(fmt(3.14159), "3.1");
  });

  // Infinity or NaN is shown as a dash, not as "NaN".
  it("shows a dash for non-finite numbers", () => {
    assert.equal(fmt(Number.NaN), "–");
    assert.equal(fmt(Infinity), "–");
  });
});

describe("verdict", () => {
  // Four times white and above is blown out; below 0.005 is lost in
  // black; everything between is kept.
  it("names the three outcomes at their edges", () => {
    assert.equal(verdict(4), "blown out");
    assert.equal(verdict(3.99), "within range");
    assert.equal(verdict(0.005), "within range");
    assert.equal(verdict(0.0049), "lost in black");
  });
});

describe("readoutText", () => {
  // Every readout row gets its text from the readouts, dials, metered values, and focus distance.
  it("writes every readout row", () => {
    const r = { ev100: 6.2, bulbNits: 12665, bulbValue: 165, windowNits: 0.02, windowValue: 0.0003, wallValue: 0.05 };
    const t = readoutText(r, { aperture: 2, shutter: 30, iso: 800, focus: 3.1, autofocus: false });
    assert.deepEqual(t, {
      dials: "f/2 · 1/30 s · ISO 800",
      metered: "1/30 s · ISO 800",
      ev: "EV 6.2",
      focus: "3.10 m",
      bulb: "12 665 cd/m² → 165 (blown out)",
      window: "0.02 cd/m² → 0.00 (lost in black)",
      wall: "0.050 (within range)",
    });
    const af = readoutText(r, { aperture: 1.8, shutter: 60, iso: 200, focus: 1.65, autofocus: true });
    assert.equal(af.focus, "1.65 m (AF)");
    const ap = readoutText(
      r,
      { aperture: 2.8, shutter: 60, iso: 100, mode: "aperture-priority", focus: 3.1, autofocus: false },
      { shutterS: 1 / 30, iso: 1470 },
    );
    assert.equal(ap.metered, "1/30 s · ISO 1470");
    assert.equal(ap.dials, "f/2.8 · 1/30 s · ISO 1470 (AP)");
  });
});
