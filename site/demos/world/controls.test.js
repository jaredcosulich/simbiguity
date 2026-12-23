import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  bindControls,
  formatHour,
  formatReadouts,
  pressedStates,
  syncControls,
  writeReadouts,
} from "./controls.js";

describe("formatHour", () => {
  // Formats fractional solar hours as zero-padded HH:MM strings.
  it("formats fractional hours as HH MM", () => {
    assert.equal(formatHour(7.0), "07:00");
    assert.equal(formatHour(18.5), "18:30");
    assert.equal(formatHour(12.25), "12:15");
  });
});

describe("formatReadouts", () => {
  // Formats indoor/outdoor readouts, exposure, streaming progress and stage timings.
  it("formats bridge readouts for HUD display", () => {
    const out = formatReadouts({
      eye: { x: 0.1, y: 40.0, z: -2.2 },
      inside: true,
      cellsDrawn: 1,
      outsideSeen: false,
      nodesDrawn: 24,
      clipmapVertices: 0,
      ev100: 7.45,
      adaptationLuminance: 22.3,
      streamStage: "rocks",
      streamPct: 48.4,
      stageMs: { core: 14.2, rings: 3.1, rocks: 5.5, fields: 0.0, colliders: 0.0 },
    });
    assert.equal(out.location, "Inside cottage");
    assert.equal(out.outside, "no");
    assert.equal(out.clipmap, "0");
    assert.equal(out.stream, "rocks (48%)");
    assert.match(out.ev100, /7\.45 EV/);
    assert.match(out.stages, /core 14\.2/);
  });

  // Handles outdoor state and missing stage timing objects gracefully.
  it("handles outdoor location and missing stage timings", () => {
    const out = formatReadouts({
      eye: { x: -7.5, y: 42.0, z: -15.5 },
      inside: false,
      cellsDrawn: 1,
      outsideSeen: true,
      nodesDrawn: 32,
      clipmapVertices: 16807,
      ev100: 14.0,
      adaptationLuminance: 2000,
      streamStage: "done",
      streamPct: 100,
    });
    assert.equal(out.location, "Outside on hillside");
    assert.equal(out.outside, "yes");
    assert.equal(out.stages, "–");
  });
});

function fakeDoc() {
  const els = new Map();
  const makeEl = (id, dataset = {}) => {
    const attrs = {};
    const listeners = {};
    const el = {
      id,
      dataset,
      value: "",
      textContent: "",
      setAttribute(k, v) { attrs[k] = v; },
      getAttribute(k) { return attrs[k]; },
      addEventListener(type, fn) { (listeners[type] ||= []).push(fn); },
      trigger(type) { for (const fn of listeners[type] || []) fn(); },
    };
    if (id) els.set(id, el);
    return el;
  };
  for (const id of [
    "r-location", "r-cells", "r-outside", "r-nodes", "r-clipmap",
    "r-ev100", "r-stream", "r-stages", "r-pos", "r-renderer",
    "hour", "hour-out", "door-toggle",
  ]) {
    makeEl(id);
  }
  const placeBtns = ["inside", "doorway", "hillside", "look-back"].map((p) => makeEl("", { place: p }));
  const presetBtns = ["7.0", "12.0", "18.5"].map((h) => makeEl("", { presetHour: h }));
  return {
    els,
    placeBtns,
    presetBtns,
    doc: {
      getElementById: (id) => els.get(id) || null,
      querySelectorAll: (sel) => (sel === "[data-place]" ? placeBtns : presetBtns),
    },
  };
}

describe("pressedStates and syncControls", () => {
  // Computes pressed flags for the active place and front door button.
  it("computes active place and door pressed states", () => {
    const p = pressedStates({ place: "doorway", doorOpen: false });
    assert.equal(p.places.doorway, true);
    assert.equal(p.places.inside, false);
    assert.equal(p.doorOpen, false);
  });

  // Syncs slider values, aria-pressed flags and HUD readout text into DOM nodes.
  it("syncs controls and writes readouts including renderer label", () => {
    const { doc, els, placeBtns } = fakeDoc();
    syncControls(doc, { place: "hillside", hour: 18.5, doorOpen: false });
    assert.equal(els.get("hour").value, "18.5");
    assert.equal(els.get("hour-out").textContent, "18:30");
    assert.equal(els.get("door-toggle").textContent, "Front door: Shut");
    assert.equal(placeBtns[2].getAttribute("aria-pressed"), "true");

    writeReadouts(doc, {
      eye: { x: 0, y: 0, z: 0 },
      inside: true,
      cellsDrawn: 1,
      outsideSeen: true,
      nodesDrawn: 10,
      clipmapVertices: 7203,
      ev100: 8,
      adaptationLuminance: 30,
      streamStage: "done",
      streamPct: 100,
    }, "WebGPU");
    assert.equal(els.get("r-renderer").textContent, "WebGPU");
    assert.equal(els.get("r-outside").textContent, "yes");
  });
});

describe("bindControls", () => {
  // Invokes callbacks for hour slider, preset hours, door toggle and place buttons.
  it("wires input and button click events to callbacks", () => {
    const { doc, els, placeBtns, presetBtns } = fakeDoc();
    let hourSeen = 0;
    let doorToggles = 0;
    let placeSeen = "";
    bindControls(doc, {
      onHour: (h) => { hourSeen = h; },
      onDoorToggle: () => { doorToggles += 1; },
      onPlace: (p) => { placeSeen = p; },
    });
    els.get("hour").value = "99";
    els.get("hour").trigger("input");
    assert.equal(hourSeen, 20.5);
    presetBtns[2].trigger("click");
    assert.equal(hourSeen, 18.5);
    els.get("door-toggle").trigger("click");
    assert.equal(doorToggles, 1);
    placeBtns[3].trigger("click");
    assert.equal(placeSeen, "look-back");
  });
});
