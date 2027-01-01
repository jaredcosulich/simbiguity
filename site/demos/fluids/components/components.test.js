import { describe, it, beforeEach } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { Tabs } from "./tabs.js";
import { SceneCopy } from "./scene-copy.js";
import { Controls } from "./controls.js";
import { ReadoutsPanel } from "./readouts-panel.js";
import { MAX_STIR, bindStir, clamp, stirFromDrag } from "./stir-input.js";
import { PEBBLE_SPOTS, bindPebbles, fractionAcross, pebbleSpot } from "./pebble-input.js";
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
  const only = [fakeElement({ dataset: { only: "tank" } }), fakeElement({ dataset: { only: "fill drain" } })];
  const tankPresetEls = [
    fakeElement({ dataset: { only: "tank", tankPreset: "stir" } }),
    fakeElement({ dataset: { only: "tank", tankPreset: "cylinder" } }),
  ];
  return {
    ids,
    tabs,
    only,
    tankPresetEls,
    getElementById: (id) => (id.startsWith("missing") ? null : (ids[id] ??= fakeElement())),
    querySelectorAll(selector) {
      if (selector === ".tabs button") return tabs;
      if (selector === "[data-only]") return only;
      if (selector === "[data-tank-preset]") return tankPresetEls;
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

  // A readout shared by the basin and the leaking tank shows on both, and on neither of the others.
  it("shows extras that belong to several views", () => {
    const copy = new SceneCopy();
    copy.show("drain");
    assert.equal(doc.only[1].hidden, false);
    assert.equal(doc.only[0].hidden, true);
    copy.show("ripple");
    assert.equal(doc.only[1].hidden, true);
  });

  // The liquid views rename the level readout and switch caption/litres note between 3D surface and 2D slice modes.
  it("names the level readout and switches caption between 3D and 2D modes", () => {
    const copy = new SceneCopy();
    copy.show("drain");
    assert.equal(doc.ids["level-label"].textContent, COPY.drain.level);
    assert.equal(doc.ids.caption.textContent, COPY.drain.caption);
    assert.equal(doc.ids["litres-why"].textContent, "Total water in the 3D tank.");
    copy.show("fill", { slice2d: true });
    assert.equal(doc.ids["level-label"].textContent, COPY.fill.level);
    assert.equal(doc.ids.caption.textContent, COPY.fill.caption2d);
    assert.equal(doc.ids["litres-why"].textContent, "In a slice of tank 1 cm deep.");
  });

  // Switches title, blurb, caption and preset-only controls when the 2D tank uses the Cylinder wake preset.
  it("switches copy and preset visibility for the Cylinder wake preset", () => {
    const copy = new SceneCopy();
    copy.show("tank", { tankPreset: "cylinder" });
    assert.equal(doc.ids.title.textContent, COPY.tank.cylinderTitle);
    assert.equal(doc.ids.blurb.textContent, COPY.tank.cylinderBlurb);
    assert.equal(doc.ids.caption.textContent, COPY.tank.cylinderCaption);
    assert.equal(doc.tankPresetEls[0].hidden, true);
    assert.equal(doc.tankPresetEls[1].hidden, false);

    copy.show("tank", { tankPreset: "stir" });
    assert.equal(doc.ids.title.textContent, COPY.tank.title);
    assert.equal(doc.tankPresetEls[0].hidden, false);
    assert.equal(doc.tankPresetEls[1].hidden, true);
  });
});

