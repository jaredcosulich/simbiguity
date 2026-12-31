// Unit tests for every component in site/demos/material-catalog/components/.

import assert from "node:assert/strict";
import { beforeEach, describe, it } from "node:test";

import { SVG, el, svgEl } from "./dom.js";
import { sourceChip } from "./source-chip.js";
import { soundSparkline } from "./sound-sparkline.js";
import { octaveChart } from "./octave-chart.js";
import { materialCard } from "./material-card.js";
import { bibliography } from "./bibliography.js";
import { drawFloorCanvas, floorPanel } from "./floor-canvas.js";
import { floorDeltas } from "./floor-deltas.js";
import { catalogView } from "./catalog-view.js";
import { compareView } from "./compare-view.js";
import { floorView } from "./floor-view.js";
import { bindControls, populateSelects, syncControls } from "./controls.js";
import { stageView } from "./stage.js";

function fakeCtx() {
  const ops = [];
  const grad = () => ({ addColorStop() {} });
  return {
    ops,
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    scale(x, y) { ops.push(["scale", x, y]); },
    createLinearGradient() { return grad(); },
    createRadialGradient() { return grad(); },
    fillRect(...a) { ops.push(["fillRect", ...a]); },
    strokeRect(...a) { ops.push(["strokeRect", ...a]); },
    beginPath() {},
    moveTo() {},
    lineTo() {},
    closePath() {},
    rect() {},
    clip() {},
    fill() { ops.push(["fill"]); },
    stroke() { ops.push(["stroke"]); },
    save() {},
    restore() {},
  };
}

function fakeElement(tag, ns = null) {
  const ctx = tag === "canvas" ? fakeCtx() : null;
  return {
    tag,
    ns,
    attrs: {},
    style: {},
    dataset: {},
    children: [],
    hidden: false,
    value: "",
    textContent: "",
    width: 0,
    height: 0,
    listeners: {},
    ctx,
    getContext: tag === "canvas" ? () => ctx : undefined,
    setAttribute(k, v) { this.attrs[k] = v; },
    append(...kids) { this.children.push(...kids); },
    replaceChildren(...kids) { this.children = kids; },
    addEventListener(type, fn) { this.listeners[type] = fn; },
  };
}

function fakeDocument() {
  const ids = {};
  const selected = {};
  return {
    ids,
    selected,
    getElementById: (id) => (ids[id] ??= fakeElement("div")),
    querySelectorAll: (sel) => selected[sel] ?? [],
    createElement: (tag) => fakeElement(tag),
    createElementNS: (ns, tag) => fakeElement(tag, ns),
  };
}

function text(node) {
  if (typeof node === "string") return node;
  return (node.textContent || "") + node.children.map(text).join("");
}

function byClass(node, cls) {
  if (typeof node === "string") return [];
  const here = typeof node.attrs?.class === "string" && node.attrs.class.split(" ").includes(cls) ? [node] : [];
  return here.concat(...node.children.map((c) => byClass(c, cls)));
}

const OAK = {
  id: "oak",
  name: "Oak",
  phase: "solid",
  metal: false,
  look: { albedo: [0.35, 0.22, 0.11], roughness: 0.55, ior: 1.5, texture: "wood-grain" },
  mechanics: { density: 700, friction: 0.5, frictionKinetic: 0.35, elastic: null },
  heat: { conductivity: 0.17, specificHeat: 1760, emissivity: 0.9 },
  sound: { absorption: [0.15, 0.11, 0.10, 0.07, 0.06, 0.07], barrierThickness: 0.02 },
};

const MARBLE = {
  id: "marble",
  name: "Marble",
  phase: "solid",
  metal: false,
  look: { albedo: [0.75, 0.74, 0.72], roughness: 0.2, ior: 1.49, texture: null },
  mechanics: { density: 2700, friction: 0.42, frictionKinetic: 0.32, elastic: null },
  heat: { conductivity: 2.8, specificHeat: 880, emissivity: 0.93 },
  sound: { absorption: [0.01, 0.01, 0.01, 0.01, 0.02, 0.02], barrierThickness: 0.03 },
};

