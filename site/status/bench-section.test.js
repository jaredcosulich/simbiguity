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

let formatHistorySummary;
let formatMs;
let formatRatio;
let formatSpeedup;
let groupDemoVariants;
let isBenchEntry;
let isBrowserDemoEntry;
let isColdLoadEntry;
let loadBench;
let partitionBenchEntries;
let renderBench;
let shouldFocusBenchmarks;
let formatColdLoadDeltaPct;
let renderColdLoadTable;
let hasPressureSolverComparison;
let formatPressureSolverDelta;
let renderPressureSolverTable;

before(async () => {
  globalThis.Node = FakeNode;
  globalThis.document = {
    createElement: (tag) => new FakeElement(tag),
    createTextNode: (t) => new FakeText(t),
  };
  ({
    formatHistorySummary,
    formatMs,
    formatRatio,
    formatSpeedup,
    groupDemoVariants,
    isBenchEntry,
    isBrowserDemoEntry,
    isColdLoadEntry,
    loadBench,
    partitionBenchEntries,
    renderBench,
    shouldFocusBenchmarks,
  } = await import("./bench-section.js"));
  ({ formatColdLoadDeltaPct, renderColdLoadTable } = await import("./cold-load-table.js"));
  ({
    hasPressureSolverComparison,
    formatPressureSolverDelta,
    renderPressureSolverTable,
  } = await import("./pressure-solver-table.js"));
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

  // Mixed native and browser-demo entries render a paired SIMD vs scalar demo table alongside the native table.
  it("renders per-demo step encode frame and SIMD vs scalar columns alongside native benchmarks", () => {
    const mixed = [
      ...SAMPLE_BENCH,
      {
        kind: "browser-demo",
        slug: "flagship-room",
        variant: "scalar",
        name: "flagship-room",
        medianUs: 8400,
        p95Us: 12100,
        stepP50: 2.4,
        stepP99: 4.1,
        encodeP50: 1.8,
        encodeP99: 3.0,
        frameP50: 8.4,
        frameP99: 12.1,
        ratio: 1.45,
        browser: "Chromium 130",
        machine: "Linux x64",
      },
      {
        kind: "browser-demo",
        slug: "flagship-room",
        variant: "simd",
        name: "flagship-room (SIMD)",
        medianUs: 5600,
        p95Us: 8200,
        stepP50: 1.6,
        stepP99: 2.8,
        encodeP50: 1.4,
        encodeP99: 2.2,
        frameP50: 5.6,
        frameP99: 8.2,
        ratio: 0.95,
        browser: "Chromium 130",
        machine: "Linux x64",
        history: [
          { recordedAt: "2026-12-16T10:00:00Z", frameP50: 6.1, stepP50: 1.8, ratio: 1.05 },
          { recordedAt: "2026-12-17T10:00:00Z", frameP50: 5.6, stepP50: 1.6, ratio: 0.95 },
        ],
      },
    ];
    const nodes = renderBench(mixed);
    const tables = findAll(nodes, "table");
    assert.equal(tables.length, 2);
    assert.equal(tables[0].className, "bench bench-demos");

    const demoRows = findAll(findAll(tables[0], "tbody"), "tr");
    assert.equal(demoRows.length, 1);
    const cells = findAll(demoRows[0], "td");
    assert.deepEqual(
      cells.slice(0, 11).map(text),
      ["flagship-room", "1.60", "2.80", "1.40", "2.20", "5.60", "8.20", "8.40", "5.60", "1.50×", "0.95×"],
    );
    const historyDetails = findAll(cells[11], "details");
    assert.equal(historyDetails.length, 1);
    assert.equal(text(findAll(cells[11], "summary")[0]), "2 runs (1.05× → 0.95×)");
    assert.equal(findAll(cells[11], "li").length, 2);

    const nativeRows = findAll(findAll(tables[1], "tbody"), "tr");
    assert.equal(nativeRows.length, 2);
  });

  // A fast browser demo with zero millisecond stepP50 is still classified as a browser demo, not a native entry.
  it("classifies zero-ms browser demo entries as demos rather than native benchmarks", () => {
    const zeroStepDemo = {
      kind: "browser-demo",
      slug: "hello-circuit",
      variant: "scalar",
      name: "hello-circuit",
      medianUs: 250,
      p95Us: 500,
      stepP50: 0,
      stepP99: 0,
      encodeP50: 0,
      encodeP99: 0,
      frameP50: 0.25,
      frameP99: 0.5,
      ratio: 0.12,
    };
    assert.equal(isBrowserDemoEntry(zeroStepDemo), true);
    assert.equal(isBenchEntry(zeroStepDemo), true);
    const { native, demos } = partitionBenchEntries([zeroStepDemo]);
    assert.equal(native.length, 0);
    assert.equal(demos.length, 1);
  });
});

