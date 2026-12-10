import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  BLOOD_DENSITY_G_PER_ML,
  formatBalloonReadouts,
  formatPulseReadouts,
  formatTimelineReadouts,
  summarizeBalloon,
  writeReadouts,
} from "./readouts.js";

describe("summarizeBalloon", () => {
  // Extracts peak flow, peak volume, minimum deoxy-Hb, peak BOLD and Mosso blood mass.
  it("computes peaks minimums and Mosso blood mass from balloon traces", () => {
    const balloon = {
      flow: [1.0, 1.45, 1.3],
      volume: [1.0, 1.12, 1.14],
      deoxyHb: [1.0, 0.88, 0.92],
      deltaVolMl: [0.0, 6.0, 7.0],
    };
    const boldPct = [0.0, 2.4, 2.1];
    const s = summarizeBalloon(balloon, boldPct);
    assert.equal(s.peakFlow, 1.45);
    assert.equal(s.peakVol, 1.14);
    assert.equal(s.minDeoxy, 0.88);
    assert.equal(s.peakDeltaMl, 7.0);
    assert.equal(s.peakBoldPct, 2.4);
    assert.ok(Math.abs(s.bloodMassG - 7.0 * BLOOD_DENSITY_G_PER_ML) < 1e-12);
  });

  // Resting or empty arrays stay at baseline 1.0 and zero change.
  it("returns resting baseline for empty arrays", () => {
    const s = summarizeBalloon({ flow: [], volume: [], deoxyHb: [], deltaVolMl: [] }, []);
    assert.equal(s.peakFlow, 1.0);
    assert.equal(s.peakVol, 1.0);
    assert.equal(s.minDeoxy, 1.0);
    assert.equal(s.peakDeltaMl, 0.0);
    assert.equal(s.bloodMassG, 0.0);
  });
});

describe("formatTimelineReadouts", () => {
  // Formats peak lag, undershoot lag relative to onset, and peak BOLD percentage.
  it("formats positive peak lag undershoot lag and bold percentage", () => {
    const out = formatTimelineReadouts(
      { peakTime: 9.0, peakVal: 0.17, troughTime: 19.5, troughVal: -0.02 },
      4.0,
      2.35,
    );
    assert.equal(out.peakLag, "5.0 s");
    assert.equal(out.troughLag, "15.5 s");
    assert.equal(out.bold, "+2.35%");
  });

  // Uses em-dash placeholders when no peak or undershoot exceeds threshold.
  it("uses dashes when signal has no peak or undershoot", () => {
    const out = formatTimelineReadouts(
      { peakTime: 0, peakVal: 0, troughTime: 0, troughVal: 0 },
      4.0,
      0,
    );
    assert.equal(out.peakLag, "—");
    assert.equal(out.troughLag, "—");
    assert.equal(out.bold, "+0.00%");
  });
});

describe("formatBalloonReadouts", () => {
  // Formats normalised multipliers and Mosso volume plus mass string.
  it("formats flow volume deoxy and Mosso strings", () => {
    const out = formatBalloonReadouts({
      peakFlow: 1.5,
      peakVol: 1.1385,
      minDeoxy: 0.8752,
      peakDeltaMl: 6.925,
      bloodMassG: 7.3405,
    });
    assert.equal(out.flow, "1.50×");
    assert.equal(out.volume, "1.139×");
    assert.equal(out.deoxy, "0.875×");
    assert.equal(out.mosso, "+6.92 mL (+7.34 g)");
  });
});

describe("formatPulseReadouts", () => {
  // Formats systolic/diastolic, pulse pressure with reference, MAP and decay tau.
  it("formats arterial pressure summary strings", () => {
    const out = formatPulseReadouts(
      { systolic: 138.4, diastolic: 66.2, mean: 95.1, pulsePressure: 72.2, tau: 0.714 },
      { pulsePressure: 38.4 },
    );
    assert.equal(out.bp, "138 / 66 mmHg");
    assert.equal(out.pp, "72 mmHg (ref 38)");
    assert.equal(out.map, "95 mmHg");
    assert.equal(out.tau, "0.71 s");
  });
});

describe("writeReadouts", () => {
  // Writes every formatted field to its corresponding DOM element by id.
  it("populates all eleven readout elements in document", () => {
    const ids = [
      "readout-peak-lag",
      "readout-trough-lag",
      "readout-bold",
      "readout-flow",
      "readout-volume",
      "readout-deoxy",
      "readout-mosso",
      "readout-bp",
      "readout-pp",
      "readout-map",
      "readout-tau",
    ];
    const map = new Map(ids.map((id) => [id, { textContent: "" }]));
    const doc = { getElementById: (id) => map.get(id) };
    writeReadouts(doc, {
      timeline: { peakLag: "5.0 s", troughLag: "15.5 s", bold: "+2.10%" },
      balloon: { flow: "1.50×", volume: "1.139×", deoxy: "0.875×", mosso: "+6.93 mL (+7.34 g)" },
      pulse: { bp: "120 / 80 mmHg", pp: "40 mmHg (ref 40)", map: "95 mmHg", tau: "1.58 s" },
    });
    assert.equal(map.get("readout-peak-lag").textContent, "5.0 s");
    assert.equal(map.get("readout-mosso").textContent, "+6.93 mL (+7.34 g)");
    assert.equal(map.get("readout-tau").textContent, "1.58 s");
  });
});
