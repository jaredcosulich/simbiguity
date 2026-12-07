import { describe, it, beforeEach } from "node:test";
import assert from "node:assert/strict";

import { el, svgEl, SVG } from "./dom.js";
import { swatch } from "./swatch.js";
import { curves } from "./curves.js";
import { metamerismView } from "./metamerism-view.js";
import { mixingView } from "./mixing-view.js";
import { blackbodyView } from "./blackbody-view.js";
import { fadingView } from "./fading-view.js";
import { pigmentCard } from "./pigment-card.js";
import { paletteView } from "./palette-view.js";
import { onSceneTab, showScene } from "./scene-tabs.js";
import { onSliders, showControls, showLight } from "./light-controls.js";
import { BLACKBODY_RANGE, MIX_STEPS, sceneView } from "./stage.js";

/** One fake element: just the properties and methods the components touch. */
function fakeElement(tag, ns = null) {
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
    listeners: {},
    setAttribute(k, v) { this.attrs[k] = v; },
    append(...kids) { this.children.push(...kids); },
    replaceChildren(...kids) { this.children = kids; },
    addEventListener(type, fn) { this.listeners[type] = fn; },
  };
}

/** A fake document; ids and `[data-…]` selectors return planted elements. */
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

/** All text inside `e`, depth first. */
function text(e) {
  if (typeof e === "string") return e;
  return (e.textContent || "") + e.children.map(text).join("");
}

/** Every element under `e` (and `e`) whose class is `cls`. */
function byClass(e, cls) {
  if (typeof e === "string") return [];
  const here = e.attrs?.class === cls ? [e] : [];
  return here.concat(...e.children.map((c) => byClass(c, cls)));
}

const CURVE = [0.1, 0.2, 0.3];
const LIGHT = { name: "2200 K (oil lamp or dim filament)", kelvin: 2200, hex: "#ff9329" };
const METAMERISM = {
  light: LIGHT,
  original: { name: "Green earth and chalk, 2 : 1", hex: "#6b7a5c", curve: CURVE },
  copy: { name: "The restorer's mix", hex: "#6b7a5d", curve: CURVE, recipe: [{ name: "Ultramarine", percent: 10 }] },
  deltaE: 0.004,
  deltaEBands: 1.74,
  verdict: "look the same",
};
const MIXING = {
  light: LIGHT,
  blue: "Ultramarine (natural)",
  yellow: "Lead-tin yellow",
  steps: [{ yellow: 0, hex: "#223388", additive: "#223388" }, { yellow: 1, hex: "#eedd44", additive: "#eedd44" }],
};
const BLACKBODY = { from: 1500, to: 10000, strip: [{ hex: "#ff3800" }, { hex: "#9bbcff" }], marks: [{ name: "The Sun", kelvin: 5772, at: 0.5 }] };
const FADING = {
  light: LIGHT,
  amount: 0.5,
  swatches: [{ name: "Vermilion", change: "darkens", new: "#cc2200", aged: "#661100", deltaE: 12.3, verdict: "look obviously different" }],
};
const PALETTE = { light: LIGHT, binder: "acrylic on card", pigments: [{ name: "Vermilion", note: "Mercury sulfide.", hex: "#cc2200", curve: CURVE }] };

let doc;
beforeEach(() => {
  doc = fakeDocument();
  globalThis.document = doc;
});

describe("el", () => {
  // Attributes become strings, a style object is copied onto `style`, and
  // children are appended in order.
  it("builds an element with attributes, style and children", () => {
    const e = el("p", { class: "caption", style: { background: "#fff" } }, "a", "b");
    assert.equal(e.tag, "p");
    assert.equal(e.attrs.class, "caption");
    assert.equal(e.style.background, "#fff");
    assert.deepEqual(e.children, ["a", "b"]);
  });

  // SVG elements must be made in the SVG namespace or the browser draws nothing.
  it("makes SVG elements in the SVG namespace", () => {
    const s = svgEl("polyline", { fill: "none" });
    assert.equal(s.ns, SVG);
    assert.equal(s.attrs.fill, "none");
  });
});

