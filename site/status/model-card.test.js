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
let renderAssumptionEdge;
let renderAssumptionCoverage;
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
  ({ renderAssumptionEdge } = await import("./assumption-edge.js"));
  ({ renderAssumptionCoverage } = await import("./assumption-coverage.js"));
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

  // Object assumptions with watch and breaks show Watch it break link and test code, while plain objects render text only.
  it("renders Watch it break link and breaks test alongside structured assumptions", () => {
    const section = renderAssumptionList([
      "Plain string assumption.",
      { text: "Plain object assumption.", breaks: null, watch: null },
      {
        text: "Small swings only.",
        breaks: "world_tests::pendulum_large_angle",
        watch: "demos/physics/#preset=pendulum&angle=90",
      },
      { text: "Breaks only.", breaks: "collide_tests::fast_ball", watch: null },
      { text: "Watch only.", breaks: null, watch: "demos/physics/#preset=chain" },
    ]);
    const items = findAll(section, "li");
    assert.equal(items.length, 5);
    assert.equal(items[0].className, "");
    assert.equal(items[1].className, "");
    assert.equal(text(items[1]), "Plain object assumption.");
    assert.equal(items[2].className, "assumption-with-edge");
    const links = findAll(items[2], "a");
    assert.equal(links.length, 1);
    assert.equal(text(links[0]), "Watch it break");
    assert.equal(links[0].attributes.href, "../demos/physics/#preset=pendulum&angle=90");
    const codes = findAll(items[2], "code");
    assert.equal(codes.length, 1);
    assert.equal(text(codes[0]), "world_tests::pendulum_large_angle");
    assert.equal(findAll(items[3], "a").length, 0);
    assert.equal(text(findAll(items[3], "code")[0]), "collide_tests::fast_ball");
    assert.equal(findAll(items[4], "code").length, 0);
    assert.equal(findAll(items[4], "a")[0].attributes.href, "../demos/physics/#preset=chain");
  });
});

describe("renderAssumptionEdge", () => {
  // Returns null when neither breaks nor watch is present.
  it("returns null without breaks or watch", () => {
    assert.equal(renderAssumptionEdge({ text: "Plain" }), null);
    assert.equal(renderAssumptionEdge(null), null);
  });

  // Joins the Watch it break link and breaks test code with a middot separator when both exist.
  it("renders link and code together when both watch and breaks exist", () => {
    const span = renderAssumptionEdge({
      breaks: "world_tests::pendulum_large_angle",
      watch: "demos/physics/#preset=pendulum&angle=90",
    });
    assert.equal(span.className, "assumption-edge");
    assert.equal(text(span), "Watch it break · world_tests::pendulum_large_angle");
  });
});

describe("renderAssumptionCoverage", () => {
  // Renders the overall assumption coverage paragraph when assumptions exist.
  it("renders coverage paragraph from report totals", () => {
    const p = renderAssumptionCoverage({
      totals: { assumptionsWithBreaks: 8, assumptionsTotal: 615 },
    });
    assert.equal(p.tagName, "p");
    assert.equal(p.className, "assumption-coverage");
    assert.equal(text(p), "Assumptions with a breaks test: 8 of 615");
  });

  // Returns null when the report contains no assumptions.
  it("returns null when there are no assumptions", () => {
    assert.equal(renderAssumptionCoverage({ capabilities: [] }), null);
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