describe("bench-section helpers", () => {
  // groupDemoVariants pairs scalar and SIMD entries by slug even when inferred from the name suffix.
  it("groups scalar and SIMD variants by slug", () => {
    const groups = groupDemoVariants([
      { name: "sea", stepP50: 2.0 },
      { name: "sea (SIMD)", stepP50: 1.2 },
      { name: "landscape", slug: "landscape", variant: "scalar", stepP50: 3.1 },
    ]);
    assert.equal(groups.length, 2);
    assert.equal(groups[0].slug, "sea");
    assert.ok(groups[0].scalar);
    assert.ok(groups[0].simd);
    assert.equal(groups[1].slug, "landscape");
    assert.equal(groups[1].simd, null);
  });

  // formatMs, formatRatio and formatSpeedup render fixed-precision numbers and em-dash fallbacks cleanly.
  it("formats millisecond ratio and speedup cells with em-dash fallbacks", () => {
    assert.equal(formatMs(1.234), "1.23");
    assert.equal(formatMs(0), "0.00");
    assert.equal(formatMs(null), "—");
    assert.equal(formatMs(Number.NaN), "—");

    assert.equal(formatRatio(2.5), "2.50×");
    assert.equal(formatRatio(undefined), "—");

    assert.equal(formatSpeedup(10, 5), "2.00×");
    assert.equal(formatSpeedup(10, 0), "—");
    assert.equal(formatSpeedup(null, 5), "—");

    assert.equal(formatHistorySummary([]), "—");
    assert.equal(formatHistorySummary([{ ratio: 1.25 }]), "1 run (1.25×)");
    assert.equal(formatHistorySummary([{ ratio: 1.5 }, { ratio: 1.1 }]), "2 runs (1.50× → 1.10×)");
  });

  // Cold-load rows partition separately, render the before/after Time to first picture table, and focus Benchmarks via ?view=benchmarks or #benchmarks.
  it("renders cold-load first picture rows and detects benchmarks focus URL", () => {
    const coldRows = [
      {
        kind: "cold-load",
        name: "All demos (median)",
        slug: "all-demos-median",
        latencyMs: 40,
        beforeMs: 1100,
        afterMs: 740,
      },
      {
        kind: "cold-load",
        name: "Glaciers",
        slug: "glaciers",
        latencyMs: 40,
        beforeMs: 1109,
        afterMs: 750,
      },
    ];
    assert.equal(isColdLoadEntry(coldRows[0]), true);
    assert.equal(isColdLoadEntry({ name: "native", medianUs: 1, p95Us: 2 }), false);
    assert.equal(isBenchEntry(coldRows[0]), true);
    assert.equal(isBrowserDemoEntry(coldRows[0]), false);

    assert.equal(formatColdLoadDeltaPct(1000, 750), "−25.0%");
    assert.equal(formatColdLoadDeltaPct(1000, 1050), "+5.0%");
    assert.equal(formatColdLoadDeltaPct(0, 100), "—");

    const partitioned = partitionBenchEntries([...SAMPLE_BENCH, ...coldRows]);
    assert.equal(partitioned.coldLoad.length, 2);
    assert.equal(partitioned.native.length, 2);
    assert.equal(partitioned.demos.length, 0);

    const nodes = renderBench([...SAMPLE_BENCH, ...coldRows]);
    const tables = findAll(nodes, "table");
    assert.equal(tables.length, 2);
    assert.equal(tables[0].className, "bench bench-load");
    const trs = findAll(findAll(tables[0], "tbody"), "tr");
    assert.equal(trs.length, 2);
    assert.deepEqual(
      findAll(trs[0], "td").map(text),
      ["All demos (median)", "1100.00", "740.00", "360.00", "−32.7%"],
    );

    const spaced = renderColdLoadTable(coldRows, true);
    assert.equal(findAll(spaced, "table")[0].attributes.style, "margin-top: 1rem");

    assert.equal(shouldFocusBenchmarks("?view=benchmarks", ""), true);
    assert.equal(shouldFocusBenchmarks("", "#benchmarks"), true);
    assert.equal(shouldFocusBenchmarks("?view=scorecard", ""), false);
  });
});