describe("swatch", () => {
  // A swatch is a block painted the given colour, its name, and a detail line.
  it("paints the colour and names it", () => {
    const s = swatch("#123456", "Vermilion", "as painted");
    assert.equal(s.attrs.class, "swatch");
    assert.equal(s.children[0].style.background, "#123456");
    assert.equal(text(s.children[1]), "Vermilion");
    assert.equal(text(s.children[2]), "as painted");
  });
});

describe("curves", () => {
  // Each line becomes a polyline in its colour; a dashed line is dashed.
  it("draws one polyline per line", () => {
    const svg = curves([{ values: CURVE, colour: "#f00" }, { values: CURVE, colour: "#0f0", dash: true }]);
    assert.equal(svg.attrs.class, "curves");
    assert.equal(svg.children.length, 2);
    assert.equal(svg.children[0].attrs.stroke, "#f00");
    assert.equal(svg.children[0].attrs["stroke-dasharray"], undefined);
    assert.equal(svg.children[1].attrs["stroke-dasharray"], "6 4");
  });

  // With a fixed top of 1, a value of 1 reaches the top edge (y = 0); with
  // no class name the SVG carries none.
  it("uses a fixed scale and no class when asked", () => {
    const svg = curves([{ values: [1, 1], colour: "#000" }], 1, "");
    assert.equal(svg.attrs.class, undefined);
    assert.equal(svg.children[0].attrs.points, "0.0,0.0 400.0,0.0");
  });
});

describe("metamerismView", () => {
  // Two swatches (original and copy with its recipe), the ΔE readout and
  // verdict, the banded ΔE, and the two curves with the copy dashed.
  it("shows both greens, the difference and the curves", () => {
    const [swatches, readout, caption, svg] = metamerismView(METAMERISM);
    assert.equal(swatches.children.length, 2);
    assert.equal(text(swatches.children[1].children[2]), "Ultramarine 10 %");
    assert.match(text(readout), /ΔE₀₀ = 0\.00 — the two greens look the same\./);
    assert.match(text(caption), /8 spectral bands give ΔE₀₀ 1\.74/);
    assert.equal(svg.children[1].attrs["stroke-dasharray"], "6 4");
  });
});

describe("mixingView", () => {
  // A grid with a column per step, a paint row and a light row, and the
  // per cent of yellow under each column.
  it("lays out paint and light rows", () => {
    const [grid, caption] = mixingView(MIXING);
    assert.equal(grid.style.gridTemplateColumns, "3.5rem repeat(2, 1fr)");
    assert.equal(byClass(grid, "cell").length, 4);
    assert.equal(byClass(grid, "cell")[0].attrs.title, "0 % yellow");
    assert.match(text(grid), /Paint.*Light.*0100/);
    assert.equal(text(caption), "Per cent Lead-tin yellow in Ultramarine (natural), by weight.");
  });
});

describe("blackbodyView", () => {
  // The strip has a block per colour, and each mark sits along it at its
  // place with its name and temperature.
  it("draws the strip and its marks", () => {
    const [strip, marks, caption] = blackbodyView(BLACKBODY);
    assert.equal(strip.children.length, 2);
    assert.equal(strip.children[1].style.background, "#9bbcff");
    assert.equal(marks.children[0].style.left, "50%");
    assert.equal(text(marks.children[0]), "The Sun 5772 K");
    assert.equal(text(caption), "1500 K to 10000 K, each colour at full brightness.");
  });
});

describe("fadingView", () => {
  // Each pigment shows as painted beside how much it has changed, with ΔE.
  it("pairs new and aged swatches", () => {
    const [row] = fadingView(FADING);
    const [swatches, readout] = row.children;
    assert.equal(text(swatches.children[1].children[1]), "Vermilion, 50 % changed");
    assert.equal(swatches.children[1].children[0].style.background, "#661100");
    assert.match(text(readout), /12\.30 — they look obviously different/);
  });
});

