import { describe, it, before } from "node:test";
import assert from "node:assert/strict";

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

const SAMPLE_REALISM = [
  {
    slug: "walk",
    title: "Walkable worlds",
    flip: 0.1104,
    floorFlip: 0.15,
    clipped: 0.0,
    crushed: 0.0,
    untextured: 1.0,
    lightsWithoutShadow: 0,
    floatingObjects: 0,
    luminanceMedian: 0.42,
    luminanceInRange: true,
    passed: true,
    liveImage: "realism/walk-live.png",
    referenceImage: "realism/walk-ref.png",
    heatmapImage: "realism/walk-flip.png",
  },
  {
    slug: "house",
    title: "Walk Through a House",
    flip: 0.5187,
    floorFlip: 0.56,
    clipped: 0.0,
    crushed: 0.025,
    untextured: 0.75,
    lightsWithoutShadow: 1,
    floatingObjects: 2,
    luminanceMedian: 0.03,
    luminanceInRange: false,
    passed: false,
    liveImage: "realism/house-live.png",
    referenceImage: "realism/house-ref.png",
    heatmapImage: "realism/house-flip.png",
  },
];

let loadRealism;
let formatPercent;
let formatFixed;
let formatFlip;
let formatDetailEnergy;
let formatTemporalStability;
let formatCgFlags;
let renderRealismTable;
let renderRealismComparisons;
let renderRealismSummary;
let renderRealism;
let shouldFocusRealism;
let summarizeRealismBoard;
let selectStatusSections;

before(async () => {
  globalThis.Node = FakeNode;
  globalThis.document = {
    createElement: (tag) => new FakeElement(tag),
    createTextNode: (t) => new FakeText(t),
  };
  ({
    loadRealism,
    formatPercent,
    formatFixed,
    formatFlip,
    formatDetailEnergy,
    formatTemporalStability,
    formatCgFlags,
    renderRealismTable,
    renderRealismComparisons,
    renderRealismSummary,
    renderRealism,
    shouldFocusRealism,
    summarizeRealismBoard,
    selectStatusSections,
  } = await import("./realism-section.js"));
});

describe("loadRealism", () => {
  // Valid report JSON returns only well-formed realism entries with cache disabled.
  it("returns validated realism entries from report JSON", async () => {
    let captured;
    const fakeFetch = async (url, opts) => {
      captured = { url, opts };
      return {
        ok: true,
        json: async () => ({ realism: [...SAMPLE_REALISM, { slug: "bad", flip: Number.NaN }] }),
      };
    };
    const entries = await loadRealism("status/report.json", fakeFetch);
    assert.deepEqual(entries, SAMPLE_REALISM);
    assert.deepEqual(captured, { url: "status/report.json", opts: { cache: "no-store" } });
  });

  // Network, HTTP, and JSON parse errors degrade cleanly to an empty list.
  it("returns empty array when fetch or JSON fails", async () => {
    assert.deepEqual(
      await loadRealism("report.json", async () => {
        throw new Error("offline");
      }),
      [],
    );
    assert.deepEqual(
      await loadRealism("report.json", async () => ({ ok: false, status: 404 })),
      [],
    );
    assert.deepEqual(
      await loadRealism("report.json", async () => ({ ok: true, json: async () => ({}) })),
      [],
    );
  });
});

describe("realism formatting helpers", () => {
  // Numeric helpers format finite values cleanly and show an em-dash for missing numbers.
  it("formats percentages fixed numbers and FLIP floor pairs", () => {
    assert.equal(formatPercent(0.125), "12.5%");
    assert.equal(formatPercent(Number.NaN), "—");
    assert.equal(formatFixed(0.1104, 3), "0.110");
    assert.equal(formatFixed(null, 2), "—");
    assert.equal(formatFlip({ flip: 0.1104, floorFlip: 0.15 }), "0.110 (≤ 0.15)");
    assert.equal(formatFlip({ flip: 0.1104, floorFlip: null }), "0.110");
  });
});

