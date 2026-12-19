import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  TEXT_EVERY_MS,
  readoutElements,
  readoutText,
  textDue,
  viewportText,
  writeReadouts,
} from "./readouts.js";

const READING = { time: 1.23456, steps: 74, lastSteps: 1, alpha: 0.41666, hash: "00ff00ff12345678" };
const STATS = { p50: 1.5, p95: 2.25, p99: 4, refreshMs: 1000 / 144, dropped: 2, scale: 0.734 };

describe("readoutText", () => {
  // Each number is shown with its unit at a sensible precision: time to
  // the hundredth of a second, alpha to three places, frame costs in ms.
  it("formats every readout", () => {
    assert.deepEqual(readoutText(READING, STATS), {
      time: "1.23 s",
      steps: "74 (1 this frame)",
      alpha: "0.417",
      p50: "1.50 ms",
      p95: "2.25 ms",
      p99: "4.00 ms",
      refresh: "144 Hz",
      dropped: "2",
      scale: "73 %",
      hash: "00ff00ff12345678",
    });
  });

  // Before the pacer has measured the display there is no refresh rate
  // to show: a dash, not "Infinity Hz".
  it("shows a dash before the refresh is measured", () => {
    assert.equal(readoutText(READING, { ...STATS, refreshMs: 0 }).refresh, "–");
  });
});

describe("textDue", () => {
  // The panel is rewritten four times a second, not every frame.
  it("is due only after the interval has passed", () => {
    assert.equal(textDue(1000, 1000 - TEXT_EVERY_MS), false);
    assert.equal(textDue(1001, 1000 - TEXT_EVERY_MS), true);
    assert.equal(textDue(300, 0), true);
  });
});

/** A fake element tree with `data-readout` elements. */
function fakeRoot(keys) {
  const els = keys.map((k) => ({ dataset: { readout: k }, textContent: "–" }));
  return { els, querySelectorAll: () => els };
}

describe("readoutElements and writeReadouts", () => {
  // Elements are found by their key and written; a text with no element
  // on the page is skipped rather than throwing.
  it("writes each text into its element", () => {
    const root = fakeRoot(["time", "hash"]);
    const out = readoutElements(root);
    writeReadouts(out, { time: "2.00 s", hash: "ab", missing: "x" });
    assert.deepEqual(root.els.map((e) => e.textContent), ["2.00 s", "ab"]);
  });
});

describe("viewportText", () => {
  // Formats upscaled internal-to-native dimensions, native-only dimensions, and empty fallback.
  it("formats upscaled and native viewport strings", () => {
    assert.equal(viewportText(null), "–");
    assert.equal(
      viewportText({ displayWidth: 1280, displayHeight: 720, renderWidth: 1280, renderHeight: 720, upscaling: false }),
      "1280×720 native",
    );
    assert.equal(
      viewportText({ displayWidth: 1280, displayHeight: 720, renderWidth: 858, renderHeight: 482, upscaling: true }),
      "858×482 → 1280×720",
    );
  });
});
