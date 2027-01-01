import { describe, it, beforeEach } from "node:test";
import assert from "node:assert/strict";

import { WavesError } from "../../../js/engines/waves.js";
import { RangeControl } from "./range-control.js";
import { RadioGroup } from "./radio-group.js";
import { CflError } from "./cfl-error.js";
import { Tabs } from "./tabs.js";
import {
  STRING_PRESETS,
  StringPanel,
  normalizeStringPreset,
  partialOffsetCents,
} from "./string-panel.js";
import { PipePanel } from "./pipe-panel.js";
import { TankPanel } from "./tank-panel.js";
import { showStartError } from "./start-error.js";
import { TANK_PRESET_COPY, normalizePreset, normalizeStrike } from "../tank-presets.js";

/** One fake element: just the properties and methods the components touch. */
function fakeElement(extra = {}) {
  const classes = new Set();
  const attrs = {};
  return {
    value: "",
    textContent: "",
    hidden: false,
    checked: false,
    dataset: {},
    attrs,
    classList: { add: (c) => classes.add(c), remove: (c) => classes.delete(c), contains: (c) => classes.has(c) },
    setAttribute: (k, v) => { attrs[k] = v; },
    ...extra,
  };
}

/** A fake document holding the demo page's ids, tab buttons, sections and pipe radios. */
function fakeDocument() {
  const ids = {};
  const byId = (id) => (ids[id] ??= fakeElement());
  const tabs = ["string", "pipe", "tank"].map((view) => fakeElement({ dataset: { view } }));
  const sections = ["string", "pipe", "tank"].map((view) => fakeElement({ dataset: { view } }));
  const radios = ["open", "closed"].map((value) => fakeElement({ value }));
  const stringRadios = ["guitar", "piano"].map((value) => fakeElement({ value }));
  const tankRadios = ["slits", "drum", "rect"].map((value) => fakeElement({ value }));
  const strikeRadios = ["off-centre", "centre"].map((value) => fakeElement({ value }));
  const prepended = [];
  return {
    ids,
    tabs,
    sections,
    radios,
    stringRadios,
    tankRadios,
    strikeRadios,
    prepended,
    getElementById: byId,
    querySelectorAll(selector) {
      if (selector === ".tabs button") return tabs;
      if (selector === "section[data-view]") return sections;
      if (selector === 'input[name="pipe"]') return radios;
      if (selector === 'input[name="string-preset"]') return stringRadios;
      if (selector === 'input[name="tank-preset"]') return tankRadios;
      if (selector === 'input[name="drum-strike"]') return strikeRadios;
      return [];
    },
    createElement: () => fakeElement(),
    body: { prepend: (el) => prepended.push(el) },
  };
}

/** A fake engine that records what each panel asks of it. */
function fakeWaves() {
  const log = [];
  const instrument = (kind, spec) => ({
    excite: (...a) => log.push([kind, "excite", ...a]),
    record: (seconds) => { log.push([kind, "record", seconds]); return new Float32Array(4); },
    drawSpectrum: (canvas, f, bins) => log.push([kind, "spectrum", f, bins]),
    drawShape: () => log.push([kind, "shape"]),
    advance: (n) => log.push([kind, "advance", n]),
    resonance: (n) => {
      if (kind === "string" && spec.stiffness > 0) return n === 1 ? 261.68 : 2666.63;
      return spec.closed ? 140 * (2 * n - 1) : 280 * n;
    },
    measuredFundamental: () => {
      if (kind === "string" && spec.stiffness > 0) return 261.6808;
      return spec.closed ? 140.02 : 280.04;
    },
    measuredPartial: (n) => {
      if (kind === "string" && spec.stiffness > 0 && n === 10) return 2666.6313;
      return n * 280.04;
    },
    free: () => log.push([kind, "free"]),
  });
  return {
    log,
    string: (spec) => { log.push(["string", "new", spec]); return instrument("string", spec); },
    pipe: (spec) => { log.push(["pipe", "new", spec.closed, spec.length]); return instrument("pipe", spec); },
    doubleSlit({ separation, courant }) {
      if (courant > 0.866) throw new WavesError(`time step too large: ${courant.toFixed(3)} cells per step`);
      let measured = NaN;
      return {
        predictedSpacing: () => (0.04 * 0.9) / separation,
        measuredSpacing: () => measured,
        advance: (n) => { log.push(["tank", "advance", n]); measured = 0.181; },
        draw: () => log.push(["tank", "draw"]),
        free: () => log.push(["tank", "free"]),
      };
    },
    drum({ radius, strikeOffset, courant }) {
      log.push(["drum", "new", radius, strikeOffset, courant]);
      if (courant > 0.866) throw new WavesError(`time step too large: ${courant.toFixed(3)} cells per step`);
      let measured = NaN;
      return {
        predictedOvertoneRatio: () => 1.59334,
        measuredOvertoneRatio: () => measured,
        advance: (n) => { log.push(["drum", "advance", n]); measured = strikeOffset > 0 ? 1.593 : NaN; },
        draw: () => log.push(["drum", "draw"]),
        free: () => log.push(["drum", "free"]),
      };
    },
    closedRect({ width, height, courant }) {
      log.push(["rect", "new", width, height, courant]);
      if (courant > 0.866) throw new WavesError(`time step too large: ${courant.toFixed(3)} cells per step`);
      let measured = NaN;
      return {
        predictedOvertoneRatio: () => 1.4733,
        measuredOvertoneRatio: () => measured,
        advance: (n) => { log.push(["rect", "advance", n]); measured = 1.473; },
        draw: () => log.push(["rect", "draw"]),
        free: () => log.push(["rect", "free"]),
      };
    },
  };
}