const WOOL = {
  id: "wool-carpet",
  name: "Wool Carpet",
  phase: "solid",
  metal: false,
  look: { albedo: [0.25, 0.12, 0.12], roughness: 0.92, ior: 1.54, texture: null },
  mechanics: { density: 180, friction: 0.85, frictionKinetic: 0.7, elastic: null },
  heat: { conductivity: 0.04, specificHeat: 1360, emissivity: 0.95 },
  sound: { absorption: [0.08, 0.24, 0.57, 0.69, 0.71, 0.73], barrierThickness: 0.01 },
};

const AIR = {
  id: "air",
  name: "Air",
  phase: "gas",
  metal: false,
  look: null,
  mechanics: { density: 1.225, friction: null, frictionKinetic: null, elastic: null },
  heat: { conductivity: 0.026, specificHeat: 1005, emissivity: null },
  sound: { absorption: null, barrierThickness: null },
};

const SOURCES_LIST = [
  { key: "crc", title: "CRC Handbook", locator: "p. 12-40" },
  { key: "et-wood", title: "Engineering ToolBox Wood", locator: "https://example.test/wood" },
  { key: "estimate", title: "Author estimate", locator: "judged" },
];
const SOURCE_MAP = new Map(SOURCES_LIST.map((s) => [s.key, s]));

function makeData() {
  const entries = [OAK, MARBLE, WOOL, AIR];
  const entriesById = new Map(entries.map((e) => [e.id, e]));
  const sourcesById = new Map([
    ["oak", { id: "oak", albedo: "estimate", density: "et-wood", conductivity: "crc" }],
    ["marble", { id: "marble", density: "crc" }],
    ["wool-carpet", { id: "wool-carpet", absorption: "crc" }],
    ["air", { id: "air", density: "crc" }],
  ]);
  const api = {
    friction(a, b) {
      return { a, b, static: 0.5, kinetic: 0.35, measured: a === b, source: a === b ? "et-friction" : "geometric-mean" };
    },
    surface(id, { finish, wetness }) {
      const m = entriesById.get(id);
      const scaleA = 1 - 0.4 * wetness;
      return {
        id,
        finish,
        wetness,
        albedo: m.look.albedo.map((c) => c * scaleA),
        roughness: m.look.roughness * (1 - 0.6 * wetness),
        friction: m.mechanics.friction * (1 - 0.4 * wetness),
        clearcoat: finish === "varnished" ? 0.9 : wetness > 0 ? 0.5 : 0,
        clearcoatRoughness: 0.12,
      };
    },
  };
  return { api, entries, entriesById, sourcesById, sourceMap: SOURCE_MAP, sourcesList: SOURCES_LIST };
}

let doc;
beforeEach(() => {
  doc = fakeDocument();
  globalThis.document = doc;
});

describe("el and svgEl", () => {
  // Builds HTML elements with attributes and inline style, skipping nullish attributes.
  it("builds HTML elements and skips nullish attributes", () => {
    const node = el("div", { class: "box", title: null, style: { color: "red" } }, "hi");
    assert.equal(node.tag, "div");
    assert.equal(node.attrs.class, "box");
    assert.equal("title" in node.attrs, false);
    assert.equal(node.style.color, "red");
    assert.deepEqual(node.children, ["hi"]);
  });

  // Builds SVG elements in the W3C SVG namespace.
  it("creates SVG elements in the SVG namespace", () => {
    const node = svgEl("rect", { width: 10 });
    assert.equal(node.ns, SVG);
    assert.equal(node.attrs.width, "10");
  });
});

describe("sourceChip", () => {
  // Marks estimate chips with the estimate modifier class and populates tooltip from sourceMap.
  it("renders handbook and estimate citation chips", () => {
    const crc = sourceChip("crc", SOURCE_MAP);
    assert.equal(crc.attrs.class, "src-chip");
    assert.equal(crc.attrs.href, "#src-crc");
    assert.match(crc.attrs.title, /CRC Handbook/);

    const est = sourceChip("estimate", SOURCE_MAP);
    assert.equal(est.attrs.class, "src-chip estimate");
    assert.equal(sourceChip("unknown", SOURCE_MAP).attrs.title, "unknown");
  });
});

