import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { bindControls, pressedSkies, syncControls } from "./controls.js";

const SKIES = ["sunny", "overcast", "dusk", "moonlight"];

describe("pressedSkies", () => {
  // Exactly one sky button reads as pressed: the current one.
  it("presses the current sky only", () => {
    assert.deepEqual(pressedSkies({ sky: "dusk" }, SKIES), {
      sunny: false, overcast: false, dusk: true, moonlight: false,
    });
  });
});

/** A fake page with the panel's buttons and sliders. */
function fakeDoc() {
  const listeners = [];
  const el = (data) => ({
    dataset: data,
    attrs: {},
    value: "0",
    setAttribute(k, v) { this.attrs[k] = v; },
    addEventListener(type, fn) { listeners.push({ type, fn, el: this }); },
  });
  const all = {
    "[data-sky]": SKIES.map((sky) => el({ sky })),
    "[data-eyes]": ["fresh", "adjusted"].map((eyes) => el({ eyes })),
  };
  const ids = { hole: el({}), screen: el({}), best: el({}) };
  const doc = { querySelectorAll: (q) => all[q], getElementById: (id) => ids[id] ?? null };
  return { doc, all, ids, listeners };
}

describe("syncControls", () => {
  // The panel shows the state: the current sky and eyes pressed, the
  // hole slider at log₁₀ of the hole, the screen slider at its metres.
  it("makes the obscura panel match the state", () => {
    const { doc, all, ids } = fakeDoc();
    const state = { sky: "overcast", adjusted: true, holeMm: 10, screenM: 2.5 };
    syncControls(doc, state, pressedSkies(state, SKIES));
    assert.deepEqual(all["[data-sky]"].map((b) => b.attrs["aria-pressed"]), ["false", "true", "false", "false"]);
    assert.deepEqual(all["[data-eyes]"].map((b) => b.attrs["aria-pressed"]), ["false", "true"]);
    assert.equal(ids.hole.value, "1");
    assert.equal(ids.screen.value, "2.5");
  });
});

describe("bindControls", () => {
  // Every control asks for its own change: a sky, the eyes, a hole from
  // the logarithmic slider, a screen to the nearest 5 cm, and the best
  // hole (to three figures) from the button.
  it("asks for each obscura control's change", () => {
    const { doc, all, ids, listeners } = fakeDoc();
    const asked = [];
    bindControls(doc, (c) => asked.push(c), () => 2.4371);
    const fire = (el, type) => listeners.find((l) => l.el === el && l.type === type).fn();
    fire(all["[data-sky]"][3], "click");
    fire(all["[data-eyes]"][1], "click");
    fire(all["[data-eyes]"][0], "click");
    ids.hole.value = "1";
    fire(ids.hole, "input");
    ids.screen.value = "1.52";
    fire(ids.screen, "input");
    fire(ids.best, "click");
    assert.deepEqual(asked, [
      { sky: "moonlight" }, { adjusted: true }, { adjusted: false }, { holeMm: 10 }, { screenM: 1.5 }, { holeMm: 2.44 },
    ]);
  });
});
