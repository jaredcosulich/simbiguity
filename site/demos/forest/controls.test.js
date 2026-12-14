import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  applyReadoutTexts,
  bindForestControls,
  computeFireRect,
  setElementText,
  syncControlsUi,
} from "./controls.js";

function makeMockElement(dataset = {}) {
  const attrs = {};
  const listeners = {};
  return {
    dataset,
    textContent: "",
    max: "",
    value: "0",
    hidden: false,
    attrs,
    listeners,
    setAttribute(k, v) { attrs[k] = v; },
    addEventListener(type, fn) { listeners[type] = fn; },
    getBoundingClientRect: () => ({ left: 10, top: 20, width: 720, height: 450 }),
  };
}

describe("computeFireRect", () => {
  // Computes a valid interior burned-cell rectangle for standard 10x10 and 7x7 grids.
  it("computes interior cell bounds for standard forest grids", () => {
    const r10 = computeFireRect(10, 10);
    assert.deepEqual(r10, { ix0: 2, iz0: 2, ix1: 5, iz1: 6 });

    const r7 = computeFireRect(7, 7);
    assert.equal(r7.ix0, 1);
    assert.equal(r7.iz0, 1);
    assert.ok(r7.ix1 >= r7.ix0 && r7.ix1 < 7);
    assert.ok(r7.iz1 >= r7.iz0 && r7.iz1 < 7);
  });

  // Clamps degenerate or zero grid sizes safely to valid 0-indexed bounds.
  it("clamps degenerate grid sizes to non negative single cell bounds", () => {
    const r = computeFireRect(0, -3);
    assert.deepEqual(r, { ix0: 0, iz0: 0, ix1: 0, iz1: 0 });
  });
});