describe("renderRealism", () => {
  // Missing or empty realism lists omit the section rather than rendering an empty table.
  it("returns empty array for empty or non-array inputs", () => {
    assert.deepEqual(renderRealism([]), []);
    assert.deepEqual(renderRealism(null), []);
  });

  // Valid realism entries render the heading, score table with Pass/Fail pills, and side-by-side comparisons.
  it("renders realism table rows and side by side comparisons", () => {
    const nodes = renderRealism(SAMPLE_REALISM);
    const headings = findAll(nodes, "h2");
    assert.equal(headings.length, 1);
    assert.equal(headings[0].attributes.id, "realism");
    assert.equal(text(headings[0]), "Realism");

    const rows = findAll(findAll(nodes, "tbody"), "tr");
    assert.equal(rows.length, 2);
    assert.equal(rows[0].className, "");
    assert.equal(rows[1].className, "failed");
    assert.deepEqual(
      findAll(rows[0], "td").map(text),
      ["Walkable worlds", "0.110 (≤ 0.15)", "0.0%", "0.0%", "100.0%", "0", "0", "0.42", "Pass"],
    );
    assert.deepEqual(
      findAll(rows[1], "td").map(text),
      ["Walk Through a House", "0.519 (≤ 0.56)", "0.0%", "2.5%", "75.0%", "1", "2", "0.03 !", "Fail"],
    );

    const details = findAll(nodes, "details");
    assert.equal(details.length, 2);
    assert.equal(details[0].attributes.open, "");
    assert.equal(details[1].attributes.open, "");
    const imgs = findAll(details[1], "img");
    assert.equal(imgs.length, 3);
    assert.equal(imgs[0].attributes.src, "realism/house-live.png");
    assert.equal(imgs[1].attributes.src, "realism/house-ref.png");
    assert.equal(imgs[2].attributes.src, "realism/house-flip.png");
  });

  // Custom demoBase and imageBase prefixes allow the landing page to reuse the same builders.
  it("applies custom demoBase and imageBase prefixes", () => {
    const table = renderRealismTable(SAMPLE_REALISM, { demoBase: "demos/" });
    const links = findAll(table, "a");
    assert.equal(links[0].attributes.href, "demos/walk/");

    const comparisons = renderRealismComparisons(SAMPLE_REALISM, { imageBase: "status/" });
    const imgs = findAll(comparisons, "img");
    assert.equal(imgs[0].attributes.src, "status/realism/walk-live.png");

    const withoutImages = renderRealismComparisons([{ ...SAMPLE_REALISM[0], liveImage: null }]);
    assert.equal(withoutImages, null);
  });

  // Extended detail-energy, temporal-stability, and CG plausibility fields render extra board columns and open forest comparison by default.
  it("renders extended detail stability and CG plausibility columns when present", () => {
    assert.equal(formatDetailEnergy({ detailEnergy: 0.042, floorDetailEnergy: 0.1 }), "0.042 (≤ 0.10)");
    assert.equal(formatDetailEnergy({}), "—");
    assert.equal(formatTemporalStability({ temporalStability: 0.0012, floorTemporalStability: 0.01 }), "0.0012 (≤ 0.010)");
    assert.equal(formatTemporalStability({}), "—");
    assert.equal(formatCgFlags({ cgFlags: ["unlit", "tiling"] }), "unlit, tiling");
    assert.equal(formatCgFlags({ cgFlags: [] }), "clean");

    const extended = [
      {
        ...SAMPLE_REALISM[0],
        slug: "forest",
        title: "3D Forest",
        detailEnergy: 0.055,
        floorDetailEnergy: 0.12,
        temporalStability: 0.0021,
        floorTemporalStability: 0.015,
        cgFlags: ["constant-ambient"],
        referenceWidth: 1280,
        referenceHeight: 720,
      },
    ];
    const nodes = renderRealism(extended);
    const headers = findAll(findAll(nodes, "thead"), "th").map(text);
    assert.ok(headers.includes("Detail"));
    assert.ok(headers.includes("Stability"));
    assert.ok(headers.includes("CG checks"));

    const cells = findAll(findAll(nodes, "tbody"), "td").map(text);
    assert.equal(cells[2], "0.055 (≤ 0.12)");
    assert.equal(cells[3], "0.0021 (≤ 0.015)");
    assert.equal(cells[4], "constant-ambient");

    const details = findAll(nodes, "details");
    assert.equal(details[0].attributes.open, "");
    assert.match(text(findAll(details[0], "summary")[0]), /detail 0\.055 @ 1280×720/);
  });
});