let doc;
beforeEach(() => {
  doc = fakeDocument();
  globalThis.document = doc;
});

describe("RangeControl", () => {
  // The slider starts at the given value with its readout formatted beside it.
  it("shows its starting value", () => {
    new RangeControl("slit-d", 0.2, (v) => `${v.toFixed(2)} m`, () => {});
    assert.equal(doc.ids["slit-d"].value, 0.2);
    assert.equal(doc.ids["slit-d-out"].textContent, "0.20 m");
  });

  // Moving the slider updates the readout and reports the new number.
  it("reports and shows each new value", () => {
    const seen = [];
    new RangeControl("courant", 0.6, (v) => v.toFixed(2), (v) => seen.push(v));
    doc.ids.courant.oninput({ target: { value: "0.95" } });
    assert.deepEqual(seen, [0.95]);
    assert.equal(doc.ids["courant-out"].textContent, "0.95");
  });
});

describe("CflError", () => {
  // Showing the box writes the engine's explanation and makes it visible;
  // hiding it removes the visible class again.
  it("shows the engine's message and hides again", () => {
    const box = new CflError("cfl-error", "cfl-message");
    box.show("time step too large");
    assert.equal(doc.ids["cfl-message"].textContent, "time step too large");
    assert.ok(doc.ids["cfl-error"].classList.contains("visible"));
    box.hide();
    assert.ok(!doc.ids["cfl-error"].classList.contains("visible"));
  });
});

describe("Tabs", () => {
  // Only the chosen panel's section shows, and only its tab is selected.
  it("shows the starting view only", () => {
    new Tabs("pipe", () => {});
    assert.deepEqual(doc.sections.map((s) => s.hidden), [true, false, true]);
    assert.deepEqual(doc.tabs.map((t) => t.attrs["aria-selected"]), ["false", "true", "false"]);
  });

  // Clicking a tab switches the visible section and reports the choice.
  it("switches view on click", () => {
    const picked = [];
    new Tabs("string", (v) => picked.push(v));
    doc.tabs[2].onclick();
    assert.deepEqual(picked, ["tank"]);
    assert.deepEqual(doc.sections.map((s) => s.hidden), [true, true, false]);
  });
});