describe("pigmentCard and paletteView", () => {
  // A card shows the pigment's colour, its curve on a fixed 0–1 scale, its
  // name and note; the palette is a grid of cards and the binder.
  it("builds a card per pigment", () => {
    const card = pigmentCard(PALETTE.pigments[0]);
    assert.equal(card.attrs.title, "Mercury sulfide.");
    assert.equal(card.children[0].style.background, "#cc2200");
    assert.equal(card.children[1].tag, "svg");
    const [grid, caption] = paletteView(PALETTE);
    assert.equal(grid.children.length, 1);
    assert.equal(text(caption), "Measured in acrylic on card.");
  });
});

describe("showScene and onSceneTab", () => {
  // Choosing fading selects its tab, shows its paragraph only, and shows
  // the fade slider; the black-body strip hides the light slider.
  it("selects the tab and shows the right controls", () => {
    const tabs = ["metamerism", "fading"].map((s) => ({ ...fakeElement("button"), dataset: { scene: s } }));
    const abouts = ["metamerism", "fading"].map((s) => ({ ...fakeElement("p"), dataset: { about: s } }));
    doc.selected["[data-scene]"] = tabs;
    doc.selected["[data-about]"] = abouts;
    showScene("fading");
    assert.equal(tabs[1].attrs["aria-selected"], "true");
    assert.equal(tabs[0].attrs["aria-selected"], "false");
    assert.deepEqual(abouts.map((p) => p.hidden), [true, false]);
    assert.equal(doc.ids["fade-controls"].hidden, false);
    showScene("blackbody");
    assert.equal(doc.ids["light-controls"].hidden, true);
    assert.equal(doc.ids["fade-controls"].hidden, true);
    const picked = [];
    onSceneTab((s) => picked.push(s));
    tabs[1].listeners.click();
    assert.deepEqual(picked, ["fading"]);
  });
});

describe("light controls", () => {
  // The sliders follow the state, the fade amount is written beside its
  // slider, and the light's name and colour chip follow the bridge.
  it("shows the state and the light", () => {
    showControls({ light: 3, fade: 20 });
    assert.equal(doc.ids.light.value, "3");
    assert.equal(doc.ids["fade-value"].textContent, "20 %");
    showLight(LIGHT);
    assert.equal(doc.ids["light-name"].textContent, LIGHT.name);
    assert.equal(doc.ids["light-chip"].style.background, "#ff9329");
    showLight(null);
    assert.equal(doc.ids["light-name"].textContent, LIGHT.name);
  });

  // Moving a slider reports just that setting, as a number.
  it("reports slider changes", () => {
    const seen = [];
    onSliders((c) => seen.push(c));
    doc.ids.light.value = "4";
    doc.ids.light.listeners.input();
    doc.ids.fade.value = "75";
    doc.ids.fade.listeners.input();
    assert.deepEqual(seen, [{ light: 4 }, { fade: 75 }]);
  });
});

describe("sceneView", () => {
  // Each scene asks the bridge the right question: fading passes the slider
  // as a fraction, mixing its step count, and the black-body strip has no
  // lamp so it returns no light.
  it("asks the bridge for each scene", () => {
    const calls = [];
    const colour = {
      metamerism: (k) => { calls.push(["metamerism", k]); return METAMERISM; },
      mixing: (k, n) => { calls.push(["mixing", k, n]); return MIXING; },
      blackbody: (...a) => { calls.push(["blackbody", ...a]); return BLACKBODY; },
      fading: (a, k) => { calls.push(["fading", a, k]); return FADING; },
      palette: (k) => { calls.push(["palette", k]); return PALETTE; },
    };
    assert.equal(sceneView(colour, "metamerism", 2200, 50).light, LIGHT);
    sceneView(colour, "mixing", 0, 50);
    assert.equal(sceneView(colour, "blackbody", 0, 50).light, null);
    sceneView(colour, "fading", 1900, 30);
    assert.equal(sceneView(colour, "palette", 0, 50).children.length, 2);
    assert.deepEqual(calls, [
      ["metamerism", 2200],
      ["mixing", 0, MIX_STEPS],
      ["blackbody", ...BLACKBODY_RANGE],
      ["fading", 0.3, 1900],
      ["palette", 0],
    ]);
  });
});