describe("COPY", () => {
  // Every liquid view has a title, an explanation, a caption and a name for its level readout.
  it("has words for every liquid view", () => {
    for (const view of ["fill", "drain", "ripple"]) {
      for (const key of ["title", "blurb", "caption", "level"]) assert.ok(COPY[view][key], `${view}.${key}`);
    }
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

  // Resolution, solver, 3D/2D slice toggle and narrow-band debug controls forward changes and update button labels.
  it("handles resolution, solver, slice toggle and narrow-band debug controls", () => {
    const log = [];
    const c = new Controls({
      restart() {},
      swirl() {},
      onResolution: (v) => log.push(["res", v]),
      onSolver: (v) => log.push(["solver", v]),
      onToggleSlice: (v) => log.push(["slice", v]),
      onDebugBand: (v) => log.push(["debug", v]),
    });
    doc.ids.resolution.value = "64";
    doc.ids.resolution.fire("change");
    doc.ids.solver.value = "mic0";
    doc.ids.solver.fire("change");
    doc.ids["toggle-slice"].fire("click");
    assert.equal(c.slice2d, true);
    assert.equal(doc.ids["toggle-slice"].textContent, "3D surface");
    doc.ids["toggle-slice"].fire("click");
    assert.equal(c.slice2d, false);
    assert.equal(doc.ids["toggle-slice"].textContent, "2D cross-section");
    doc.ids["debug-band"].fire("click");
    assert.equal(c.debugBand, true);
    assert.equal(doc.ids["debug-band"].textContent, "Hide narrow band");
    doc.ids["debug-band"].fire("click");
    assert.equal(c.debugBand, false);
    assert.equal(doc.ids["debug-band"].textContent, "Show narrow band");
    assert.equal(
      log.map(([k, v]) => `${k}=${v}`).join(","),
      "res=64,solver=mic0,slice=true,slice=false,debug=true,debug=false",
    );
  });

  // Tank preset selector and Re slider forward changes and sync readout values cleanly.
  it("forwards Cylinder wake preset and Reynolds slider controls", () => {
    const log = [];
    const c = new Controls({
      restart() {},
      swirl() {},
      onTankPreset: (p) => log.push(["preset", p]),
      onReynolds: (re) => log.push(["re", re]),
    });
    c.setTankPreset("cylinder", 120);
    assert.equal(doc.ids["tank-preset"].value, "cylinder");
    assert.equal(doc.ids.reynolds.value, "120");
    assert.equal(doc.ids["reynolds-value"].textContent, "120");

    doc.ids["tank-preset"].value = "cylinder";
    doc.ids["tank-preset"].fire("change");
    doc.ids.reynolds.value = "150";
    doc.ids.reynolds.fire("input");
    assert.equal(doc.ids["reynolds-value"].textContent, "150");
    assert.equal(log.map(([k, v]) => `${k}=${v}`).join(","), "preset=cylinder,re=150");
  });

  // Pins that the fluids demo page lists the Cylinder wake preset, Re 40 to 150 slider, and Strouhal readouts.
  it("lists the Cylinder wake preset and Strouhal readouts on the fluids demo page", () => {
    const htmlPath = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "index.html");
    const html = readFileSync(htmlPath, "utf8");
    assert.match(html, /<select id="tank-preset">[\s\S]*<option value="cylinder">Cylinder wake<\/option>/);
    assert.match(html, /<input id="reynolds" type="range" min="40" max="150"/);
    assert.match(html, /id="r-strouhal"/);
    assert.match(html, /id="r-williamson"/);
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

describe("pebbleSpot", () => {
  // The button's pebbles land at the four fixed spots in turn, then start again: the same presses give the same ripples.
  it("cycles through the fixed spots", () => {
    assert.deepEqual([0, 1, 2, 3, 4, 5].map(pebbleSpot), [0.3, 0.7, 0.45, 0.6, 0.3, 0.7]);
    assert.equal(PEBBLE_SPOTS.length, 4);
  });

  // Every spot is inside the pond, away from its walls.
  it("keeps every spot inside the pond", () => {
    for (const s of PEBBLE_SPOTS) assert.ok(s > 0 && s < 1);
  });
});

describe("fractionAcross", () => {
  // A click a quarter of the way across a 400-pixel picture that starts 100 pixels in is at 0.25.
  it("measures from the picture's left edge", () => {
    assert.equal(fractionAcross(200, { left: 100, width: 400 }), 0.25);
    assert.equal(fractionAcross(100, { left: 100, width: 400 }), 0);
  });

  // A picture with no width (hidden, mid-layout) gives the middle rather than dividing by zero.
  it("falls back to the middle for an empty box", () => {
    assert.equal(fractionAcross(50, { left: 0, width: 0 }), 0.5);
  });
});

describe("bindPebbles", () => {
  function setup(pond) {
    const canvas = fakeElement({ getBoundingClientRect: () => ({ left: 0, top: 0, width: 400, height: 200 }) });
    const button = fakeElement();
    const drops = [];
    bindPebbles(canvas, button, () => pond.on, () => ({ drop: (fx) => drops.push(fx) }));
    return { canvas, button, drops };
  }

  // On the pond, pressing the water drops a pebble where the pointer is.
  it("drops a pebble where the pond is pressed", () => {
    const { canvas, drops } = setup({ on: true });
    canvas.fire("pointerdown", { clientX: 300 });
    assert.deepEqual(drops, [0.75]);
  });

  // On every other view a press on the picture drops nothing (it stirs the tank instead).
  it("ignores presses away from the pond", () => {
    const { canvas, drops } = setup({ on: false });
    canvas.fire("pointerdown", { clientX: 300 });
    assert.deepEqual(drops, []);
  });

  // The button drops at the next fixed spot each time it is clicked.
  it("drops the button's pebbles at the fixed spots in turn", () => {
    const { button, drops } = setup({ on: true });
    button.fire("click");
    button.fire("click");
    assert.deepEqual(drops, [0.3, 0.7]);
  });
});