describe("StringPanel", () => {
  // A silent pluck fills the readouts from the engine but plays nothing.
  it("fills the readouts without sound on a silent pluck", () => {
    const heard = [];
    const panel = new StringPanel(fakeWaves(), { pluck: 0.2 }, { listen: (s) => heard.push(s), saved: () => {} });
    panel.pluck(false);
    assert.equal(doc.ids["string-predicted"].textContent, "280.0 Hz");
    assert.equal(doc.ids["pluck-pos-out"].textContent, "20%");
    assert.equal(heard.length, 0);
  });

  // The Pluck button records 2.5 s of sound and hands it to the speaker.
  it("plays the recording when the button is pressed", () => {
    const heard = [];
    const waves = fakeWaves();
    new StringPanel(waves, { pluck: 0.2 }, { listen: (s) => heard.push(s), saved: () => {} });
    doc.ids.pluck.onclick();
    assert.equal(heard.length, 1);
    assert.ok(waves.log.some((e) => e[1] === "record" && e[2] === 2.5));
  });

  // Moving the pluck point saves it in the state and re-plucks there.
  it("re-plucks where the slider says", () => {
    const state = { pluck: 0.2 };
    let saves = 0;
    const waves = fakeWaves();
    new StringPanel(waves, state, { listen: () => {}, saved: () => saves++ });
    doc.ids["pluck-pos"].oninput({ target: { value: "0.5" } });
    assert.equal(state.pluck, 0.5);
    assert.equal(saves, 1);
    assert.ok(waves.log.some((e) => e[1] === "excite" && e[2] === 0.5));
  });

  // Selecting the piano preset builds the stiff steel C4 wire and displays its +32.7 cents 10th-partial stretch.
  it("switches to the piano C4 preset with steel stiffness and cents readout", () => {
    const state = { string: "guitar", pluck: 0.2 };
    let saves = 0;
    const waves = fakeWaves();
    const panel = new StringPanel(waves, state, { listen: () => {}, saved: () => saves++ });
    panel.pluck(false);
    assert.equal(doc.ids["string-inharmonicity"].textContent, "0.0 cents");

    doc.stringRadios[1].onchange();
    assert.equal(state.string, "piano");
    assert.equal(state.pluck, STRING_PRESETS.piano.defaultPluck);
    assert.equal(saves, 1);
    assert.equal(doc.ids["string-heading"].textContent, STRING_PRESETS.piano.heading);
    assert.equal(doc.ids["string-predicted"].textContent, "261.7 Hz");
    assert.equal(doc.ids["string-inharmonicity"].textContent, "+32.7 cents");
    assert.ok(
      waves.log.some(
        (e) => e[0] === "string" && e[1] === "new" && e[2].stiffness === 1.261886,
      ),
    );
  });

  // String preset normalization and partial cents helper guard invalid inputs cleanly.
  it("normalizes string preset keys and computes partial offset in cents", () => {
    assert.equal(normalizeStringPreset("piano"), "piano");
    assert.equal(normalizeStringPreset("guitar"), "guitar");
    assert.equal(normalizeStringPreset("harp"), "guitar");
    const stretch = partialOffsetCents(261.6808, 2666.6313, 10);
    assert.ok(Math.abs(stretch - 32.65) < 0.01);
    assert.ok(Number.isNaN(partialOffsetCents(261.68, NaN, 10)));
    assert.ok(Number.isNaN(partialOffsetCents(0, 2666.63, 10)));
    assert.ok(Number.isNaN(partialOffsetCents(261.68, 2666.63, 0)));
  });
});

describe("PipePanel", () => {
  // Choosing the stopped pipe rebuilds it closed and shows the odd series.
  it("switches to a stopped pipe with odd harmonics", () => {
    const state = { pipe: "open", pipeLength: 0.6 };
    const waves = fakeWaves();
    new PipePanel(waves, state, { listen: () => {}, saved: () => {} });
    assert.equal(doc.radios[0].checked, true);
    doc.radios[1].onchange();
    assert.equal(state.pipe, "closed");
    assert.equal(doc.ids["pipe-series"].textContent, "140, 420, 700, 980, … Hz");
    assert.equal(doc.ids["pipe-measured"].textContent, "140.0 Hz");
    assert.ok(waves.log.some((e) => e[0] === "pipe" && e[1] === "new" && e[2] === true));
  });

  // The length slider writes the length to the centimetre and rebuilds.
  it("rebuilds at a new length", () => {
    const state = { pipe: "open", pipeLength: 0.6 };
    const waves = fakeWaves();
    new PipePanel(waves, state, { listen: () => {}, saved: () => {} });
    doc.ids["pipe-length"].oninput({ target: { value: "1.2" } });
    assert.equal(doc.ids["pipe-length-out"].textContent, "1.20 m");
    assert.ok(waves.log.some((e) => e[1] === "new" && e[3] === 1.2));
  });
});

