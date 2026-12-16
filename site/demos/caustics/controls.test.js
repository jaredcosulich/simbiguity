import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  basinCaptionFor,
  bindControlEvents,
  mergeHashState,
  presetRippleSources,
  resolvePokeTransition,
  syncControlsDom,
} from "./controls.js";
import { createInitialState } from "./state.js";

describe("basinCaptionFor", () => {
  // Verifies basin caption switches cleanly between sunlit ceramic pool and pebble creek copy
  test("returns pool and creek descriptions", () => {
    assert.ok(basinCaptionFor("pool").includes("ceramic pool"));
    assert.ok(basinCaptionFor("creek").includes("pebble creek"));
    assert.ok(basinCaptionFor("other").includes("ceramic pool"));
  });
});

describe("presetRippleSources", () => {
  // Verifies six interior wave sources stay inside the pool span with positive frequency and amplitude
  test("builds six interior wave sources scaled to pool span", () => {
    const sources = presetRippleSources(2.0);
    assert.equal(sources.length, 6);
    for (const [x, y, freq, amp] of sources) {
      assert.ok(x > 0 && x < 2.0);
      assert.ok(y > 0 && y < 2.0);
      assert.ok(freq > 0);
      assert.ok(amp > 0);
    }
  });
});

describe("resolvePokeTransition", () => {
  // Verifies poking a static lens or still pool switches to playing drop mode while ripples stay intact
  test("activates dynamic drop mode on static presets and preserves dynamic presets", () => {
    const still = { ...createInitialState(), preset: "still", playing: false };
    const afterStill = resolvePokeTransition(still);
    assert.equal(afterStill.preset, "drop");
    assert.equal(afterStill.playing, true);

    const lens = { ...createInitialState(), preset: "lens", playing: false };
    assert.equal(resolvePokeTransition(lens).preset, "drop");

    const ripples = createInitialState();
    assert.equal(resolvePokeTransition(ripples), ripples);
  });
});

describe("mergeHashState", () => {
  // Verifies URL hash parameters merge into demo state while returning parsed init overrides
  test("merges basin, dispersion, camera, and preset hash fields", () => {
    const base = createInitialState();
    const { nextState, init } = mergeHashState(
      base,
      "#basin=creek&preset=drop&depth=0.65&sun=24&dispersion=2.4&mode=orbit&steps=34&play=0",
    );
    assert.equal(nextState.basin, "creek");
    assert.equal(nextState.depth, 0.65);
    assert.equal(nextState.sunAltDeg, 24);
    assert.equal(nextState.dispersion, 2.4);
    assert.equal(nextState.mode, "orbit");
    assert.equal(init.preset, "drop");
    assert.equal(init.steps, 34);
    assert.equal(init.play, false);
  });
});

function makeFakeControlsDom() {
  const makeBtn = (data) => ({
    dataset: data,
    attrs: {},
    setAttribute(k, v) { this.attrs[k] = v; },
    listeners: {},
    addEventListener(ev, fn) { this.listeners[ev] = fn; },
  });
  const makeInput = () => ({
    value: "",
    listeners: {},
    addEventListener(ev, fn) { this.listeners[ev] = fn; },
  });
  const activeClasses = new Set();
  return {
    sliderDepth: makeInput(),
    valDepth: { textContent: "" },
    sliderSun: makeInput(),
    valSun: { textContent: "" },
    sliderDispersion: makeInput(),
    valDispersion: { textContent: "" },
    sliderRadius: makeInput(),
    valRadius: { textContent: "" },
    rowRadius: { hidden: true },
    basinButtons: [makeBtn({ basin: "pool" }), makeBtn({ basin: "creek" })],
    presetButtons: [makeBtn({ preset: "ripples" }), makeBtn({ preset: "lens" })],
    modeButtons: [makeBtn({ mode: "poke" }), makeBtn({ mode: "orbit" })],
    viewCanvas: {
      classList: {
        toggle(cls, flag) {
          if (flag) activeClasses.add(cls);
          else activeClasses.delete(cls);
        },
        contains: (cls) => activeClasses.has(cls),
      },
    },
    basinCaption: { textContent: "" },
    modeHint: { textContent: "" },
    summaryBar: { textContent: "" },
    btnDrop: makeBtn({}),
    btnPlay: {
      textContent: "",
      disabled: false,
      listeners: {},
      addEventListener(e, f) { this.listeners[e] = f; },
    },
    btnReset: makeBtn({}),
  };
}

describe("syncControlsDom and bindControlEvents", () => {
  // Verifies DOM control sync holds Loading until first frame and updates aria-selected and labels
  test("syncs slider values, aria attributes, and Loading placeholder", () => {
    const dom = makeFakeControlsDom();

    const state = { ...createInitialState(), basin: "creek", mode: "orbit", dispersion: 2.5 };
    syncControlsDom(dom, state, false);
    assert.equal(dom.summaryBar.textContent, "Loading…");
    assert.equal(dom.basinButtons[1].attrs["aria-selected"], "true");
    assert.equal(dom.modeButtons[1].attrs["aria-selected"], "true");
    assert.equal(dom.viewCanvas.classList.contains("orbit-cursor"), true);

    syncControlsDom(dom, state, true);
    assert.ok(dom.summaryBar.textContent.includes("Gentle ripples"));

    const observed = { basin: null, depth: null, resets: 0 };
    bindControlEvents(dom, {
      onBasin: (v) => { observed.basin = v; },
      onMode: () => {},
      onPreset: () => {},
      onDepth: (v) => { observed.depth = v; },
      onSun: () => {},
      onDispersion: () => {},
      onRadius: () => {},
      onDrop: () => {},
      onTogglePlay: () => {},
      onResetView: () => { observed.resets += 1; },
    });
    dom.basinButtons[1].listeners.click();
    dom.sliderDepth.value = "1.40";
    dom.sliderDepth.listeners.input();
    dom.btnReset.listeners.click();
    assert.equal(observed.basin, "creek");
    assert.equal(observed.depth, 1.4);
    assert.equal(observed.resets, 1);
  });
});
