import { describe, it, before } from "node:test";
import assert from "node:assert/strict";

/** Just enough of the DOM for el: elements, text nodes, attributes. */
class FakeNode {}
class FakeText extends FakeNode {
  constructor(text) {
    super();
    this.textContent = text;
  }
}
class FakeElement extends FakeNode {
  constructor(tag) {
    super();
    this.tagName = tag;
    this.className = "";
    this.attributes = {};
    this.children = [];
  }
  setAttribute(k, v) {
    this.attributes[k] = String(v);
  }
  append(child) {
    this.children.push(child);
  }
}

/** All the text inside a node, in order. */
function text(node) {
  if (Array.isArray(node)) return node.map(text).join("");
  if (node instanceof FakeText) return node.textContent;
  return node.children.map(text).join("");
}

/** Every element with this tag inside a node, depth first. */
function findAll(node, tag) {
  if (Array.isArray(node)) return node.flatMap((n) => findAll(n, tag));
  if (!(node instanceof FakeElement)) return [];
  const here = node.tagName === tag ? [node] : [];
  return here.concat(node.children.flatMap((c) => findAll(c, tag)));
}

let renderCardSection;
let renderModelLine;
let renderAssumptionList;
let renderValidRange;
let renderReferenceList;
let renderModelCard;

before(async () => {
  globalThis.Node = FakeNode;
  globalThis.document = {
    createElement: (tag) => new FakeElement(tag),
    createTextNode: (t) => new FakeText(t),
  };
  ({ renderCardSection } = await import("./card-section.js"));
  ({ renderModelLine } = await import("./model-line.js"));
  ({ renderAssumptionList } = await import("./assumption-list.js"));
  ({ renderValidRange } = await import("./valid-range.js"));
  ({ renderReferenceList } = await import("./reference-list.js"));
  ({ renderModelCard } = await import("./model-card.js"));
});

const REFS = [
  { title: "OpenStax 15.4 Pendulums", url: "https://openstax.org/x" },
  { title: "Feynman Lectures I-21", url: "https://www.feynmanlectures.caltech.edu/I_21.html" },
];

describe("renderCardSection", () => {
  // A section is a small heading followed by the body it was given.
  it("puts a heading before the body", () => {
    const [heading, body] = renderCardSection("Assumptions", "the body");
    assert.equal(heading.tagName, "h5");
    assert.equal(text(heading), "Assumptions");
    assert.equal(body, "the body");
  });
});

describe("renderModelLine", () => {
  // The model reads as a labelled line: "Model" then the model itself.
  it("labels the model", () => {
    const p = renderModelLine("A point mass on a rigid rod.");
    assert.equal(p.className, "model");
    assert.equal(p.children[0].className, "label");
    assert.equal(text(p), "ModelA point mass on a rigid rod.");
  });
});

describe("renderAssumptionList", () => {
  // Each assumption becomes one bullet under an Assumptions heading.
  it("lists one bullet per assumption", () => {
    const section = renderAssumptionList(["No air resistance.", "The rod never stretches."]);
    assert.equal(text(section[0]), "Assumptions");
    assert.deepEqual(findAll(section, "li").map(text), ["No air resistance.", "The rod never stretches."]);
  });

  // No assumptions, or none given, renders nothing rather than an empty heading.
  it("renders no assumptions section when empty", () => {
    assert.equal(renderAssumptionList([]), null);
    assert.equal(renderAssumptionList(undefined), null);
  });
});

describe("renderValidRange", () => {
  // The valid range is a paragraph under its own heading.
  it("shows the range under a heading", () => {
    const section = renderValidRange("Any amplitude.");
    assert.equal(text(section[0]), "Valid range");
    assert.equal(text(section[1]), "Any amplitude.");
  });

  // A card with no stated range leaves the section out.
  it("renders nothing when unstated", () => {
    assert.equal(renderValidRange(null), null);
    assert.equal(renderValidRange(""), null);
  });
});

describe("renderReferenceList", () => {
  // References are a numbered list of links that open in a new tab safely.
  it("links each reference by title", () => {
    const section = renderReferenceList(REFS);
    assert.equal(text(section[0]), "References");
    const links = findAll(section, "a");
    assert.deepEqual(links.map(text), ["OpenStax 15.4 Pendulums", "Feynman Lectures I-21"]);
    assert.deepEqual(links[0].attributes, { href: "https://openstax.org/x", target: "_blank", rel: "noopener" });
    assert.equal(findAll(section, "ol")[0].className, "references");
  });

  // No references renders nothing.
  it("renders no references section when empty", () => {
    assert.equal(renderReferenceList([]), null);
  });
});

describe("renderModelCard", () => {
  // A full card shows the model, then a disclosure whose summary counts what is inside.
  it("composes the model line and the details", () => {
    const card = renderModelCard({
      model: "A point mass on a rigid rod.",
      assumptions: ["No air resistance."],
      validRange: "Any amplitude.",
      references: REFS,
    });
    assert.equal(card.className, "model-card");
    assert.equal(text(findAll(card, "summary")[0]), "1 assumption · valid range · 2 references");
    assert.deepEqual(findAll(card, "h5").map(text), ["Assumptions", "Valid range", "References"]);
  });

  // A model with nothing to expand shows no empty disclosure.
  it("omits the details when there is nothing to expand", () => {
    const card = renderModelCard({ model: "m", assumptions: [], references: [] });
    assert.equal(findAll(card, "details").length, 0);
    assert.equal(text(card), "Modelm");
  });

  // A capability with no model gets no card at all.
  it("renders no card without a model", () => {
    assert.equal(renderModelCard({ name: "x" }), null);
  });
});
