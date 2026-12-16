import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { showStatus, syncControls, wireControls } from "./controls.js";
import { stateForScene } from "./state.js";

function makeEl(extra = {}) {
  const listeners = {};
  const attrs = {};
  return {
    textContent: "",
    className: "",
    hidden: false,
    checked: false,
    value: "",
    dataset: {},
    ...extra,
    setAttribute(k, v) {
      attrs[k] = v;
    },
    getAttribute(k) {
      return attrs[k];
    },
    addEventListener(type, fn) {
      listeners[type] = fn;
    },
    emit(type, evt = {}) {
      listeners[type]?.(evt);
    },
  };
}

function makeFakeDom() {
  const ids = [
    "status-msg",
    "scene-title",
    "scene-blurb",
    "play-btn",
    "pulse-btn",
    "meadow-canvas",
    "reset-btn",
    "torch-toggle",
    "occluder-toggle",
    "eye-level-toggle",
    "night-select",
    "meadow-caption",
    "radius-slider",
    "radius-val",
    "epsilon-slider",
    "epsilon-val",
    "adapt-slider",
    "adapt-val",
    "torch-period-slider",
    "torch-period-val",
  ];
  const els = Object.fromEntries(ids.map((id) => [id, makeEl()]));
  const tabs = ["dusk", "waves", "torch"].map((scene) => makeEl({ dataset: { scene } }));
  const doc = {
    activeElement: null,
    getElementById: (id) => els[id],
    querySelectorAll: () => tabs,
  };
  const win = makeEl();
  return { doc, win, els, tabs };
}

describe("firefliesControls", () => {
  // Toggles status banner visibility and error class styling.
  it("shows hides and styles status banner messages", () => {
    const { doc, els } = makeFakeDom();
    showStatus(doc, "Loading...");
    assert.equal(els["status-msg"].hidden, false);
    assert.equal(els["status-msg"].textContent, "Loading...");
    assert.equal(els["status-msg"].className, "");

    showStatus(doc, "Boom", true);
    assert.equal(els["status-msg"].className, "error");

    showStatus(doc, "");
    assert.equal(els["status-msg"].hidden, true);
  });

  // Synchronises tab aria-selected states, slider values, and formatted read-back spans.
  it("syncs dom controls and labels from demo state", () => {
    const { doc, els, tabs } = makeFakeDom();
    const waves = { ...stateForScene("waves"), play: false };
    syncControls(doc, waves);
    assert.equal(tabs[0].getAttribute("aria-selected"), "false");
    assert.equal(tabs[1].getAttribute("aria-selected"), "true");
    assert.equal(els["play-btn"].textContent, "Play");
    assert.equal(els["radius-val"].textContent, "9 m");
    assert.equal(els["epsilon-val"].textContent, "0.015");

    const dusk = stateForScene("dusk");
    syncControls(doc, dusk);
    assert.equal(els["radius-val"].textContent, "All");
    assert.equal(els["play-btn"].textContent, "Pause");
  });

  // Wires clicks, sliders, toggles, spacebar shortcut, and hashchange to callbacks.
  it("routes dom control events and spacebar shortcut to callbacks", () => {
    const { doc, win, els, tabs } = makeFakeDom();
    let state = stateForScene("dusk");
    let torches = 0;
    let resets = 0;
    let hashes = 0;
    wireControls(doc, win, {
      onSelectScene: (s) => {
        state = stateForScene(s);
      },
      onTogglePlay: () => {
        state.play = !state.play;
      },
      onManualTorch: () => {
        torches += 1;
      },
      onReset: () => {
        resets += 1;
      },
      onParamChange: (k, v) => {
        state[k] = v;
      },
      onHashChange: () => {
        hashes += 1;
      },
    });

    tabs[2].emit("click");
    assert.equal(state.scene, "torch");

    els["play-btn"].emit("click");
    assert.equal(state.play, false);

    els["pulse-btn"].emit("click");
    els["meadow-canvas"].emit("click");
    assert.equal(torches, 2);

    els["reset-btn"].emit("click");
    assert.equal(resets, 1);

    els["torch-toggle"].emit("change", { target: { checked: false } });
    els["occluder-toggle"].emit("change", { target: { checked: true } });
    els["eye-level-toggle"].emit("change", { target: { checked: false } });
    els["night-select"].emit("change", { target: { value: "new" } });
    els["radius-slider"].emit("input", { target: { value: "14" } });
    els["epsilon-slider"].emit("input", { target: { value: "0.02" } });
    els["adapt-slider"].emit("input", { target: { value: "0.1" } });
    els["torch-period-slider"].emit("input", { target: { value: "1.1" } });
    assert.equal(state.torch, false);
    assert.equal(state.occluder, true);
    assert.equal(state.eyeLevel, false);
    assert.equal(state.night, "new");
    assert.equal(state.radius, 14);
    assert.equal(state.epsilon, 0.02);
    assert.equal(state.adapt, 0.1);
    assert.equal(state.torchPeriod, 1.1);

    let prevented = false;
    win.emit("keydown", { code: "Space", preventDefault: () => (prevented = true) });
    win.emit("hashchange");

    assert.equal(prevented, true);
    assert.equal(torches, 3);
    assert.equal(hashes, 1);
  });
});
