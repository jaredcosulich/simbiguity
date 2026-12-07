import { describe, it, beforeEach } from "node:test";
import assert from "node:assert/strict";

import { Tabs } from "./tabs.js";
import { SceneCopy } from "./scene-copy.js";
import { Controls } from "./controls.js";
import { ReadoutsPanel } from "./readouts-panel.js";
import { MAX_STIR, bindStir, clamp, stirFromDrag } from "./stir-input.js";
import { COPY } from "../copy.js";

/** One fake element: just the properties and methods the components touch. */
function fakeElement(extra = {}) {
  const attrs = {};
  const listeners = {};
  return {
    textContent: "",
    hidden: false,
    dataset: {},
    attrs,
    listeners,
    setAttribute: (k, v) => { attrs[k] = v; },
    addEventListener: (type, fn) => { (listeners[type] ??= []).push(fn); },
    fire(type, event = {}) { for (const fn of listeners[type] ?? []) fn(event); },
    ...extra,
  };
}

/** A fake document holding the fluids page's ids, tab buttons and view-only extras. */
function fakeDocument() {
  const ids = {};
  const tabs = ["candle", "draught", "kettle", "tank"].map((view) => fakeElement({ dataset: { view } }));
  const only = [fakeElement({ dataset: { only: "tank" } })];
  return {
    ids,
    tabs,
    only,
    getElementById: (id) => (id.startsWith("missing") ? null : (ids[id] ??= fakeElement())),
    querySelectorAll(selector) {
      if (selector === ".tabs button") return tabs;
      if (selector === "[data-only]") return only;
      return [];
    },
  };
}

let doc;
beforeEach(() => {
  doc = fakeDocument();
  globalThis.document = doc;
});

describe("Tabs", () => {
  // Clicking a tab reports its view; the page decides what happens next.
  it("reports the clicked view", () => {
    const picked = [];
    new Tabs((v) => picked.push(v));
    doc.tabs[2].fire("click");
    assert.deepEqual(picked, ["kettle"]);
  });

  // Exactly one tab is marked selected, for screen readers and the dark pill style.
  it("marks only the shown tab selected", () => {
    new Tabs(() => {}).show("tank");
    assert.deepEqual(doc.tabs.map((t) => t.attrs["aria-selected"]), ["false", "false", "false", "true"]);
  });
});

describe("SceneCopy", () => {
  // Each view puts its own title, explanation and caption on the page.
  it("shows the view's words", () => {
    new SceneCopy().show("kettle");
    assert.equal(doc.ids.title.textContent, COPY.kettle.title);
    assert.equal(doc.ids.blurb.textContent, COPY.kettle.blurb);
    assert.equal(doc.ids.caption.textContent, COPY.kettle.caption);
  });

  // The Swirl button and the dye readout belong to the tank only.
  it("hides tank-only extras elsewhere", () => {
    const copy = new SceneCopy();
    copy.show("candle");
    assert.equal(doc.only[0].hidden, true);
    copy.show("tank");
    assert.equal(doc.only[0].hidden, false);
  });
});

describe("Controls", () => {
  // Pause flips to Play and back, and the button always names what it will do next.
  it("toggles pause and relabels the button", () => {
    const c = new Controls({ restart() {}, swirl() {} });
    doc.ids.pause.fire("click");
    assert.equal(c.paused, true);
    assert.equal(doc.ids.pause.textContent, "Play");
    doc.ids.pause.fire("click");
    assert.equal(c.paused, false);
    assert.equal(doc.ids.pause.textContent, "Pause");
  });

  // Restart and Swirl call the page's actions.
  it("calls restart and swirl", () => {
    const log = [];
    new Controls({ restart: () => log.push("restart"), swirl: () => log.push("swirl") });
    doc.ids.restart.fire("click");
    doc.ids.swirl.fire("click");
    assert.deepEqual(log, ["restart", "swirl"]);
  });
});

describe("ReadoutsPanel", () => {
  // Each formatted value lands in its r-name element.
  it("writes each value to its element", () => {
    new ReadoutsPanel().show({ time: "1.0 s", fastest: "0.20 m/s" });
    assert.equal(doc.ids["r-time"].textContent, "1.0 s");
    assert.equal(doc.ids["r-fastest"].textContent, "0.20 m/s");
  });

  // A readout the page has no element for is skipped rather than crashing the frame.
  it("skips readouts with no element", () => {
    assert.doesNotThrow(() => new ReadoutsPanel().show({ missing: "x" }));
  });
});

describe("clamp", () => {
  // Stir speeds are kept within plus or minus three picture-widths per second.
  it("limits speeds both ways", () => {
    assert.equal(clamp(10), MAX_STIR);
    assert.equal(clamp(-10), -MAX_STIR);
    assert.equal(clamp(1.5), 1.5);
  });
});

describe("stirFromDrag", () => {
  // Moving a tenth of the picture to the right in a tenth of a second is one picture-width per second.
  it("turns a drag into a speed", () => {
    const s = stirFromDrag({ fx: 0.4, fy: 0.5, t: 1.0 }, { fx: 0.5, fy: 0.5, t: 1.1 }, 2 / 3);
    assert.equal(s.fx, 0.5);
    assert.ok(Math.abs(s.vx - 1) < 1e-12);
    assert.equal(s.vy, 0);
  });

  // Vertical movement is measured in picture-widths too: on a 3:2 picture, a full-height drag is 2/3 of a width.
  it("rescales vertical drags to widths", () => {
    const s = stirFromDrag({ fx: 0.5, fy: 0, t: 0 }, { fx: 0.5, fy: 1, t: 1 }, 2 / 3);
    assert.ok(Math.abs(s.vy - 2 / 3) < 1e-12);
  });

  // Two events with the same timestamp would divide by zero; the gap is floored at 1/240 s and the speed clamped.
  it("survives two events at the same instant", () => {
    const s = stirFromDrag({ fx: 0.1, fy: 0.5, t: 2 }, { fx: 0.2, fy: 0.5, t: 2 }, 1);
    assert.equal(s.vx, MAX_STIR);
  });
});

describe("bindStir", () => {
  // Press, move and release on the canvas stirs the tank once per move, and stops after release.
  it("stirs while the pointer is down", () => {
    const canvas = fakeElement({
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 300, height: 200 }),
      setPointerCapture() {},
    });
    const stirs = [];
    bindStir(canvas, () => ({ stir: (...a) => stirs.push(a) }));
    canvas.fire("pointermove", { clientX: 10, clientY: 10, timeStamp: 0 });
    canvas.fire("pointerdown", { clientX: 150, clientY: 100, timeStamp: 1000, pointerId: 1 });
    canvas.fire("pointermove", { clientX: 180, clientY: 100, timeStamp: 1100 });
    canvas.fire("pointerup", {});
    canvas.fire("pointermove", { clientX: 200, clientY: 100, timeStamp: 1200 });
    assert.equal(stirs.length, 1);
    const [fx, fy, vx, vy, dye] = stirs[0];
    assert.equal(fx, 0.6);
    assert.equal(fy, 0.5);
    assert.ok(Math.abs(vx - 1) < 1e-12);
    assert.equal(vy, 0);
    assert.ok(dye > 0);
  });
});
