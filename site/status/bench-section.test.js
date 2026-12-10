import { describe, it, before } from "node:test";
import assert from "node:assert/strict";

/** Just enough of the DOM for el and renderBench: elements, text nodes, attributes. */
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

const SAMPLE_BENCH = [
  { name: "hello circuit solve", medianUs: 1.39, p95Us: 2.1 },
  { name: "10-resistor ladder", medianUs: 25.53, p95Us: 27.24 },
];

let loadBench;
let renderBench;

before(async () => {
  globalThis.Node = FakeNode;
  globalThis.document = {
    createElement: (tag) => new FakeElement(tag),
    createTextNode: (t) => new FakeText(t),
  };
  ({ loadBench, renderBench } = await import("./bench-section.js"));
});

describe("loadBench", () => {
  // Valid benchmark JSON arrays are returned as-is and requested with cache disabled.
  it("returns validated entries on a valid JSON response", async () => {
    let captured;
    const fakeFetch = async (url, opts) => {
      captured = { url, opts };
      return { ok: true, json: async () => SAMPLE_BENCH };
    };
    const result = await loadBench("bench.json", fakeFetch);
    assert.deepEqual(result, SAMPLE_BENCH);
    assert.deepEqual(captured, { url: "bench.json", opts: { cache: "no-store" } });
  });

  // A network failure resolves to null instead of throwing and triggering the page error state.
  it("returns null when fetch rejects", async () => {
    const fakeFetch = async () => {
      throw new TypeError("network down");
    };
    assert.equal(await loadBench("bench.json", fakeFetch), null);
  });

  // A non-2xx HTTP status resolves to null so missing bench files degrade cleanly.
  it("returns null on a non-ok HTTP status", async () => {
    const fakeFetch = async () => ({ ok: false, status: 404, json: async () => SAMPLE_BENCH });
    assert.equal(await loadBench("bench.json", fakeFetch), null);
  });

  // An empty or malformed JSON body resolves to null instead of throwing SyntaxError.
  it("returns null when JSON parsing fails", async () => {
    const fakeFetch = async () => ({
      ok: true,
      json: async () => {
        throw new SyntaxError("Unexpected end of JSON input");
      },
    });
    assert.equal(await loadBench("bench.json", fakeFetch), null);
  });

  // Non-array JSON payloads are rejected so downstream table rendering never crashes.
  it("returns null when the parsed payload is not an array", async () => {
    const fakeFetch = async () => ({ ok: true, json: async () => ({ error: "not an array" }) });
    assert.equal(await loadBench("bench.json", fakeFetch), null);
  });

  // Entries missing required fields or with non-finite timings are rejected as unavailable.
  it("returns null when an entry has an invalid shape or non-finite timing", async () => {
    const badPayloads = [
      [null],
      [{ name: 42, medianUs: 1, p95Us: 2 }],
      [{ name: "bad-median", medianUs: Number.NaN, p95Us: 2 }],
      [{ name: "bad-p95", medianUs: 1, p95Us: Number.POSITIVE_INFINITY }],
    ];
    for (const payload of badPayloads) {
      const fakeFetch = async () => ({ ok: true, json: async () => payload });
      assert.equal(await loadBench("bench.json", fakeFetch), null);
    }
  });
});

describe("renderBench", () => {
  // Valid benchmark entries render the Benchmarks heading and a table with one row per entry.
  it("renders the heading and table rows for valid entries", () => {
    const nodes = renderBench(SAMPLE_BENCH);
    const headings = findAll(nodes, "h2");
    assert.equal(headings.length, 1);
    assert.equal(headings[0].attributes.id, "benchmarks");
    assert.equal(text(headings[0]), "Benchmarks");

    const tables = findAll(nodes, "table");
    assert.equal(tables.length, 1);
    assert.equal(tables[0].className, "bench");

    const rows = findAll(findAll(tables[0], "tbody"), "tr");
    assert.equal(rows.length, 2);
    assert.deepEqual(
      findAll(rows[0], "td").map(text),
      ["hello circuit solve", "1.39", "2.1"],
    );
    assert.deepEqual(
      findAll(rows[1], "td").map(text),
      ["10-resistor ladder", "25.53", "27.24"],
    );
  });

  // When bench.json failed to load or parse, the section degrades to an inline unavailable note rather than a page error.
  it("degrades to an inline unavailable note when bench data is null or undefined", () => {
    for (const missing of [null, undefined]) {
      const nodes = renderBench(missing);
      const headings = findAll(nodes, "h2");
      assert.equal(headings.length, 1);
      assert.equal(text(headings[0]), "Benchmarks");
      assert.equal(findAll(nodes, "table").length, 0);

      const note = findAll(nodes, "p").find((p) => p.className === "empty");
      assert.ok(note, "expected inline .empty note");
      assert.equal(text(note), "Benchmarks unavailable.");
      assert.equal(
        findAll(nodes, "p").some((p) => p.className === "error"),
        false,
      );
    }
  });

  // An explicit empty benchmark array omits the section instead of rendering an empty table.
  it("returns an empty array when given an empty benchmark list", () => {
    assert.deepEqual(renderBench([]), []);
  });
});
