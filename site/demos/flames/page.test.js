import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { fillSelect, showReadouts, showScene } from "./page.js";

/** A plain-object element that records what the page does to it. */
function fakeElement(extra = {}) {
  return {
    style: {},
    attributes: {},
    dataset: {},
    hidden: false,
    textContent: "",
    children: [],
    setAttribute(name, value) {
      this.attributes[name] = value;
    },
    appendChild(child) {
      this.children.push(child);
    },
    replaceChildren(...children) {
      this.children = children;
    },
    ...extra,
  };
}

/** Runs `fn` with a `document` holding the given elements by id and by selector. */
function withFakeDocument({ ids = {}, selectors = {} }, fn) {
  const real = globalThis.document;
  globalThis.document = {
    getElementById: (id) => (ids[id] ??= fakeElement()),
    querySelectorAll: (selector) => selectors[selector] ?? [],
    createElement: (tag) => fakeElement({ tag }),
  };
  try {
    return fn(ids);
  } finally {
    globalThis.document = real;
  }
}

const lamp = {
  time: "5 s",
  lit: true,
  axes: "Light given",
  secondAxes: "Heat given",
  colour: "#ffa040",
  door: null,
  wick: 0.6,
  rows: [["Heat given", "174 W"]],
  fuel: { name: "paraffin oil lamp", basis: "fitted", source: "Kerosene" },
};

describe("flames showReadouts", () => {
  // Every readout lands in its element: the time, burning or out, the
  // chart captions, the colour swatch and both tables.
  it("copies the readouts into the page", () => {
    withFakeDocument({}, (ids) => {
      const door = fakeElement();
      const wickLabel = fakeElement({ hidden: true });
      showReadouts(lamp, door, wickLabel);
      assert.equal(ids.time.textContent, "5 s");
      assert.equal(ids.lit.textContent, "burning");
      assert.equal(ids["second-axes"].textContent, "Heat given");
      assert.equal(ids.colour.style.background, "#ffa040");
      assert.equal(ids.flame.children.length, 1);
      assert.equal(ids.sources.children.length, 1);
      assert.equal(wickLabel.hidden, false);
    });
  });

  // A scene without a door hides the door button; a scene with one shows
  // it labelled and pressed when open. The wick picker hides with no wick.
  it("shows the door button only when there is a door", () => {
    withFakeDocument({}, () => {
      const door = fakeElement();
      showReadouts(lamp, door, fakeElement());
      assert.equal(door.hidden, true);
      const wickLabel = fakeElement();
      showReadouts({ ...lamp, door: "open", wick: null }, door, wickLabel);
      assert.equal(door.hidden, false);
      assert.equal(door.textContent, "Door open");
      assert.equal(door.attributes["aria-pressed"], "true");
      assert.equal(wickLabel.hidden, true);
    });
  });
});

describe("flames showScene", () => {
  // Only the chosen scene's tab is selected and only its description shows.
  it("marks the chosen tab and shows its description", () => {
    const tabs = ["evening", "door"].map((scene) => fakeElement({ dataset: { scene } }));
    const abouts = ["evening", "door"].map((about) => fakeElement({ dataset: { about } }));
    withFakeDocument({ selectors: { "[data-scene]": tabs, "[data-about]": abouts } }, () => {
      showScene("door");
    });
    assert.deepEqual(
      tabs.map((t) => t.attributes["aria-selected"]),
      ["false", "true"],
    );
    assert.deepEqual(
      abouts.map((p) => p.hidden),
      [true, false],
    );
  });
});

describe("flames fillSelect", () => {
  // Each choice becomes an option whose value is the setting as text and
  // whose text is its label, replacing whatever was there.
  it("fills a picker with one option per choice", () => {
    const select = fakeElement({ children: ["old"] });
    withFakeDocument({}, () => {
      fillSelect(select, [
        { value: 0.2, label: "20 %" },
        { value: 1, label: "100 %" },
      ]);
    });
    assert.deepEqual(
      select.children.map((o) => [o.tag, o.value, o.textContent]),
      [
        ["option", "0.2", "20 %"],
        ["option", "1", "100 %"],
      ],
    );
  });
});
