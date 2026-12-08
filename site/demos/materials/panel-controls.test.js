import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindPanelControls, syncPanelControls } from "./panel-controls.js";

/** Minimal fake DOM for testing panel-controls helpers in Node. */
function fakePanelDoc() {
  const mkButton = (dataset) => {
    const attrs = {};
    let click = null;
    return {
      dataset,
      attrs,
      setAttribute: (k, v) => { attrs[k] = v; },
      addEventListener: (ev, fn) => { if (ev === "click") click = fn; },
      click: () => click && click(),
    };
  };
  const distances = [mkButton({ distance: "1" }), mkButton({ distance: "2" })];
  const lights = [mkButton({ lights: "1" }), mkButton({ lights: "8" })];
  const scenes = [mkButton({ scene: "materials" }), mkButton({ scene: "glass" }), mkButton({ scene: "bottle" })];
  const ninthBtn = mkButton({});
  const classes = new Set();
  const verdict = {
    hidden: true,
    textContent: "",
    classList: { toggle: (c, on) => (on ? classes.add(c) : classes.delete(c)) },
    classes,
  };
  const byId = {
    "r-lights": { textContent: "" },
    "r-lumens": { textContent: "" },
    "r-candela": { textContent: "" },
    "r-distance": { textContent: "" },
    "r-lux": { textContent: "" },
    "r-ev": { textContent: "" },
    "ninth-verdict": verdict,
    ninth: ninthBtn,
  };
  const bySel = {
    "[data-distance]": distances,
    "[data-lights]": lights,
    "[data-scene]": scenes,
  };
  return {
    distances,
    lights,
    scenes,
    ninthBtn,
    verdict,
    byId,
    doc: {
      getElementById: (id) => byId[id],
      querySelectorAll: (sel) => bySel[sel] ?? [],
    },
  };
}

describe("syncPanelControls", () => {
  // Marks only the active glass scene button pressed and clears materials bulb buttons when viewing glass.
  it("sets aria pressed on active scene and clears bulb buttons outside materials scene", () => {
    const dom = fakePanelDoc();
    syncPanelControls(dom.doc, {
      readouts: { lights: 1, lumens: 800, candela: 63.66, lux: 63.66, ev100: 5 },
      state: { distance: 1, lights: 1, ninth: false },
      photoState: { scene: "glass" },
      checkLights: () => null,
    });
    assert.equal(dom.scenes[0].attrs["aria-pressed"], "false");
    assert.equal(dom.scenes[1].attrs["aria-pressed"], "true");
    assert.equal(dom.distances[0].attrs["aria-pressed"], "false");
    assert.equal(dom.lights[0].attrs["aria-pressed"], "false");
    assert.equal(dom.verdict.hidden, true);
  });

  // Displays the ninth-light decoder refusal banner with error styling when ninth is active.
  it("displays ninth light verdict when requested", () => {
    const dom = fakePanelDoc();
    syncPanelControls(dom.doc, {
      readouts: { lights: 1, lumens: 800, candela: 63.66, lux: 63.66, ev100: 5 },
      state: { distance: 1, lights: 1, ninth: true },
      photoState: { scene: "materials" },
      checkLights: () => "at most 8 lights",
    });
    assert.equal(dom.verdict.hidden, false);
    assert.match(dom.verdict.textContent, /at most 8 lights/);
    assert.equal(dom.verdict.classes.has("error"), true);
  });
});

describe("bindPanelControls", () => {
  // Dispatches distance, lights, scene preset, and ninth-light transitions through the go callback.
  it("dispatches button clicks through go callback", () => {
    const dom = fakePanelDoc();
    const calls = [];
    bindPanelControls(dom.doc, (next, nextPhoto) => calls.push([next, nextPhoto]));
    dom.distances[1].click();
    dom.lights[1].click();
    dom.scenes[1].click();
    dom.ninthBtn.click();
    assert.deepEqual(calls, [
      [{ distance: 2, lights: 1 }, { scene: "materials" }],
      [{ lights: 8 }, { scene: "materials" }],
      [{}, { scene: "glass" }],
      [{ ninth: true }, undefined],
    ]);
  });
});