describe("soundSparkline", () => {
  // Draws a baseline plus one rect per octave band, and only the baseline when bands are absent.
  it("draws six bars for octave bands and handles missing bands", () => {
    const full = soundSparkline(OAK.sound.absorption);
    assert.equal(full.children.filter((c) => c.tag === "rect").length, 6);
    const empty = soundSparkline(null);
    assert.equal(empty.children.filter((c) => c.tag === "rect").length, 0);
  });
});

describe("octaveChart", () => {
  // Renders one polyline path per material with absorption bands and skips lookless gases.
  it("plots octave curves for absorbing materials and skips gases", () => {
    const svg = octaveChart([OAK, MARBLE, WOOL, AIR]);
    assert.equal(svg.attrs.class, "octave-chart");
    assert.equal(svg.children.filter((c) => c.tag === "path").length, 3);
    assert.equal(svg.children.filter((c) => c.tag === "circle").length, 18);
  });
});

describe("materialCard", () => {
  // Renders swatch, four domains, source chips, and citation details for solids and lookless gases.
  it("renders solid and lookless gas material cards", () => {
    const oakCard = materialCard(OAK, { id: "oak", albedo: "estimate", density: "et-wood" }, SOURCE_MAP);
    assert.equal(oakCard.attrs["data-material"], "oak");
    assert.match(text(oakCard), /Oak/);
    assert.match(text(oakCard), /Property citations \(2\)/);

    const airCard = materialCard(AIR, { id: "air", density: "crc" }, SOURCE_MAP);
    assert.match(text(airCard), /No surface/);
    assert.match(text(airCard), /fluid \(no dry friction\)/);
  });
});

describe("bibliography", () => {
  // Filters bibliography rows to usedSources and links HTTP locators with target blank.
  it("renders only cited sources and links HTTP locators", () => {
    const sec = bibliography(SOURCES_LIST, new Set(["et-wood", "estimate"]));
    assert.match(text(sec), /Cited sources \(2\)/);
    const items = byClass(sec, "bib-item");
    assert.equal(items.length, 2);
    assert.equal(items[0].children[2].tag, "a");
    assert.equal(items[1].children[2].tag, "span");
  });
});

describe("drawFloorCanvas and floorPanel", () => {
  // Draws perspective floor layers onto the canvas and wraps it with a caption in floorPanel.
  it("paints dry and wet floor panels with captions", () => {
    const surf = { albedo: [0.3, 0.2, 0.1], roughness: 0.25, friction: 0.3, clearcoat: 0.5 };
    const panel = floorPanel(surf, OAK, "Wet oak", "Oak floor wet", true);
    assert.equal(panel.tag, "figure");
    const canvas = panel.children[0];
    assert.equal(canvas.width, 520);
    assert.ok(canvas.ctx.ops.length > 10);
    assert.match(text(panel), /Wet oak/);

    const noCtxCanvas = { width: 0, height: 0, getContext: () => null };
    assert.doesNotThrow(() => drawFloorCanvas(noCtxCanvas, surf, MARBLE, false));
  });
});

describe("floorDeltas", () => {
  // Renders four delta cards quantifying albedo, roughness, slip distance, and clearcoat changes.
  it("renders four delta cards for dry to wet shifts", () => {
    const dry = { albedo: [0.4, 0.2, 0.1], roughness: 0.55, friction: 0.5, clearcoat: 0, clearcoatRoughness: 0.1 };
    const wet = { albedo: [0.24, 0.12, 0.06], roughness: 0.22, friction: 0.3, clearcoat: 0.6, clearcoatRoughness: 0.05 };
    const grid = floorDeltas(dry, wet, "raw");
    const cards = byClass(grid, "delta-card");
    assert.equal(cards.length, 4);
    assert.match(text(grid), /-40% linear luminance/);
    assert.match(text(grid), /-60% roughness/);
    assert.match(text(grid), /-40% friction/);
  });
});

