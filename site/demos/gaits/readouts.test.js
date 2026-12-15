import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  GRAVITY,
  describeFlyState,
  describePanelState,
  describeSwimState,
  formatFlightRegime,
  formatGaitLabel,
  formatNumber,
  formatSwimMode,
  gaitDiagramAnnotation,
  gaitMechanismLabel,
  maxWalkSpeed,
  swimLabelsForState,
} from "./readouts.js";

describe("gaits readout formatters", () => {
  // Formats every known gait label and falls back safely for unknown values.
  it("formats gait labels and mechanism names", () => {
    assert.equal(formatGaitLabel("walk"), "Walk");
    assert.equal(formatGaitLabel("run"), "Run");
    assert.equal(formatGaitLabel("trot"), "Trot");
    assert.equal(formatGaitLabel("pace"), "Pace");
    assert.equal(formatGaitLabel("canter"), "Canter");
    assert.equal(formatGaitLabel("gallop"), "Gallop");
    assert.equal(formatGaitLabel(null), "Walk");

    assert.match(gaitMechanismLabel("walk"), /pendulum/i);
    assert.match(gaitMechanismLabel("trot"), /SLIP/i);
    assert.match(gaitMechanismLabel("gallop"), /SLIP/i);
  });

  // Computes inverted-pendulum max walk speed sqrt of gL and formats numbers safely.
  it("computes max walk speed and formats finite or non-finite numbers", () => {
    const vMax = maxWalkSpeed(0.9);
    assert.ok(Math.abs(vMax - Math.sqrt(GRAVITY * 0.9)) < 1e-12);
    assert.ok(Math.abs(vMax - 2.971) < 0.005);

    assert.equal(formatNumber(1.2345, 2), "1.23");
    assert.equal(formatNumber(NaN, 2), "—");
    assert.equal(formatNumber(Infinity, 1), "—");
  });

  // Produces informative summaries for horse, human, dog, and diagrams panels and annotations.
  it("describes panel states and gait diagram annotations", () => {
    assert.match(describePanelState("diagrams", null), /Four quadruped gaits/);
    assert.equal(describePanelState("horse", null), "");

    const humanWalk = describePanelState("human", {
      gait: "walk",
      froude: 0.2,
      dutyFactor: 0.65,
      legLength: 0.9,
      speed: 1.3,
      strideFreqHz: 0.95,
      terrainKind: 0,
    });
    assert.match(humanWalk, /vaulting/);

    const humanRun = describePanelState("human", {
      gait: "run",
      froude: 1.2,
      dutyFactor: 0.38,
      legLength: 0.9,
      speed: 3.3,
      strideFreqHz: 1.5,
      terrainKind: 0,
    });
    assert.match(humanRun, /spring-mass/);

    const dogBumpy = describePanelState("dog", {
      gait: "trot",
      froude: 1.1,
      dutyFactor: 0.43,
      legLength: 0.45,
      speed: 2.2,
      strideFreqHz: 2.3,
      terrainKind: 1,
    });
    assert.match(dogBumpy, /bumpy hills/);

    const horseTrot = describePanelState("horse", {
      gait: "trot",
      froude: 1.09,
      dutyFactor: 0.42,
      legLength: 1.35,
      speed: 3.8,
      strideFreqHz: 1.8,
      terrainKind: 0,
    });
    assert.match(horseTrot, /Horse quadruped/);

    assert.match(gaitDiagramAnnotation("walk"), /lateral sequence/);
    assert.match(gaitDiagramAnnotation("trot"), /diagonal pairs/);
    assert.match(gaitDiagramAnnotation("pace"), /lateral pairs/);
    assert.match(gaitDiagramAnnotation("gallop"), /transverse sequence/);
    assert.equal(gaitDiagramAnnotation("other"), "");
  });

  // Formats swimming modes, flight regimes, swim labels, and swim or flight summaries.
  it("formats swim and flight labels regimes and state descriptions", () => {
    assert.match(formatSwimMode("anguilliform"), /whole-body/i);
    assert.match(formatSwimMode("thunniform"), /lunate tail/i);
    assert.match(formatSwimMode("carangiform"), /posterior/i);

    assert.equal(formatFlightRegime("takeoff"), "Takeoff");
    assert.equal(formatFlightRegime("hover"), "Hover");
    assert.match(formatFlightRegime("stall"), /Stall/);
    assert.equal(formatFlightRegime("cruise"), "Cruise");

    assert.equal(swimLabelsForState({ preset: "trout-sprint" }).secondaryKey, "sprint");
    assert.equal(
      swimLabelsForState({ preset: "eel-wave", primary: "eel", secondary: "trout" }).primaryLabel,
      "Eel",
    );

    assert.equal(describeSwimState(null, null), "");
    const swimDesc = describeSwimState(
      { mode: "carangiform", speed: 0.77, strouhal: 0.31 },
      { mode: "anguilliform", speed: 0.64, strouhal: 0.375 },
    );
    assert.match(swimDesc, /Strouhal cruising band/);

    assert.equal(describeFlyState(null, "pigeon"), "");
    const humDesc = describeFlyState(
      { massKg: 0.0032, wingspanM: 0.088, airspeed: 0.0, activeHz: 45.6, wingLoading: 31.4 },
      "hummingbird",
    );
    assert.match(humDesc, /figure-8 flapping/);

    const stallDesc = describeFlyState(
      {
        massKg: 0.4,
        wingspanM: 0.67,
        airspeed: 6.2,
        minSpeed: 8.44,
        pennycuickHz: 7.72,
        wingLoading: 65.4,
        liftN: 1.9,
        regime: "stall",
        stalled: true,
      },
      "pigeon",
    );
    assert.match(stallDesc, /STALLED/);
  });
});
