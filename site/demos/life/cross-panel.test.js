import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  formatCategoryRowsHtml,
  formatOffspringHtml,
  formatPunnettHtml,
  writeCrossArtifacts,
} from "./cross-panel.js";

const SAMPLE_REPORT = {
  total: 20,
  punnett_rows: ["B", "b"],
  punnett_cols: ["B", "b"],
  punnett_cells: [
    [
      { genotype: "BB", phenotype: "crimson", tone: "dominant" },
      { genotype: "Bb", phenotype: "violet-pink", tone: "intermediate" },
    ],
    [
      { genotype: "Bb", phenotype: "violet-pink", tone: "intermediate" },
      { genotype: "bb", phenotype: "cerulean blue", tone: "recessive" },
    ],
  ],
  categories: [
    {
      phenotype: "crimson",
      tone: "dominant",
      num: 1,
      den: 4,
      expected_frac: 0.25,
      expected_count: 5.0,
      observed: 4,
      observed_frac: 0.2,
    },
    {
      phenotype: "cerulean blue",
      tone: "recessive",
      num: 1,
      den: 4,
      expected_frac: 0.25,
      expected_count: 5.0,
      observed: 6,
      observed_frac: 0.3,
    },
  ],
  sample_preview: [
    { genotype: "Bb", phenotype: "violet-pink", tone: "intermediate" },
    { genotype: "bb", phenotype: "cerulean blue", tone: "recessive" },
  ],
};

describe("formatPunnettHtml", () => {
  // Formats gamete headers and genotype-phenotype cells with CSS tone classes.
  it("builds punnett table header and cell markup", () => {
    const html = formatPunnettHtml(SAMPLE_REPORT);
    assert.ok(html.includes("<th>Gametes</th><th>B</th><th>b</th>"));
    assert.ok(html.includes("cell-recessive"));
    assert.ok(html.includes("<strong>bb</strong><span>cerulean blue</span>"));
  });

  // Handles missing Punnett fields without throwing.
  it("handles empty readout payload gracefully", () => {
    assert.equal(formatPunnettHtml({}), "<thead><tr><th>Gametes</th></tr></thead><tbody></tbody>");
  });
});

describe("formatCategoryRowsHtml", () => {
  // Formats exact rational ratios, expected counts, and observed counts per phenotype.
  it("renders rational ratio expected and observed columns", () => {
    const html = formatCategoryRowsHtml(SAMPLE_REPORT);
    assert.ok(html.includes("<b>1/4</b> (25.0%)"));
    assert.ok(html.includes("cerulean blue"));
    assert.equal(formatCategoryRowsHtml({}), "");
  });
});

describe("formatOffspringHtml", () => {
  // Renders bloom swatches when seeded offspring exist and historical text when preview is empty.
  it("renders seeded swatches and historical fallback copy", () => {
    const vines = formatOffspringHtml(SAMPLE_REPORT, "vines");
    assert.ok(vines.includes("Grown vine blooms (showing first 2 of 20):"));
    assert.ok(vines.includes("cell-recessive"));

    const mendel = formatOffspringHtml({ ...SAMPLE_REPORT, total: 2 }, "mendel");
    assert.ok(mendel.includes("Seeded F2 offspring:"));

    const hist = formatOffspringHtml({ sample_preview: [] }, "mendel");
    assert.ok(hist.includes("5 474 round and 1 850 wrinkled"));
  });
});

describe("writeCrossArtifacts", () => {
  // Hides cross artifacts on ecology scenes and renders all three tables on genetics scenes.
  it("toggles visibility and writes punnett ratio and offspring elements", () => {
    const els = {
      "cross-artifacts": { hidden: false },
      "punnett-table": { innerHTML: "" },
      "ratio-table": { innerHTML: "" },
      "offspring-grid": { innerHTML: "" },
    };
    const doc = { getElementById: (id) => els[id] };

    writeCrossArtifacts(doc, SAMPLE_REPORT, "garden");
    assert.equal(els["cross-artifacts"].hidden, true);
    assert.equal(els["punnett-table"].innerHTML, "");

    writeCrossArtifacts(doc, SAMPLE_REPORT, "vines");
    assert.equal(els["cross-artifacts"].hidden, false);
    assert.ok(els["punnett-table"].innerHTML.includes("cerulean blue"));
    assert.ok(els["ratio-table"].innerHTML.includes("1/4"));
    assert.ok(els["offspring-grid"].innerHTML.includes("Grown vine blooms"));
  });
});
