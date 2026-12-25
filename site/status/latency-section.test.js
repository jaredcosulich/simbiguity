import assert from "node:assert/strict";
import { before, describe, it } from "node:test";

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

function text(node) {
  if (Array.isArray(node)) return node.map(text).join("");
  if (node instanceof FakeText) return node.textContent;
  return node.children.map(text).join("");
}

function findAll(node, tag) {
  if (Array.isArray(node)) return node.flatMap((n) => findAll(n, tag));
  if (!(node instanceof FakeElement)) return [];
  const here = node.tagName === tag ? [node] : [];
  return here.concat(node.children.flatMap((c) => findAll(c, tag)));
}

const SAMPLE_LATENCY = {
  schemaVersion: 1,
  commit: "a3ce963b154e4e0f77aad41535d88f22b4987c91",
  recordedAt: "2026-12-23T00:00:00Z",
  refreshMs: 16.67,
  adapter: {
    renderer: "webgpu",
    description: "Apple Metal (reference Mac)",
    software: false,
  },
  demos: {
    walk: {
      count: 40,
      p50Ms: 21.5,
      p95Ms: 31.2,
      maxMs: 33.4,
      refreshMs: 16.67,
      targetP95Ms: 33.4,
      truthMeanOffsetMs: 4.2,
    },
    "flagship-room": {
      count: 40,
      p50Ms: 33.4,
      p95Ms: 54.0,
      maxMs: 62.5,
      refreshMs: 16.67,
      targetP95Ms: 50.0,
      truthMeanOffsetMs: -1.5,
    },
  },
};

let latencyUrl;
let shouldFocusLatency;
let isInputLatencyData;
let loadInputLatency;
let formatLatencyFrames;
let formatTruthOffset;
let latencyRowStatus;
let renderInputLatency;

before(async () => {
  globalThis.Node = FakeNode;
  globalThis.document = {
    createElement: (tag) => new FakeElement(tag),
    createTextNode: (t) => new FakeText(t),
  };
  ({
    latencyUrl,
    shouldFocusLatency,
    isInputLatencyData,
    loadInputLatency,
    formatLatencyFrames,
    formatTruthOffset,
    latencyRowStatus,
    renderInputLatency,
  } = await import("./latency-section.js"));
});

describe("latencyUrl", () => {
  // Resolves relative ?latency paths while rejecting cross-origin or protocol-relative URLs.
  it("resolves same site relative latency query and falls back safely", () => {
    assert.equal(latencyUrl(""), "input-latency.json");
    assert.equal(latencyUrl("?latency=fixtures/lat.json"), "fixtures/lat.json");
    assert.equal(latencyUrl("?latency=https://evil.example/a.json"), "input-latency.json");
    assert.equal(latencyUrl("?latency=//evil.example/a.json"), "input-latency.json");
  });
});

describe("shouldFocusLatency", () => {
  // Detects latency focus via query parameter, view=latency, or #input-latency / #latency hash.
  it("detects latency focus from query string or hash", () => {
    assert.equal(shouldFocusLatency("", ""), false);
    assert.equal(shouldFocusLatency("?view=latency", ""), true);
    assert.equal(shouldFocusLatency("?latency=fixtures/a.json", ""), true);
    assert.equal(shouldFocusLatency("", "#input-latency"), true);
    assert.equal(shouldFocusLatency("", "#latency"), true);
    assert.equal(shouldFocusLatency("?view=scorecard", "#scorecard"), false);
  });
});

describe("isInputLatencyData", () => {
  // Validates top-level demos map with finite p50Ms, p95Ms, and maxMs fields.
  it("accepts valid latency payloads and rejects invalid shapes", () => {
    assert.equal(isInputLatencyData(SAMPLE_LATENCY), true);
    assert.equal(isInputLatencyData(null), false);
    assert.equal(isInputLatencyData({ demos: [] }), false);
    assert.equal(isInputLatencyData({ demos: {} }), false);
    assert.equal(isInputLatencyData({ demos: { walk: { p50Ms: 10, p95Ms: NaN, maxMs: 20 } } }), false);
  });
});

describe("loadInputLatency", () => {
  // Fetches JSON with cache no-store and degrades to null on HTTP, network, or schema errors.
  it("loads validated latency JSON and returns null on failure", async () => {
    let captured;
    const loaded = await loadInputLatency("input-latency.json", async (url, opts) => {
      captured = { url, opts };
      return { ok: true, json: async () => SAMPLE_LATENCY };
    });
    assert.deepEqual(loaded, SAMPLE_LATENCY);
    assert.deepEqual(captured, { url: "input-latency.json", opts: { cache: "no-store" } });
    assert.equal(await loadInputLatency("x.json", async () => ({ ok: false })), null);
    assert.equal(
      await loadInputLatency("x.json", async () => {
        throw new Error("offline");
      }),
      null,
    );
    assert.equal(
      await loadInputLatency("x.json", async () => ({ ok: true, json: async () => ({ demos: {} }) })),
      null,
    );
  });
});