describe("setElementText syncControlsUi and applyReadoutTexts", () => {
  // Updates text nodes, ARIA states, slider bounds, Yoda card visibility, and hover hint.
  it("syncs dom controls readouts and hover hint cleanly", () => {
    const byId = {
      "scene-title": makeMockElement(),
      "scene-blurb": makeMockElement(),
      "year-slider": makeMockElement(),
      "year-val": makeMockElement(),
      "play-toggle": makeMockElement(),
      "r-year": makeMockElement(),
      "r-stems": makeMockElement(),
      "r-ba": makeMockElement(),
      "r-pioneer": makeMockElement(),
      "r-tolerant": makeMockElement(),
      "r-light": makeMockElement(),
      "r-tallest": makeMockElement(),
      "r-mass": makeMockElement(),
      "r-fallen": makeMockElement(),
      "r-yoda": makeMockElement(),
      "r-felled": makeMockElement(),
      "scene-hint": makeMockElement(),
    };
    const presetBtns = [
      makeMockElement({ preset: "succession" }),
      makeMockElement({ preset: "plantation" }),
    ];
    const viewBtns = [
      makeMockElement({ view: "iso" }),
      makeMockElement({ view: "top" }),
    ];
    const yodaCard = makeMockElement();

    const origDoc = globalThis.document;
    globalThis.document = {
      getElementById: (id) => byId[id] || null,
      querySelectorAll: (sel) => (sel === "[data-preset]" ? presetBtns : viewBtns),
    };
    try {
      setElementText("r-year", "Year 0");
      assert.equal(byId["r-year"].textContent, "Year 0");
      setElementText("missing-id", "ignored");

      syncControlsUi({ preset: "plantation", year: 90, view: "top" }, true, yodaCard);
      assert.equal(presetBtns[1].attrs["aria-selected"], "true");
      assert.equal(viewBtns[1].attrs["aria-pressed"], "true");
      assert.equal(byId["year-slider"].max, "160");
      assert.equal(byId["year-val"].textContent, "90 yr");
      assert.equal(byId["play-toggle"].textContent, "Pause");
      assert.equal(yodaCard.hidden, false);

      applyReadoutTexts(
        {
          year: "Year 90",
          stems: "120",
          totalBa: "48.0 m²/ha",
          pioneerShare: "100%",
          tolerantShare: "0%",
          floorLight: "8% (LAI 4.80)",
          tallest: "25.0 m · 42 cm DBH",
          meanMass: "110.0 kg/tree",
          fallen: "60 logs",
          yoda: "-1.38 (theory −1.50)",
          lastFelled: "Click any tree on canvas to fell",
        },
        { id: 7, height: 25.0, dbh: 42.0, light: 0.9 },
      );
      assert.equal(byId["r-year"].textContent, "Year 90");
      assert.match(byId["scene-hint"].textContent, /#7/);
    } finally {
      globalThis.document = origDoc;
    }
  });
});

describe("bindForestControls", () => {
  // Routes preset, view, slider, button, canvas pointer, resize, and hashchange events to handlers.
  it("dispatches dom and canvas control events to callbacks", () => {
    const events = [];
    const slider = makeMockElement();
    slider.value = "120";
    const byId = {
      "year-slider": slider,
      "play-toggle": makeMockElement(),
      "step-10": makeMockElement(),
      "step-50": makeMockElement(),
      "reset-clearing": makeMockElement(),
      "trigger-storm": makeMockElement(),
      "trigger-fire": makeMockElement(),
      "inspect-tallest": makeMockElement(),
    };
    const presetBtn = makeMockElement({ preset: "storm-gap" });
    const viewBtn = makeMockElement({ view: "top" });
    const canvas = makeMockElement();
    let resizeCb = null;
    const winListeners = {};

    const origDoc = globalThis.document;
    const origWin = globalThis.window;
    const origRo = globalThis.ResizeObserver;
    globalThis.document = {
      getElementById: (id) => byId[id] || null,
      querySelectorAll: (sel) => (sel === "[data-preset]" ? [presetBtn] : [viewBtn]),
    };
    globalThis.window = {
      addEventListener(type, fn) { winListeners[type] = fn; },
    };
    globalThis.ResizeObserver = class {
      constructor(cb) { resizeCb = cb; }
      observe() {}
    };

    try {
      bindForestControls(canvas, {
        onPreset: (p) => events.push(`preset:${p}`),
        onView: (v) => events.push(`view:${v}`),
        onYearScrub: (y) => events.push(`year:${y}`),
        onPlayToggle: () => events.push("play"),
        onStep: (n) => events.push(`step:${n}`),
        onReset: () => events.push("reset"),
        onStorm: () => events.push("storm"),
        onFire: () => events.push("fire"),
        onInspectTallest: () => events.push("inspect"),
        onCanvasHover: (_w, _h, px, py) => events.push(`hover:${px},${py}`),
        onCanvasLeave: () => events.push("leave"),
        onCanvasClick: (_w, _h, px, py) => events.push(`click:${px},${py}`),
        onResize: () => events.push("resize"),
        onHashChange: () => events.push("hash"),
      });

      presetBtn.listeners.click();
      viewBtn.listeners.click();
      slider.listeners.input();
      byId["play-toggle"].listeners.click();
      byId["step-10"].listeners.click();
      byId["step-50"].listeners.click();
      byId["reset-clearing"].listeners.click();
      byId["trigger-storm"].listeners.click();
      byId["trigger-fire"].listeners.click();
      byId["inspect-tallest"].listeners.click();
      canvas.listeners.pointermove({ clientX: 50, clientY: 80 });
      canvas.listeners.pointerleave();
      canvas.listeners.click({ clientX: 60, clientY: 90 });
      resizeCb();
      winListeners.hashchange();

      assert.deepEqual(events, [
        "preset:storm-gap",
        "view:top",
        "year:120",
        "play",
        "step:10",
        "step:50",
        "reset",
        "storm",
        "fire",
        "inspect",
        "hover:40,60",
        "leave",
        "click:50,70",
        "resize",
        "hash",
      ]);
    } finally {
      globalThis.document = origDoc;
      globalThis.window = origWin;
      globalThis.ResizeObserver = origRo;
    }
  });
});
