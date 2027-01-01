import assert from "node:assert/strict";
import { beforeEach, describe, it } from "node:test";

import { copyForScene } from "../copy.js";
import { Controls } from "./controls.js";
import { ReadoutsPanel } from "./readouts-panel.js";
import { SceneCopy } from "./scene-copy.js";
import { Tabs } from "./tabs.js";
import { Viewport3d } from "./viewport-3d.js";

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
  const tabs = ["town", "ofc", "triangulate", "block", "waves"].map((scene) =>
    fakeElement({ dataset: { scene } }),
  );
  const only = [
    fakeElement({ attrs: { "data-only": "block" } }),
    fakeElement({ attrs: { "data-only": "town triangulate waves" } }),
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
  // Fires onSelect when clicked and updates aria-selected across all five scene tabs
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
      ["false", "true", "false", "false", "false"],
    );
  });
});

describe("Quakes SceneCopy", () => {
  // Updates title, blurb, caption, legend HTML, and data-only visibility per scene
  it("populates scene copy and toggles data-only elements", () => {
    const copy = new SceneCopy();
    copy.show("town");
    assert.equal(doc.ids.title.textContent, copyForScene("town").title);
    assert.ok(doc.ids.legend.innerHTML.includes("6-storey"));
    assert.equal(doc.only[0].hidden, true);
    assert.equal(doc.only[1].hidden, false);
  });
});

describe("Quakes Controls", () => {
  // Synchronises labels and pressed states and dispatches every control callback
  it("syncs control labels and dispatches all user callbacks", () => {
    const obs = {
      play: 0,
      step: 0,
      reset: 0,
      blocks: null,
      speed: null,
      alpha: null,
      mag: null,
      slow: null,
      gain: null,
      cam: null,
      tool: null,
      replay: 0,
    };
    const controls = new Controls({
      onTogglePlay: () => { obs.play += 1; },
      onStep: () => { obs.step += 1; },
      onReset: () => { obs.reset += 1; },
      onSelectBlocks: (n) => { obs.blocks = n; },
      onSpeed: (v) => { obs.speed = v; },
      onAlpha: (v) => { obs.alpha = v; },
      onMagnitude: (v) => { obs.mag = v; },
      onTimeScale: (v) => { obs.slow = v; },
      onVisualGain: (v) => { obs.gain = v; },
      onCameraView: (v) => { obs.cam = v; },
      onTool: (v) => { obs.tool = v; },
      onReplay: () => { obs.replay += 1; },
    });

    controls.sync({
      scene: "town",
      blocks: 1,
      speed: 0.28,
      alpha: 0.22,
      magnitude: 6.0,
      timeScale: 0.4,
      visualGain: 12,
      cameraView: "near",
      tool: "trigger",
      play: true,
    });
    assert.equal(doc.ids["play-btn"].textContent, "Pause");
    assert.equal(doc.ids["step-btn"].textContent, "+2 s");
    assert.equal(doc.ids["cam-near"].attrs["aria-pressed"], "true");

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
    doc.ids.slow.value = "0.25";
    doc.ids.slow.fire("input");
    doc.ids.gain.value = "18";
    doc.ids.gain.fire("input");
    doc.ids["cam-far"].fire("click");
    doc.ids["tool-station"].fire("click");
    doc.ids["replay-btn"].fire("click");

    assert.equal(obs.play, 1);
    assert.equal(obs.step, 1);
    assert.equal(obs.reset, 1);
    assert.equal(obs.blocks, 12);
    assert.equal(obs.speed, 0.42);
    assert.equal(obs.alpha, 0.2);
    assert.equal(obs.mag, 7.0);
    assert.equal(obs.slow, 0.25);
    assert.equal(obs.gain, 18);
    assert.equal(obs.cam, "far");
    assert.equal(obs.tool, "station");
    assert.equal(obs.replay, 1);
  });
});

describe("Quakes ReadoutsPanel", () => {
  // Writes formatted labels and readout values into #l-* and #r-* DOM nodes
  it("applies readout values and dynamic labels to DOM elements", () => {
    const panel = new ReadoutsPanel();
    panel.show({
      values: { steps: "46", "town-ratio": "2.40× mid-rise amplification" },
      labels: { "block-theory": "Theory 2(Fs−Fd)/(k·v)" },
    });
    assert.equal(doc.ids["r-steps"].textContent, "46");
    assert.equal(doc.ids["r-town-ratio"].textContent, "2.40× mid-rise amplification");
    assert.equal(doc.ids["l-block-theory"].textContent, "Theory 2(Fs−Fd)/(k·v)");
  });
});