describe("TankPanel", () => {
  // A stable tank shows Young's prediction and waits for the waves, then
  // reports the measured spacing once the engine has one.
  it("predicts, waits, then measures", () => {
    const panel = new TankPanel(fakeWaves(), { d: 0.2, courant: 0.6 }, { saved: () => {} });
    panel.build();
    assert.equal(doc.ids["tank-predicted"].textContent, "0.180 m");
    assert.equal(doc.ids["tank-measured"].textContent, "waves on their way…");
    panel.tick();
    assert.equal(doc.ids["tank-measured"].textContent, "0.181 m");
  });

  // A refused time step hides the water and shows the CFL box with the
  // engine's reason; ticking then does nothing.
  it("shows the CFL box for an unstable step", () => {
    const panel = new TankPanel(fakeWaves(), { d: 0.2, courant: 1 }, { saved: () => {} });
    panel.build();
    assert.equal(doc.ids.tank.hidden, true);
    assert.ok(doc.ids["cfl-error"].classList.contains("visible"));
    assert.match(doc.ids["cfl-message"].textContent, /1\.000 cells per step/);
    assert.equal(doc.ids["tank-predicted"].textContent, "–");
    panel.tick();
  });

  // Bringing the time step back under the limit restores the water.
  it("recovers when the step is made stable again", () => {
    const state = { d: 0.2, courant: 1 };
    const panel = new TankPanel(fakeWaves(), state, { saved: () => {} });
    panel.build();
    doc.ids.courant.oninput({ target: { value: "0.6" } });
    assert.equal(state.courant, 0.6);
    assert.equal(doc.ids.tank.hidden, false);
    assert.ok(!doc.ids["cfl-error"].classList.contains("visible"));
  });

  // Switching to the drum preset shows Bessel ratio 1.593 and supports centre vs off-centre strikes.
  it("switches between drum off-centre, drum centre, and rectangular presets", () => {
    const state = { tank: "drum", strike: "off-centre", d: 0.2, courant: 0.6 };
    const waves = fakeWaves();
    const panel = new TankPanel(waves, state, { saved: () => {} });
    panel.build();
    assert.equal(doc.ids["tank-heading"].textContent, TANK_PRESET_COPY.drum.heading);
    assert.equal(doc.ids["tank-predicted"].textContent, "1.593");
    assert.equal(doc.ids["tank-measured"].textContent, "measuring…");
    assert.equal(doc.ids["slit-d-control"].hidden, true);
    assert.equal(doc.ids["drum-strike-controls"].hidden, false);
    panel.tick();
    assert.equal(doc.ids["tank-measured"].textContent, "1.593");

    // Centre strike reports axisymmetric-only and passes strikeOffset 0.
    doc.strikeRadios[1].onchange();
    assert.equal(state.strike, "centre");
    assert.equal(doc.ids["tank-measured"].textContent, "axisymmetric only (no f11)");
    assert.ok(waves.log.some((e) => e[0] === "drum" && e[1] === "new" && e[3] === 0));

    // Rectangular closed tank switches to f21/f11 = 1.473.
    doc.tankRadios[2].onchange();
    assert.equal(state.tank, "rect");
    assert.equal(doc.ids["tank-predicted"].textContent, "1.473");
    panel.tick();
    assert.equal(doc.ids["tank-measured"].textContent, "1.473");

    // Strike-again button rebuilds the current resonant tank.
    const before = waves.log.filter((e) => e[0] === "rect" && e[1] === "new").length;
    doc.ids["drum-strike-btn"].onclick();
    assert.equal(waves.log.filter((e) => e[0] === "rect" && e[1] === "new").length, before + 1);
  });
});

describe("RadioGroup", () => {
  // Selects the matching radio button initially and reports changes on click.
  it("checks the initial option and forwards changes", () => {
    let lastPicked = null;
    const group = new RadioGroup("tank-preset", "drum", (v) => { lastPicked = v; });
    assert.equal(group.inputs.length, 3);
    assert.deepEqual(group.inputs.map((r) => r.checked), [false, true, false]);
    group.inputs[2].onchange();
    assert.equal(lastPicked, group.inputs[2].value);
  });
});

describe("tank-presets", () => {
  // Normalizes preset and strike keys, falling back to safe defaults for unknown values.
  it("normalizes tank preset and drum strike keys", () => {
    assert.equal(normalizePreset("drum"), "drum");
    assert.equal(normalizePreset("rect"), "rect");
    assert.equal(normalizePreset("slits"), "slits");
    assert.equal(normalizePreset("unknown"), "slits");
    assert.equal(normalizeStrike("centre"), "centre");
    assert.equal(normalizeStrike("off-centre"), "off-centre");
    assert.equal(normalizeStrike("rim"), "off-centre");
  });
});

describe("showStartError", () => {
  // If the engine cannot load, a banner saying why goes at the top of the page.
  it("puts a banner at the top of the page", (t) => {
    t.mock.method(console, "error", () => {});
    showStartError(new Error("404"));
    assert.equal(doc.prepended.length, 1);
    assert.equal(doc.prepended[0].textContent, "The demo could not start: 404");
    assert.equal(doc.prepended[0].attrs.role, "alert");
  });
});