describe("catalogView, compareView, floorView, and stageView", () => {
  // Dispatches each scene through stageView and verifies rendered card counts and headings.
  it("dispatches catalog, compare, and floor views cleanly", () => {
    const data = makeData();
    const baseState = {
      scene: "catalog",
      filter: "all",
      compare: ["oak", "marble", "wool-carpet"],
      floor: "oak",
      finish: "raw",
      wetness: 100,
    };

    const catNodes = stageView(data, baseState);
    assert.equal(catNodes.length, 3);
    assert.equal(byClass(catNodes[1], "mat-card").length, 4);
    assert.equal(doc.ids["catalog-count"].textContent, "Showing 4 of 4 materials");

    const filteredNodes = catalogView(data, { ...baseState, filter: "wood" });
    assert.equal(byClass(filteredNodes[1], "mat-card").length, 1);

    const cmpNodes = stageView(data, { ...baseState, scene: "compare" });
    assert.equal(cmpNodes.length, 2);
    assert.equal(byClass(cmpNodes[0], "compare-card").length, 3);
    assert.equal(byClass(cmpNodes[1], "compare-section").length, 4);

    const flrNodes = stageView(data, { ...baseState, scene: "floor" });
    assert.equal(flrNodes.length, 3);
    assert.equal(byClass(flrNodes[0], "floor-panel").length, 2);
    assert.equal(byClass(flrNodes[1], "delta-card").length, 4);

    assert.equal(compareView(data, baseState).length, 2);
    assert.equal(floorView(data, baseState).length, 3);
  });
});

describe("populateSelects, syncControls, and bindControls", () => {
  // Populates dropdowns, syncs active tab/control visibility, and dispatches user events to update.
  it("populates selects, syncs chrome state, and binds event listeners", () => {
    const data = makeData();
    const tabCat = fakeElement("button");
    tabCat.dataset.scene = "catalog";
    const tabFloor = fakeElement("button");
    tabFloor.dataset.scene = "floor";
    const aboutCat = fakeElement("p");
    aboutCat.dataset.about = "catalog";
    const filterWood = fakeElement("button");
    filterWood.dataset.filter = "wood";
    const finishRaw = fakeElement("button");
    finishRaw.dataset.finish = "raw";

    doc.selected[".tabs [data-scene]"] = [tabCat, tabFloor];
    doc.selected["[data-about]"] = [aboutCat];
    doc.selected["#filter-pills [data-filter]"] = [filterWood];
    doc.selected["#finish-pills [data-finish]"] = [finishRaw];

    populateSelects(data.entries);
    assert.equal(doc.ids["compare-0"].children.length, 4);
    assert.equal(doc.ids["floor-material"].children.length, 3);

    let state = {
      scene: "floor",
      filter: "wood",
      compare: ["oak", "marble", "wool-carpet"],
      floor: "oak",
      finish: "raw",
      wetness: 80,
    };
    syncControls(state);
    assert.equal(tabFloor.attrs["aria-selected"], "true");
    assert.equal(doc.ids["floor-controls"].hidden, false);
    assert.equal(doc.ids["catalog-controls"].hidden, true);
    assert.equal(doc.ids["wetness-value"].textContent, "80%");

    const patches = [];
    bindControls(() => state, (patch) => {
      patches.push(patch);
      state = { ...state, ...patch };
    });
    tabCat.listeners.click();
    filterWood.listeners.click();
    doc.ids["compare-0"].listeners.change({ target: { value: "marble" } });
    doc.ids["compare-reset"].listeners.click();
    doc.ids["floor-material"].listeners.change({ target: { value: "marble" } });
    finishRaw.listeners.click();
    doc.ids["wetness"].listeners.input({ target: { value: "55" } });

    assert.deepEqual(patches[0], { scene: "catalog" });
    assert.deepEqual(patches[1], { filter: "wood" });
    assert.deepEqual(patches[2], { compare: ["marble", "marble", "wool-carpet"] });
    assert.deepEqual(patches[3], { compare: ["oak", "marble", "wool-carpet"] });
    assert.deepEqual(patches[4], { floor: "marble" });
    assert.deepEqual(patches[5], { finish: "raw" });
    assert.deepEqual(patches[6], { wetness: 55 });
  });
});
