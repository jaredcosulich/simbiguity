import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  formatKb,
  isWasmTourData,
  loadWasmTour,
  renderWasmTour,
  shouldFocusWasmTour,
  wasmTourUrl,
} from "./wasm-tour-section.js";

const SAMPLE_TOUR = {
  measuredAt: "2026-12-23",
  variant: "simd",
  demoCount: 2,
  tour: {
    slugs: ["glaciers", "lava"],
    steps: [
      {
        slug: "glaciers",
        title: "Glaciers",
        coldGzipBytes: 105_000,
        incrementalGzipBytes: 105_000,
        savedByCacheGzipBytes: 0,
        cumulativeGzipBytes: 105_000,
        downloadedFiles: ["simbiguity_frame_wasm.simd.wasm", "simbiguity_glaciers_wasm.simd.wasm"],
        cachedFiles: [],
      },
      {
        slug: "lava",
        title: "Lava",
        coldGzipBytes: 91_000,
        incrementalGzipBytes: 91_000,
        savedByCacheGzipBytes: 0,
        cumulativeGzipBytes: 196_000,
        downloadedFiles: ["simbiguity_lava_wasm.simd.wasm"],
        cachedFiles: [],
      },
    ],
    totalGzipBytes: 196_000,
    uncachedGzipBytes: 196_000,
    savedBySharingGzipBytes: 0,
    uniqueFileCount: 3,
  },
  demos: [
    {
      slug: "glaciers",
      title: "Glaciers",
      files: [
        { simdFile: "simbiguity_frame_wasm.simd.wasm" },
        { simdFile: "simbiguity_glaciers_wasm.simd.wasm" },
      ],
      coldRawBytes: 260_000,
      coldGzipBytes: 105_000,
      renderCodeBytes: 100_000,
    },
    {
      slug: "lava",
      title: "Lava",
      files: [{ simdFile: "simbiguity_lava_wasm.simd.wasm" }],
      coldRawBytes: 210_000,
      coldGzipBytes: 91_000,
      renderCodeBytes: 115_000,
    },
  ],
};

class FakeNode {
  constructor(tag) {
    this.tagName = tag.toUpperCase();
    this.className = "";
    this.attrs = {};
    this.children = [];
  }
  setAttribute(k, v) {
    this.attrs[k] = String(v);
  }
  append(child) {
    this.children.push(child);
  }
}

function makeFakeDocument() {
  return {
    createElement(tag) {
      return new FakeNode(tag);
    },
    createTextNode(text) {
      return { text };
    },
  };
}

describe("wasm-tour-section", () => {
  // Resolves safe wasmTour query overrides and falls back to wasm-tour.json for unsafe or missing inputs.
  it("resolves wasmTour URL query override safely", () => {
    assert.equal(wasmTourUrl(""), "wasm-tour.json");
    assert.equal(wasmTourUrl("?wasmTour=fixtures/tour.json"), "fixtures/tour.json");
    assert.equal(wasmTourUrl("?wasmTour=https://evil.test/x.json"), "wasm-tour.json");
  });

  // Detects ?view=wasm-tour and #wasm-tour focus triggers case-insensitively.
  it("detects wasm-tour focus via query param or hash", () => {
    assert.equal(shouldFocusWasmTour("?view=wasm-tour", ""), true);
    assert.equal(shouldFocusWasmTour("", "#wasm-tour"), true);
    assert.equal(shouldFocusWasmTour("?view=benchmarks", "#realism"), false);
  });

  // Validates tour JSON shape and formats byte counts cleanly as decimal KB.
  it("validates payload schema and formats byte counts", () => {
    assert.equal(isWasmTourData(SAMPLE_TOUR), true);
    assert.equal(isWasmTourData(null), false);
    assert.equal(isWasmTourData({ demos: [] }), false);
    assert.equal(formatKb(105_400), "105.4 KB");
    assert.equal(formatKb(null), "—");
    assert.equal(formatKb(Number.NaN), "—");
  });

  // Loads and validates JSON from fetchFn and returns null on HTTP error, invalid JSON, or rejection.
  it("loads valid tour data and returns null on errors", async () => {
    const ok = await loadWasmTour("wasm-tour.json", async () => ({
      ok: true,
      json: async () => SAMPLE_TOUR,
    }));
    assert.deepEqual(ok, SAMPLE_TOUR);

    assert.equal(await loadWasmTour("wasm-tour.json", async () => ({ ok: false })), null);
    assert.equal(
      await loadWasmTour("wasm-tour.json", async () => ({ ok: true, json: async () => ({}) })),
      null,
    );
    assert.equal(
      await loadWasmTour("wasm-tour.json", async () => {
        throw new Error("network");
      }),
      null,
    );
  });

  // Renders intro, summary stats, ten-demo tour table, and per-demo table when valid data is provided.
  it("renders summary strip tour steps table and per-demo table", () => {
    const prevDoc = globalThis.document;
    const prevNode = globalThis.Node;
    globalThis.document = makeFakeDocument();
    globalThis.Node = FakeNode;
    try {
      assert.deepEqual(renderWasmTour(null), []);
      const nodes = renderWasmTour(SAMPLE_TOUR);
      assert.equal(nodes.length, 6);
      assert.equal(nodes[3].className, "wasm-tour-steps");
      assert.equal(nodes[5].className, "wasm-tour-demos");
    } finally {
      globalThis.document = prevDoc;
      globalThis.Node = prevNode;
    }
  });
});
