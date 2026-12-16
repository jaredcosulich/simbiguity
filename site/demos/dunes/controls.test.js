import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  bindControls,
  clampUStar,
  clampWindDir,
  formatUStar,
  formatWindDir,
  syncControls,
  syncInputs,
} from "./controls.js";
import { SCENE_INFO } from "./state.js";

describe("clampUStar", () => {
  // Clamps friction velocity u* to 0.00..0.80 m/s and snaps to 0.01 m/s steps.
  it("clamps and rounds friction velocity to hundredth steps", () => {
    assert.equal(clampUStar(-0.5), 0);
    assert.equal(clampUStar(1.4), 0.8);
    assert.equal(clampUStar(0.476), 0.48);
    assert.equal(clampUStar("0.23"), 0.23);
  });
});

describe("formatUStar", () => {
  // Formats friction velocity labels with two decimals and m/s units.
  it("formats friction velocity labels consistently", () => {
    assert.equal(formatUStar(0), "0.00 m/s");
    assert.equal(formatUStar(0.48), "0.48 m/s");
    assert.equal(formatUStar(2.0), "0.80 m/s");
  });
});

describe("clampWindDir", () => {
  // Wraps negative and over-360 bearings into 0..355 degrees in 5-degree steps.
  it("wraps negative and over-360 bearings into five-degree steps", () => {
    assert.equal(clampWindDir(270), 270);
    assert.equal(clampWindDir(-90), 270);
    assert.equal(clampWindDir(360), 0);
    assert.equal(clampWindDir(263), 265);
    assert.equal(clampWindDir(359), 0);
  });
});

describe("formatWindDir", () => {
  // Appends the matching eight-point compass bearing to formatted degrees.
  it("formats degrees with eight-point compass bearings", () => {
    assert.equal(formatWindDir(0), "0° (N)");
    assert.equal(formatWindDir(90), "90° (E)");
    assert.equal(formatWindDir(180), "180° (S)");
    assert.equal(formatWindDir(270), "270° (W)");
    assert.equal(formatWindDir(225), "225° (SW)");
  });
});

describe("syncControls", () => {
  // Updates scene metadata text, tab aria-selected states, and Play or Pause button label.
  it("syncs scene metadata tabs and pause label", () => {
    const els = {
      "scene-title": {},
      "scene-blurb": {},
      "scene-caption": {},
      pause: {},
    };
    const tabs = [
      { dataset: { scene: "barchans" }, attrs: {}, setAttribute(k, v) { this.attrs[k] = v; } },
      { dataset: { scene: "snowfence" }, attrs: {}, setAttribute(k, v) { this.attrs[k] = v; } },
    ];
    const doc = {
      getElementById: (id) => els[id] ?? null,
      querySelectorAll: () => tabs,
    };

    syncControls(doc, { scene: "snowfence" }, true);
    assert.equal(els["scene-title"].textContent, SCENE_INFO.snowfence.title);
    assert.equal(els["scene-blurb"].textContent, SCENE_INFO.snowfence.blurb);
    assert.equal(els["scene-caption"].textContent, SCENE_INFO.snowfence.caption);
    assert.equal(els.pause.textContent, "Play");
    assert.equal(tabs[0].attrs["aria-selected"], "false");
    assert.equal(tabs[1].attrs["aria-selected"], "true");

    syncControls(doc, { scene: "unknown" }, false);
    assert.equal(els["scene-title"].textContent, SCENE_INFO.barchans.title);
    assert.equal(els.pause.textContent, "Pause");
  });
});

describe("syncInputs", () => {
  // Clamps wind controls and updates slider values, formatted labels, and material selector.
  it("syncs uStar direction and material inputs", () => {
    const els = {
      "ustar-slider": {},
      "ustar-val": {},
      "dir-slider": {},
      "dir-val": {},
      "material-select": {},
    };
    const doc = { getElementById: (id) => els[id] ?? null };
    syncInputs(doc, 0.344, -90, "fresh-snow");
    assert.equal(els["ustar-slider"].value, "0.34");
    assert.equal(els["ustar-val"].textContent, "0.34 m/s");
    assert.equal(els["dir-slider"].value, "270");
    assert.equal(els["dir-val"].textContent, "270° (W)");
    assert.equal(els["material-select"].value, "fresh-snow");
  });
});

function makeControlFixture() {
  const events = [];
  const makeEl = (value = "") => {
    const listeners = {};
    return {
      value,
      textContent: "",
      addEventListener(type, fn) { listeners[type] = fn; },
      fire(type) { listeners[type]?.(); },
    };
  };
  const tab = {
    dataset: { scene: "reversal" },
    fn: null,
    addEventListener(_t, fn) { this.fn = fn; },
  };
  const els = {
    "step-hours": makeEl(),
    "flip-wind": makeEl(),
    pause: makeEl(),
    restart: makeEl(),
    "ustar-slider": makeEl("0.52"),
    "ustar-val": makeEl(),
    "dir-slider": makeEl("90"),
    "dir-val": makeEl(),
    "material-select": makeEl("old-snow"),
  };
  const doc = {
    getElementById: (id) => els[id] ?? null,
    querySelectorAll: () => [tab],
  };
  const handlers = {
    onScene: (s) => events.push(["scene", s]),
    onStepHours: (h) => events.push(["step", h]),
    onFlipWind: () => events.push(["flip"]),
    onTogglePause: () => events.push(["pause"]),
    onRestart: () => events.push(["restart"]),
    onUStar: (u) => events.push(["ustar", u]),
    onDir: (d) => events.push(["dir", d]),
    onMaterial: (m) => events.push(["material", m]),
  };
  return { doc, els, tab, events, handlers };
}

describe("bindControls", () => {
  // Dispatches tab clicks, action buttons, slider input events, and material changes to handlers.
  it("wires tabs buttons sliders and material selector to callbacks", () => {
    const fixture = makeControlFixture();
    bindControls(fixture.doc, fixture.handlers);

    fixture.tab.fn();
    fixture.els["step-hours"].fire("click");
    fixture.els["flip-wind"].fire("click");
    fixture.els.pause.fire("click");
    fixture.els.restart.fire("click");
    fixture.els["ustar-slider"].fire("input");
    fixture.els["dir-slider"].fire("input");
    fixture.els["material-select"].fire("change");

    assert.deepEqual(fixture.events, [
      ["scene", "reversal"],
      ["step", 6.0],
      ["flip"],
      ["pause"],
      ["restart"],
      ["ustar", 0.52],
      ["dir", 90],
      ["material", "old-snow"],
    ]);
    assert.equal(fixture.els["ustar-val"].textContent, "0.52 m/s");
    assert.equal(fixture.els["dir-val"].textContent, "90° (E)");
  });
});