describe("realism board focus summary and section ordering", () => {
  // shouldFocusRealism recognizes view=realism query and #realism hash while returning false otherwise.
  it("detects realism focus from search query or hash", () => {
    assert.equal(shouldFocusRealism("?view=realism", ""), true);
    assert.equal(shouldFocusRealism("?report=fixtures/a.json&view=realism", ""), true);
    assert.equal(shouldFocusRealism("", "#realism"), true);
    assert.equal(shouldFocusRealism("?view=scorecard", "#scorecard"), false);
    assert.equal(shouldFocusRealism("", ""), false);
  });

  // summarizeRealismBoard and renderRealismSummary compute passing, failing, and worst FLIP stats accurately.
  it("summarizes passing and failing realism boards cleanly", () => {
    const mixed = summarizeRealismBoard(SAMPLE_REALISM);
    assert.deepEqual(mixed, { total: 2, passing: 1, failing: 1, worstFlip: 0.5187 });
    const failSummary = renderRealismSummary(SAMPLE_REALISM);
    assert.match(text(failSummary), /1 of 2 floors failing/);
    assert.match(text(failSummary), /2 3D demos scored/);
    assert.match(text(failSummary), /worst FLIP 0\.519/);

    const allPassing = [SAMPLE_REALISM[0]];
    assert.deepEqual(summarizeRealismBoard(allPassing), {
      total: 1,
      passing: 1,
      failing: 0,
      worstFlip: 0.1104,
    });
    const passSummary = renderRealismSummary(allPassing);
    assert.match(text(passSummary), /1 \/ 1 floors passing/);
  });

  // selectStatusSections prioritizes wasmTour, realism, or scorecard first when focused and keeps default order otherwise.
  it("orders status sections for realism focus scorecard focus and default views", () => {
    const blocks = {
      header: "H",
      capabilities: "C",
      scorecard: "S",
      inputLatency: "L",
      realism: "R",
      validation: "V",
      bench: "B",
      wasmTour: "W",
      crates: "K",
      tests: "T",
    };
    assert.deepEqual(selectStatusSections(blocks, { focusWasmTour: true }), [
      "H",
      "W",
      "B",
      "S",
      "L",
      "R",
      "C",
      "V",
      "K",
      "T",
    ]);
    assert.deepEqual(selectStatusSections(blocks, { focusRealism: true }), [
      "H",
      "R",
      "S",
      "L",
      "C",
      "V",
      "B",
      "W",
      "K",
      "T",
    ]);
    assert.deepEqual(selectStatusSections(blocks, { focusLatency: true }), [
      "H",
      "L",
      "S",
      "R",
      "C",
      "V",
      "B",
      "W",
      "K",
      "T",
    ]);
    assert.deepEqual(selectStatusSections(blocks, { focusScorecard: true }), [
      "H",
      "S",
      "L",
      "R",
      "C",
      "V",
      "B",
      "W",
      "K",
      "T",
    ]);
    assert.deepEqual(selectStatusSections(blocks), [
      "H",
      "C",
      "S",
      "L",
      "R",
      "V",
      "B",
      "W",
      "K",
      "T",
    ]);
  });
});