describe("hasPressureSolverComparison", () => {
  // Returns true only when both the CG baseline and SparseLu factor+solve entries are present.
  it("detects when both required pressure-solver rows exist", () => {
    assert.equal(
      hasPressureSolverComparison([
        { name: "poisson_cg_mic0_10_cubed", medianUs: 370, p95Us: 410 },
        { name: "poisson_sparselu_10_cubed", medianUs: 7000, p95Us: 8400 },
      ]),
      true,
    );
  });

  // Returns false for null, non-array, empty, or partial entry lists.
  it("returns false for absent or partial solver inputs", () => {
    assert.equal(hasPressureSolverComparison(null), false);
    assert.equal(hasPressureSolverComparison([]), false);
    assert.equal(
      hasPressureSolverComparison([{ name: "poisson_cg_mic0_10_cubed", medianUs: 370, p95Us: 410 }]),
      false,
    );
    assert.equal(
      hasPressureSolverComparison([{ name: "poisson_sparselu_10_cubed", medianUs: 7000, p95Us: 8400 }]),
      false,
    );
  });
});

describe("formatPressureSolverDelta", () => {
  // Formats slower timings as a multiple greater than or equal to 1.00x slower.
  it("formats slower solver timings relative to CG", () => {
    assert.equal(formatPressureSolverDelta(7000, 350), "20.00× slower");
    assert.equal(formatPressureSolverDelta(350, 350), "1.00× slower");
  });

  // Formats faster timings as a multiple faster than CG.
  it("formats faster solver timings relative to CG", () => {
    assert.equal(formatPressureSolverDelta(140, 280), "2.00× faster");
  });

  // Returns an em-dash for zero, negative, non-finite, or missing inputs.
  it("returns em-dash for invalid or non-positive timings", () => {
    assert.equal(formatPressureSolverDelta(0, 350), "—");
    assert.equal(formatPressureSolverDelta(350, 0), "—");
    assert.equal(formatPressureSolverDelta(-10, 350), "—");
    assert.equal(formatPressureSolverDelta(Number.NaN, 350), "—");
    assert.equal(formatPressureSolverDelta(null, 350), "—");
  });
});

describe("renderPressureSolverTable", () => {
  // Renders all three solver rows and the speedup lede when cached solve timing is present.
  it("renders three-row CG vs SparseLu table with cached solve row", () => {
    const entries = [
      { name: "poisson_cg_mic0_10_cubed", medianUs: 370, p95Us: 411.27 },
      { name: "poisson_sparselu_10_cubed", medianUs: 7030, p95Us: 8468.16 },
      { name: "poisson_sparselu_solve_10_cubed", medianUs: 185, p95Us: 211.58 },
    ];
    const nodes = renderPressureSolverTable(entries, false);
    assert.equal(nodes.length, 2);
    assert.ok(text(nodes[0]).includes("19.00× faster than SparseLu factor + solve"));

    const tables = findAll(nodes, "table");
    assert.equal(tables.length, 1);
    assert.equal(tables[0].className, "bench bench-pressure-solver");
    assert.equal(tables[0].attributes.style, undefined);

    const rows = findAll(findAll(tables[0], "tbody"), "tr");
    assert.equal(rows.length, 3);
    assert.deepEqual(
      findAll(rows[0], "td").map(text),
      ["Conjugate gradient (MIC(0))", "370.00", "411.27", "1.00× (baseline)"],
    );
    assert.deepEqual(
      findAll(rows[1], "td").map(text),
      ["SparseLu (factor + solve)", "7030.00", "8468.16", "19.00× slower"],
    );
    assert.deepEqual(
      findAll(rows[2], "td").map(text),
      ["SparseLu (cached solve only)", "185.00", "211.58", "2.00× faster"],
    );
  });

  // Omits the cached solve row when only CG and SparseLu factor+solve rows are present, and applies top margin when spaced.
  it("renders two rows without cached solve and applies spacing attribute", () => {
    const entries = [
      { name: "poisson_cg_mic0_10_cubed", medianUs: 400, p95Us: 450 },
      { name: "poisson_sparselu_10_cubed", medianUs: 6000, p95Us: 7000 },
    ];
    const nodes = renderPressureSolverTable(entries, true);
    const tables = findAll(nodes, "table");
    assert.equal(tables.length, 1);
    assert.equal(tables[0].attributes.style, "margin-top: 1rem");
    const rows = findAll(findAll(tables[0], "tbody"), "tr");
    assert.equal(rows.length, 2);
  });

  // Returns an empty array when baseline rows are missing and integrates cleanly inside renderBench.
  it("returns empty array when absent and renders above native table in renderBench", () => {
    assert.deepEqual(renderPressureSolverTable(SAMPLE_BENCH), []);

    const combined = [
      ...SAMPLE_BENCH,
      { name: "poisson_cg_mic0_10_cubed", medianUs: 369.8, p95Us: 411.27 },
      { name: "poisson_sparselu_10_cubed", medianUs: 7014.47, p95Us: 8468.16 },
    ];
    const nodes = renderBench(combined);
    const tables = findAll(nodes, "table");
    assert.equal(tables.length, 2);
    assert.equal(tables[0].className, "bench bench-pressure-solver");
    assert.equal(tables[1].className, "bench");
  });
});