describe("Viewport3d", () => {
  // Uploads meshes and textures once per version, executes paced frames, and routes clicks
  it("syncs GPU resources, executes paced frames, and dispatches terrain picks", async () => {
    const canvas = fakeElement({
      width: 600,
      height: 400,
      clientWidth: 600,
      clientHeight: 400,
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 600, height: 400 }),
      setPointerCapture: () => {},
      releasePointerCapture: () => {},
    });
    const uploaded = { meshes: 0, textures: 0, frames: 0 };
    const exec = {
      uploadMesh: () => { uploaded.meshes += 1; },
      uploadTexture: () => { uploaded.textures += 1; },
      executePaced: async () => { uploaded.frames += 1; },
    };
    const engine = {
      meshVersion: () => 2,
      textureVersion: () => 1,
      meshes: () => [{ id: 0, vertices: new Float32Array(6), indices: new Uint32Array(3), surface: null }],
      textures: () => [{ id: 0, width: 1, height: 1, pixels: new Uint8Array(4), srgb: true }],
      frame: () => new Uint32Array([1, 2]),
      pick: (nx, ny) => ({ xKm: nx * 10, yKm: ny * 10 }),
      orbit: () => {},
      zoom: () => {},
    };
    const picks = [];
    const vp = new Viewport3d(canvas, exec, engine, {
      onPick: (hit) => picks.push(hit),
      onOrbitRedraw: () => {},
    });

    await vp.renderFrame();
    await vp.renderFrame();
    assert.equal(uploaded.meshes, 1);
    assert.equal(uploaded.textures, 1);
    assert.equal(uploaded.frames, 2);

    canvas.fire("pointerdown", { clientX: 300, clientY: 200 });
    canvas.fire("pointerup", { clientX: 301, clientY: 200 });
    assert.equal(picks.length, 1);
  });

  // Uploads nothing on quiet frames and only dirty mesh or texture IDs on partial updates
  it("uploads nothing on quiet frames and only changed items on partial updates", async () => {
    const canvas = fakeElement({
      width: 600,
      height: 400,
      clientWidth: 600,
      clientHeight: 400,
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 600, height: 400 }),
      setPointerCapture: () => {},
      releasePointerCapture: () => {},
    });
    const exec = {
      meshIds: [],
      texIds: [],
      uploadMesh(id) { this.meshIds.push(id); },
      uploadTexture(id) { this.texIds.push(id); },
      executePaced: async () => {},
    };
    let meshVer = 1;
    let texVer = 1;
    const meshItemVers = [1, 1, 1];
    const texItemVers = [1, 1];
    const makeMesh = (id) => ({
      id,
      vertices: new Float32Array(6),
      indices: new Uint32Array(3),
      surface: null,
    });
    const makeTex = (id) => ({
      id,
      width: 1,
      height: 1,
      pixels: new Uint8Array(4),
      srgb: true,
    });
    const engine = {
      meshVersion: () => meshVer,
      textureVersion: () => texVer,
      changedMeshes: (seen) => {
        const out = [];
        for (let id = 0; id < meshItemVers.length; id++) {
          if (seen.get(id) !== meshItemVers[id]) {
            seen.set(id, meshItemVers[id]);
            out.push(makeMesh(id));
          }
        }
        return out;
      },
      changedTextures: (seen) => {
        const out = [];
        for (let id = 0; id < texItemVers.length; id++) {
          if (seen.get(id) !== texItemVers[id]) {
            seen.set(id, texItemVers[id]);
            out.push(makeTex(id));
          }
        }
        return out;
      },
      frame: () => new Uint32Array([1, 2]),
      pick: () => null,
      orbit: () => {},
      zoom: () => {},
    };
    const vp = new Viewport3d(canvas, exec, engine, {
      onPick: () => {},
      onOrbitRedraw: () => {},
    });

    // Initial frame uploads all meshes and textures and records per-item versions on Viewport3d
    await vp.renderFrame();
    assert.equal(vp.uploadedMeshVer, 1);
    assert.equal(vp.uploadedTexVer, 1);
    assert.equal(vp.uploadedMeshVersions.size, 3);
    assert.equal(vp.uploadedTexVersions.size, 2);
    assert.deepEqual(vp.exec.meshIds, [0, 1, 2]);
    assert.deepEqual(vp.exec.texIds, [0, 1]);

    // Quiet frame uploads nothing and preserves version state
    vp.exec.meshIds.length = 0;
    vp.exec.texIds.length = 0;
    await vp.renderFrame();
    assert.equal(vp.uploadedMeshVer, 1);
    assert.equal(vp.uploadedTexVer, 1);
    assert.deepEqual(vp.exec.meshIds, []);
    assert.deepEqual(vp.exec.texIds, []);

    // Partial update uploads only changed mesh 1 and changed texture 1
    meshVer = 2;
    meshItemVers[1] = 2;
    texVer = 2;
    texItemVers[1] = 2;
    await vp.renderFrame();
    assert.equal(vp.uploadedMeshVer, 2);
    assert.equal(vp.uploadedMeshVersions.get(1), 2);
    assert.equal(vp.uploadedTexVer, 2);
    assert.equal(vp.uploadedTexVersions.get(1), 2);
    assert.deepEqual(vp.exec.meshIds, [1]);
    assert.deepEqual(vp.exec.texIds, [1]);

    // Reset clears cached versions and forces a full re-upload on the following frame
    vp.exec.meshIds.length = 0;
    vp.exec.texIds.length = 0;
    vp.resetVersions();
    assert.equal(vp.uploadedMeshVer, -1);
    assert.equal(vp.uploadedMeshVersions.size, 0);
    await vp.renderFrame();
    assert.equal(vp.uploadedMeshVer, 2);
    assert.deepEqual(vp.exec.meshIds, [0, 1, 2]);
    assert.deepEqual(vp.exec.texIds, [0, 1]);
  });
});