describe("formatLatencyFrames", () => {
  // Formats millisecond latency divided by refreshMs and returns em-dash for non-finite or non-positive values.
  it("formats frames at refresh rate and guards invalid inputs", () => {
    assert.equal(formatLatencyFrames(33.34, 16.67), "2.0 frames");
    assert.equal(formatLatencyFrames(31.2, 16.67), "1.9 frames");
    assert.equal(formatLatencyFrames(NaN, 16.67), "—");
    assert.equal(formatLatencyFrames(20, 0), "—");
  });
});

describe("formatTruthOffset", () => {
  // Formats positive offsets with a leading plus, negative with minus, and non-finite as em-dash.
  it("formats signed screencast truth offsets cleanly", () => {
    assert.equal(formatTruthOffset(4.24), "+4.2 ms");
    assert.equal(formatTruthOffset(-1.5), "-1.5 ms");
    assert.equal(formatTruthOffset(0), "0.0 ms");
    assert.equal(formatTruthOffset(null), "—");
  });
});

describe("latencyRowStatus", () => {
  // Classifies rows meeting target as passing, over target as failing, and rows without targets as advisory.
  it("evaluates target met over target and advisory statuses", () => {
    assert.deepEqual(latencyRowStatus({ p95Ms: 31.2, targetP95Ms: 33.4 }), {
      cls: "passing",
      label: "Target met",
    });
    assert.deepEqual(latencyRowStatus({ p95Ms: 54.0, targetP95Ms: 50.0 }), {
      cls: "failing",
      label: "Over target",
    });
    assert.deepEqual(latencyRowStatus({ p95Ms: 31.2 }), {
      cls: "untested",
      label: "Advisory",
    });
    assert.deepEqual(latencyRowStatus(null), {
      cls: "untested",
      label: "Advisory",
    });
  });
});

describe("renderInputLatency", () => {
  // Renders heading, metadata bar, and table with numeric cells, truth offset column, and pass/fail rows.
  it("renders input to screen table with truth offset and pass fail status pills", () => {
    assert.deepEqual(renderInputLatency(null), []);
    assert.deepEqual(renderInputLatency({ demos: {} }), []);

    const nodes = renderInputLatency(SAMPLE_LATENCY);
    const headings = findAll(nodes, "h2");
    assert.equal(headings.length, 1);
    assert.equal(headings[0].attributes.id, "input-latency");
    assert.equal(text(headings[0]), "Input to screen");

    const headers = findAll(findAll(nodes, "thead"), "th").map(text);
    assert.deepEqual(headers, ["Demo", "p50", "p95", "Max", "p95 @ refresh", "Target", "Truth offset", "Status"]);

    const rows = findAll(findAll(nodes, "tbody"), "tr");
    assert.equal(rows.length, 2);
    assert.equal(rows[0].className, "");
    assert.equal(rows[1].className, "failed");
    assert.deepEqual(findAll(rows[0], "td").map(text), [
      "Walkable world",
      "21.5 ms",
      "31.2 ms",
      "33.4 ms",
      "1.9 frames",
      "≤ 33.4 ms",
      "+4.2 ms",
      "Target met",
    ]);
    assert.deepEqual(findAll(rows[1], "td").map(text), [
      "Flagship Period Room",
      "33.4 ms",
      "54.0 ms",
      "62.5 ms",
      "3.2 frames",
      "≤ 50.0 ms",
      "-1.5 ms",
      "Over target",
    ]);
  });

  // Omits the Truth offset column when no demo entry supplies a truthMeanOffsetMs measurement.
  it("omits truth offset column when truth data is absent", () => {
    const noTruth = {
      ...SAMPLE_LATENCY,
      demos: {
        walk: { count: 40, p50Ms: 20.0, p95Ms: 30.0, maxMs: 32.0, targetP95Ms: 33.4 },
      },
    };
    const nodes = renderInputLatency(noTruth, { demoBase: "demos/" });
    const headers = findAll(findAll(nodes, "thead"), "th").map(text);
    assert.equal(headers.includes("Truth offset"), false);
    const link = findAll(nodes, "a")[0];
    assert.equal(link.attributes.href, "demos/walk/");
  });
});
