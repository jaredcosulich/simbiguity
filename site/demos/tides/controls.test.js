import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { defaultState } from "./state.js";
import { syncTabsAndControls, wireEvents } from "./controls.js";

function makeEl(extra = {}) {
  const attrs = {};
  const listeners = {};
  return {
    dataset: {},
    hidden: false,
    textContent: "",
    value: "",
    setAttribute(k, v) {
      attrs[k] = v;
    },
    getAttribute(k) {
      return attrs[k];
    },
    addEventListener(type, fn) {
      listeners[type] = fn;
    },
    trigger(type) {
      if (listeners[type]) listeners[type]();
    },
    ...extra,
  };
}

describe("syncTabsAndControls and wireEvents", () => {
  // Synchronizes tab selection, panel visibility, sliders, and play button state.
  it("syncs tabs panels sliders and play label", () => {
    const tabs = [
      makeEl({ dataset: { panel: "month" } }),
      makeEl({ dataset: { panel: "bulges" } }),
      makeEl({ dataset: { panel: "coasts" } }),
    ];
    const sections = [
      makeEl({ dataset: { panel: "month" } }),
      makeEl({ dataset: { panel: "bulges" } }),
      makeEl({ dataset: { panel: "coasts" } }),
    ];
    const playBtn = makeEl();
    const byIdMap = {
      "preset-summary": makeEl(),
      "station-select": makeEl(),
      "hour-slider": makeEl(),
      "hour-val": makeEl(),
      "lat-slider": makeEl(),
      "lat-val": makeEl(),
    };
    const root = {
      querySelectorAll(sel) {
        if (sel === '[role="tab"]') return tabs;
        if (sel === ".panel-section") return sections;
        if (sel === ".play-toggle") return [playBtn];
        return [];
      },
    };

    const st = { ...defaultState(), panel: "bulges", latitude: 65, hour: 36 };
    syncTabsAndControls(st, true, root, (id) => byIdMap[id]);

    assert.equal(tabs[1].getAttribute("aria-selected"), "true");
    assert.equal(tabs[0].getAttribute("aria-selected"), "false");
    assert.equal(sections[0].hidden, true);
    assert.equal(sections[1].hidden, false);
    assert.equal(byIdMap["lat-val"].textContent, "65° N");
    assert.equal(byIdMap["hour-val"].textContent, "Day 1, 12:00");
    assert.equal(playBtn.textContent, "Pause");
  });

  // Wires clicks and input events to state updates and play/pause callbacks.
  it("dispatches tab preset slider and play callbacks cleanly", () => {
    let state = defaultState();
    let playing = false;
    let renders = 0;

    const tabBulges = makeEl({ dataset: { panel: "bulges" } });
    const presetNeap = makeEl({ dataset: { preset: "neap-quarter" } });
    const playBtn = makeEl();
    const hourSlider = makeEl({ value: "300" });
    const latSlider = makeEl({ value: "70" });
    const stationSel = makeEl({ value: "pensacola" });
    const byIdMap = {
      "hour-slider": hourSlider,
      "lat-slider": latSlider,
      "station-select": stationSel,
    };
    const root = {
      querySelectorAll(sel) {
        if (sel === '[role="tab"]') return [tabBulges];
        if (sel === "[data-preset]") return [presetNeap];
        if (sel === ".play-toggle") return [playBtn];
        return [];
      },
    };

    wireEvents({
      getState: () => state,
      setState: (next) => {
        state = next;
      },
      isPlaying: () => playing,
      stopLive: () => {
        playing = false;
      },
      startLive: () => {
        playing = true;
      },
      renderStatic: () => {
        renders += 1;
      },
      onHashChange: () => {},
      root,
      byId: (id) => byIdMap[id],
      win: { addEventListener() {} },
    });

    tabBulges.trigger("click");
    assert.equal(state.panel, "bulges");

    presetNeap.trigger("click");
    assert.equal(state.preset, "neap-quarter");

    stationSel.trigger("change");
    assert.equal(state.station, "pensacola");

    hourSlider.trigger("input");
    assert.equal(state.hour, 300);

    latSlider.trigger("input");
    assert.equal(state.latitude, 70);

    playBtn.trigger("click");
    assert.equal(playing, true);
    playBtn.trigger("click");
    assert.equal(playing, false);
    assert.equal(renders, 5);
  });
});
