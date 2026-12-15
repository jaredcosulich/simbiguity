import assert from "node:assert/strict";
import { beforeEach, describe, it } from "node:test";

import { copyForScene } from "../copy.js";
import { ofcLayout, triangulateLayout, kmToMapPx } from "../render.js";
import { CanvasStage } from "./canvas-stage.js";
import { Controls } from "./controls.js";
import { ReadoutsPanel } from "./readouts-panel.js";
import { SceneCopy } from "./scene-copy.js";
import { Tabs } from "./tabs.js";

function fakeElement(extra = {}) {
  const attrs = { ...(extra.attrs || {}) };
  const listeners = {};
  return {
    textContent: "",
    innerHTML: "",
    value: "",
    hidden: false,
    dataset: {},
    ...extra,
    attrs,
    listeners,
    setAttribute(k, v) {
      attrs[k] = v;
    },
    getAttribute(k) {
      return attrs[k];
    },
    addEventListener(type, fn) {
      (listeners[type] ??= []).push(fn);
    },
    fire(type, event = {}) {
      for (const fn of listeners[type] ?? []) fn(event);
    },
  };
}

function fakeDocument() {
  const ids = {};
  const tabs = ["block", "ofc", "triangulate", "waves"].map((scene) =>
    fakeElement({ dataset: { scene } }),
  );
  const only = [
    fakeElement({ attrs: { "data-only": "block" } }),
    fakeElement({ attrs: { "data-only": "triangulate waves" } }),
  ];
  return {
    ids,
    tabs,
    only,
    getElementById(id) {
      return (ids[id] ??= fakeElement());
    },
    querySelectorAll(selector) {
      if (selector === '.tabs [role="tab"]') return tabs;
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

describe("Quakes Tabs", () => {
  // Fires onSelect when clicked and updates aria-selected across all four scene tabs
  it("selects clicked tab and updates aria-selected attributes", () => {
    let picked = null;
    const tabs = new Tabs((scene) => {
      picked = scene;
    });
    doc.tabs[2].fire("click");
    assert.equal(picked, "triangulate");
    tabs.show("ofc");
    assert.deepEqual(
      doc.tabs.map((t) => t.attrs["aria-selected"]),
      ["false", "true", "false", "false"],
    );
  });
});

describe("Quakes SceneCopy", () => {
  // Updates title, blurb, caption, legend HTML, and data-only visibility per scene
  it("populates scene copy and toggles data-only elements", () => {
    const copy = new SceneCopy();
    copy.show("waves");
    assert.equal(doc.ids.title.textContent, copyForScene("waves").title);
    assert.ok(doc.ids.legend.innerHTML.includes("Joyner–Boore"));
    assert.equal(doc.only[0].hidden, true);
    assert.equal(doc.only[1].hidden, false);
  });
});

describe("Quakes Controls", () => {
  // Synchronises labels and pressed states and dispatches every control callback
  it("syncs control labels and dispatches all user callbacks", () => {
    const obs = { play: 0, step: 0, reset: 0, blocks: null, speed: null, alpha: null, mag: null, replay: 0 };
    const controls = new Controls({
      onTogglePlay: () => { obs.play += 1; },
      onStep: () => { obs.step += 1; },
      onReset: () => { obs.reset += 1; },
      onSelectBlocks: (n) => { obs.blocks = n; },
      onSpeed: (v) => { obs.speed = v; },
      onAlpha: (v) => { obs.alpha = v; },
      onMagnitude: (v) => { obs.mag = v; },
      onReplay: () => { obs.replay += 1; },
    });

    controls.sync({ scene: "block", blocks: 1, speed: 0.28, alpha: 0.22, magnitude: 6.2, play: true });
    assert.equal(doc.ids["play-btn"].textContent, "Pause");
    assert.equal(doc.ids["step-btn"].textContent, "+60 steps");
    assert.equal(doc.ids["mode-single"].attrs["aria-pressed"], "true");

    doc.ids["play-btn"].fire("click");
    doc.ids["step-btn"].fire("click");
    doc.ids["reset-btn"].fire("click");
    doc.ids["mode-chain"].fire("click");
    doc.ids.speed.value = "0.42";
    doc.ids.speed.fire("input");
    doc.ids.alpha.value = "0.20";
    doc.ids.alpha.fire("input");
    doc.ids.mag.value = "7.0";
    doc.ids.mag.fire("input");
    doc.ids["replay-btn"].fire("click");

    assert.equal(obs.play, 1);
    assert.equal(obs.step, 1);
    assert.equal(obs.reset, 1);
    assert.equal(obs.blocks, 12);
    assert.equal(obs.speed, 0.42);
    assert.equal(obs.alpha, 0.2);
    assert.equal(obs.mag, 7.0);
    assert.equal(obs.replay, 1);
  });
});

describe("Quakes ReadoutsPanel", () => {
  // Writes formatted labels and readout values into #l-* and #r-* DOM nodes
  it("applies readout values and dynamic labels to DOM elements", () => {
    const panel = new ReadoutsPanel();
    panel.show({
      values: { steps: "160", "block-ratio": "1.000000×" },
      labels: { "block-theory": "Theory 2(Fs−Fd)/(k·v)" },
    });
    assert.equal(doc.ids["r-steps"].textContent, "160");
    assert.equal(doc.ids["r-block-ratio"].textContent, "1.000000×");
    assert.equal(doc.ids["l-block-theory"].textContent, "Theory 2(Fs−Fd)/(k·v)");
  });
});

describe("Quakes CanvasStage", () => {
  // Routes block drags, OFC clicks, station drags, and epicentre clicks to callbacks
  it("routes pointer gestures across block, OFC, and triangulate scenes", () => {
    const canvas = fakeElement({
      width: 780,
      height: 520,
      getContext: () => ({ clearRect() {}, fillRect() {} }),
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 780, height: 520 }),
      setPointerCapture: () => {},
    });
    let scene = "block";
    let snap = {
      gridWidth: 36,
      gridHeight: 36,
      stationsCount: 3,
      stations: new Float64Array([-72, 56, 0, 0, 0, 0, 0, 0, 0, 0, 82, 48, 0, 0, 0, 0, 0, 0, 0, 0, -24, -78, 0, 0, 0, 0, 0, 0, 0, 0]),
    };
    const log = [];
    new CanvasStage(canvas, {
      getScene: () => scene,
      getSnapshot: () => snap,
      onDragDriver: (dx) => log.push(["drag", Math.round(dx)]),
      onInjectOfc: (gx, gy) => log.push(["ofc", gx, gy]),
      onTriggerEpicentre: (x, y) => log.push(["epi", Math.round(x) || 0, Math.round(y) || 0]),
      onMoveStation: (idx) => log.push(["sta", idx]),
    });

    // Block drag.
    canvas.fire("pointerdown", { clientX: 100, clientY: 100, pointerId: 1 });
    canvas.fire("pointermove", { clientX: 140, clientY: 100 });
    canvas.fire("pointerup", {});
    assert.deepEqual(log[0], ["drag", 40]);

    // OFC cell click.
    scene = "ofc";
    const oLay = ofcLayout(780, 520);
    canvas.fire("pointerdown", { clientX: oLay.gridX + oLay.gridSize * 0.5, clientY: oLay.gridY + oLay.gridSize * 0.5 });
    assert.deepEqual(log[1], ["ofc", 18, 18]);

    // Triangulate station drag and epicentre click.
    scene = "triangulate";
    const tLay = triangulateLayout(780, 520);
    const staPx = kmToMapPx(-72, 56, tLay);
    canvas.fire("pointerdown", { clientX: staPx.px, clientY: staPx.py, pointerId: 2 });
    canvas.fire("pointermove", { clientX: staPx.px + 10, clientY: staPx.py });
    canvas.fire("pointerup", {});
    assert.deepEqual(log[2], ["sta", 0]);

    const centerPx = kmToMapPx(0, 0, tLay);
    canvas.fire("pointerdown", { clientX: centerPx.px, clientY: centerPx.py, pointerId: 3 });
    assert.deepEqual(log[3], ["epi", 0, 0]);
  });
});
