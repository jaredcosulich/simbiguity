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

function entry(overrides) {
  return {
    id: "check",
    crate: "simbiguity-reference",
    title: "Check",
    quantity: "qty",
    unit: "dimensionless",
    published: null,
    dataset: "crates/simbiguity-reference/validation/data/x.csv",
    measured: 0.01,
    error: 0.01,
    metric: "rel_error",
    tolerance: 0.05,
    level: "target",
    kind: "fidelity",
    status: "passed",
    withinTolerance: true,
    references: [{ title: "Author, Paper", year: 2010, url: "https://doi.org/10.1000/x" }],
    proves: "tests/validation::check",
    note: null,
    curve: [],
    ...overrides,
  };
}

const FULL_FIXTURE = [
  entry({
    id: "martin-moyce-1952-surge-front",
    crate: "simbiguity-rivers",
    title: "Martin & Moyce (1952) dam-break surge front",
    quantity: "mean relative front-position error over late-time window (T >= 2.0)",
    dataset: "crates/simbiguity-rivers/validation/data/martin-moyce-1952-surge-front.csv",
    measured: 0.19,
    error: 0.19,
    metric: "rel_error",
    tolerance: 0.25,
    level: "target",
    kind: "observation",
    references: [{ title: "Martin & Moyce", year: 1952, url: "https://doi.org/10.1098/rsta.1952.0006" }],
    note: "Shallow water skips the early vertical-acceleration phase.",
    curve: [
      { x: 0.41, published: 1.11, simulated: 1.72 },
      { x: 2.20, published: 2.56, simulated: 3.10 },
      { x: 3.33, published: 4.11, simulated: 4.80 },
    ],
  }),
  entry({
    id: "anderson-1982-thirteen-fuel-models",
    crate: "simbiguity-wildfire",
    title: "Anderson (1982) 13-model spread-rate table",
    measured: 0.015,
    error: 0.015,
    metric: "rel_error",
    tolerance: 0.05,
    level: "target",
    kind: "fidelity",
  }),
  entry({
    id: "cheney-1998-grassland-ros",
    crate: "simbiguity-wildfire",
    title: "Cheney et al. (1998) Annaburroo grassland ROS",
    published: 1.0,
    unit: "ratio",
    measured: 0.528,
    error: 0.472,
    metric: "ratio",
    tolerance: 2.0,
    level: "advisory",
    kind: "observation",
  }),
  entry({
    id: "comcat-b-value",
    crate: "simbiguity-quakes",
    title: "USGS ComCat SoCal 2019 Gutenberg-Richter b-value",
    published: 1.0,
    measured: 0.9482,
    error: 0.0518,
    metric: "abs_error",
    tolerance: 0.15,
    level: "target",
    kind: "observation",
  }),
  entry({
    id: "ofc-b-vs-comcat",
    crate: "simbiguity-quakes",
    title: "OFC cellular fault b-value vs USGS ComCat",
    measured: 0.10,
    error: 0.10,
    metric: "abs_error",
    tolerance: 0.25,
    level: "advisory",
    kind: "observation",
  }),
  entry({
    id: "usgs-moment-magnitudes",
    crate: "simbiguity-quakes",
    title: "USGS & GCMT named-earthquake moment magnitudes",
    unit: "Mw",
    measured: 0.04975,
    error: 0.04975,
    metric: "abs_error",
    tolerance: 0.05,
    level: "required",
    kind: "fidelity",
  }),
  entry({
    id: "cuffey-paterson-2010-rate-factor",
    crate: "simbiguity-glaciers",
    title: "Cuffey & Paterson (2010) Glen rate factor A(T)",
    measured: 0.0293,
    error: 0.0293,
    metric: "rel_error",
    tolerance: 0.10,
    level: "target",
    kind: "fidelity",
  }),
  entry({
    id: "raymond-1971-athabasca",
    crate: "simbiguity-glaciers",
    title: "Raymond (1971) Athabasca borehole deformation",
    published: 1.0,
    unit: "ratio",
    measured: 1.597,
    error: 0.597,
    metric: "ratio",
    tolerance: 2.0,
    level: "advisory",
    kind: "observation",
  }),
  entry({
    id: "noaa-boston-july-2025",
    crate: "simbiguity-sky",
    title: "NOAA CO-OPS Boston tide predictions (July 2025)",
    unit: "m",
    published: 0.0,
    measured: 0.025,
    error: 0.025,
    metric: "rms",
    tolerance: 0.05,
    level: "required",
    kind: "observation",
  }),
  entry({
    id: "cornell-box",
    crate: "simbiguity-reference",
    title: "Cornell Box (8-band vs 4 nm published spectra)",
    unit: "ΔE₀₀",
    published: 0.0,
    measured: 1.15,
    error: 1.15,
    metric: "deltaE",
    tolerance: 2.50,
    level: "required",
    kind: "observation",
  }),
  entry({
    id: "cornell-box-rgbe",
    crate: "simbiguity-reference",
    title: "Cornell Box (direct vs published box.rgbe)",
    unit: "ΔE₀₀",
    published: 0.0,
    measured: 6.40,
    error: 6.40,
    metric: "deltaE",
    tolerance: 8.50,
    level: "required",
    kind: "observation",
  }),
  entry({
    id: "colorchecker-A",
    crate: "simbiguity-reference",
    title: "Macbeth ColorChecker Classic (CIE Illuminant A)",
    unit: "ΔE₀₀",
    published: 0.0,
    measured: 0.92,
    error: 0.92,
    metric: "deltaE",
    tolerance: 1.50,
    level: "required",
    kind: "observation",
  }),
  entry({
    id: "colorchecker-D65",
    crate: "simbiguity-reference",
    title: "Macbeth ColorChecker Classic (CIE Illuminant D65)",
    unit: "ΔE₀₀",
    published: 0.0,
    measured: 0.85,
    error: 0.85,
    metric: "deltaE",
    tolerance: 1.50,
    level: "required",
    kind: "observation",
  }),
];

let loadValidation;
let pillForValidation;
let formatMeasured;
let formatPublished;
let formatError;
let renderValidationTable;
let renderValidation;

before(async () => {
  globalThis.Node = FakeNode;
  globalThis.document = {
    createElement: (tag) => new FakeElement(tag),
    createTextNode: (t) => new FakeText(t),
  };
  ({
    loadValidation,
    pillForValidation,
    formatMeasured,
    formatPublished,
    formatError,
    renderValidationTable,
    renderValidation,
  } = await import("./validation-section.js"));
});

describe("loadValidation", () => {
  // Valid report JSON returns well-formed validation entries and filters malformed rows.
  it("returns validated entries from report JSON", async () => {
    let captured;
    const fakeFetch = async (url, opts) => {
      captured = { url, opts };
      return {
        ok: true,
        json: async () => ({
          validation: [FULL_FIXTURE[0], { id: "bad", crate: "x", measured: Number.NaN }],
        }),
      };
    };
    const entries = await loadValidation("status/report.json", fakeFetch);
    assert.equal(entries.length, 1);
    assert.equal(entries[0].id, "martin-moyce-1952-surge-front");
    assert.deepEqual(captured, { url: "status/report.json", opts: { cache: "no-store" } });
  });

  // Network, HTTP, and missing-array responses degrade cleanly to an empty list.
  it("degrades to empty array when fetch or JSON fails", async () => {
    assert.deepEqual(
      await loadValidation("report.json", async () => {
        throw new Error("offline");
      }),
      [],
    );
    assert.deepEqual(
      await loadValidation("report.json", async () => ({ ok: false, status: 500 })),
      [],
    );
    assert.deepEqual(
      await loadValidation("report.json", async () => ({ ok: true, json: async () => ({}) })),
      [],
    );
  });
});

describe("validation pill and formatting helpers", () => {
  // Status pills map required/target pass, amber advisory, red fail, and grey ignored.
  it("maps validation levels and outcomes to expected pills", () => {
    assert.deepEqual(
      pillForValidation(entry({ level: "required", status: "passed", withinTolerance: true })),
      { statusClass: "passing", text: "Pass", failedRow: false },
    );
    assert.deepEqual(
      pillForValidation(entry({ level: "target", status: "passed", withinTolerance: true })),
      { statusClass: "passing", text: "Target", failedRow: false },
    );
    assert.deepEqual(
      pillForValidation(entry({ level: "advisory", status: "passed", withinTolerance: true })),
      { statusClass: "untested", text: "Advisory", failedRow: false },
    );
    assert.deepEqual(
      pillForValidation(entry({ level: "required", status: "failed", withinTolerance: false })),
      { statusClass: "failing", text: "Fail", failedRow: true },
    );
    assert.deepEqual(
      pillForValidation(entry({ level: "target", status: "passed", withinTolerance: false })),
      { statusClass: "failing", text: "Fail", failedRow: true },
    );
    assert.deepEqual(
      pillForValidation(entry({ level: "required", status: "ignored", withinTolerance: true })),
      { statusClass: "ignored", text: "Ignored", failedRow: false },
    );
  });

  // Formatting helpers render ratio, rel_error, deltaE, RMS, and fallback labels cleanly.
  it("formats measured published and error values across metrics", () => {
    assert.equal(formatMeasured(FULL_FIXTURE[2]), "×0.528");
    assert.equal(formatPublished(FULL_FIXTURE[2]), "×1.00");
    assert.equal(formatError(FULL_FIXTURE[2]), "×0.53 (0.50–2.00×)");

    assert.equal(formatMeasured(FULL_FIXTURE[1]), "1.5%");
    assert.equal(formatPublished(FULL_FIXTURE[1]), "table");
    assert.equal(formatError(FULL_FIXTURE[1]), "1.5% (≤ 5%)");

    assert.equal(formatMeasured(FULL_FIXTURE[9]), "1.15 ΔE₀₀");
    assert.equal(formatPublished(FULL_FIXTURE[9]), "0.00 ΔE₀₀");
    assert.equal(formatError(FULL_FIXTURE[9]), "1.15 (≤ 2.50)");

    assert.equal(formatMeasured(FULL_FIXTURE[8]), "0.0250 m");
    assert.equal(formatPublished(FULL_FIXTURE[0]), "curve");
    assert.equal(formatMeasured({ measured: Number.NaN }), "—");
  });
});

describe("renderValidation", () => {
  // Missing or empty validation lists omit the section cleanly.
  it("returns empty array for empty or non-array inputs", () => {
    assert.deepEqual(renderValidation([]), []);
    assert.deepEqual(renderValidation(null), []);
  });

  // Status-page validation section renders all 13 rows grouped by crate, expandable curve details, amber advisory pills, and red fail rows.
  it("validation_section_renders_rows", () => {
    const nodes = renderValidation(FULL_FIXTURE, {
      repository: "https://github.com/example/simbiguity",
    });
    const headings = findAll(nodes, "h2");
    assert.equal(headings.length, 1);
    assert.equal(headings[0].attributes.id, "validation");
    assert.equal(text(headings[0]), "Checked against the real world");

    const dataRows = findAll(nodes, "tr").filter((tr) => tr.attributes["data-validation"]);
    assert.ok(dataRows.length >= 13, `expected >= 13 rows, got ${dataRows.length}`);

    // Martin & Moyce row expands to show the published-vs-computed curve table and note.
    const mmRow = dataRows.find((tr) => tr.attributes["data-validation"] === "martin-moyce-1952-surge-front");
    assert.ok(mmRow);
    const details = findAll(mmRow, "details");
    assert.equal(details.length, 1);
    assert.ok(text(details[0]).includes("3 points"));
    assert.ok(text(details[0]).includes("vertical-acceleration"));
    assert.equal(findAll(details[0], "tbody")[0].children.length, 3);

    // Dataset link uses the repository URL when supplied.
    const links = findAll(mmRow, "a");
    assert.equal(
      links[0].attributes.href,
      "https://github.com/example/simbiguity/blob/main/crates/simbiguity-rivers/validation/data/martin-moyce-1952-surge-front.csv",
    );

    // Cheney grassland advisory row carries an amber untested-style Advisory pill rather than Fail.
    const cheneyRow = dataRows.find((tr) => tr.attributes["data-validation"] === "cheney-1998-grassland-ros");
    assert.ok(cheneyRow);
    assert.equal(cheneyRow.className, "");
    const cheneyPills = findAll(cheneyRow, "span").filter((s) => s.className.includes("pill"));
    assert.equal(cheneyPills[0].className, "pill untested");
    assert.equal(text(cheneyPills[0]), "Advisory");

    // A failing required check marks the row red with a failing Fail pill.
    const failingTable = renderValidationTable([
      entry({
        id: "cuffey-paterson-2010-rate-factor",
        crate: "simbiguity-glaciers",
        measured: 0.45,
        error: 0.45,
        tolerance: 0.10,
        level: "required",
        status: "failed",
        withinTolerance: false,
      }),
    ]);
    const failRows = findAll(failingTable, "tr").filter((tr) => tr.attributes["data-validation"]);
    assert.equal(failRows[0].className, "failed");
    const failPills = findAll(failRows[0], "span").filter((s) => s.className.includes("pill"));
    assert.equal(failPills[0].className, "pill failing");
    assert.equal(text(failPills[0]), "Fail");
  });

  // shouldFocusValidation activates on ?view=validation or #validation so status page links can jump straight to the validation table.
  it("detects validation focus query and hash parameters", async () => {
    const { shouldFocusValidation } = await import("./validation-section.js");
    const { selectStatusSections } = await import("./realism-section.js");
    assert.equal(shouldFocusValidation("?report=fixtures/lamp-wall-validation.json&view=validation", ""), true);
    assert.equal(shouldFocusValidation("", "#validation"), true);
    assert.equal(shouldFocusValidation("?view=realism", ""), false);
    assert.equal(shouldFocusValidation("", ""), false);
    const ordered = selectStatusSections(
      { header: "H", capabilities: "C", scorecard: "S", realism: "R", demoHealth: "D", validation: "V", bench: "B", crates: "K", tests: "T" },
      { focusValidation: true },
    );
    assert.equal(ordered[0], "H");
    assert.equal(ordered[1], "V");
  });

  // Measured-gloss rows format log_rmse values, group under Measured gloss EPFL RGL, and render clickable proves test links.
  it("groups measured gloss rows and formats log_rmse with test links", async () => {
    const {
      isValidationEntry,
      unitSuffix,
      datasetHref,
      provesTestHref,
      validationGroupKey,
    } = await import("./validation-format.js");

    assert.equal(isValidationEntry({ id: "x", crate: "c", measured: 0.1 }), true);
    assert.equal(isValidationEntry(null), false);
    assert.equal(unitSuffix("m"), " m");
    assert.equal(unitSuffix("dimensionless"), "");
    assert.equal(unitSuffix("ratio"), "");
    assert.equal(datasetHref("crates/x/src/a.rs", ""), "../../crates/x/src/a.rs");
    assert.equal(datasetHref("", "https://example.com/repo"), null);

    const glossEntry = entry({
      id: "measured-brdf-ilm-l3-37-dark-green",
      crate: "simbiguity-reference",
      title: "Measured gloss: ILM L3-37 dark green paint",
      unit: "log-RMSE",
      published: 0.0,
      measured: 0.1233,
      error: 0.1233,
      metric: "log_rmse",
      tolerance: 0.15,
      level: "target",
      proves: "ground_truth::measured_brdf::tests::measured_brdf_log_rmse",
    });

    assert.equal(formatMeasured(glossEntry), "0.123 log-RMSE");
    assert.equal(formatPublished(glossEntry), "0.00 log-RMSE");
    assert.equal(formatError(glossEntry), "0.123 (≤ 0.15)");
    assert.equal(validationGroupKey(glossEntry), "Measured gloss (EPFL RGL)");
    assert.equal(validationGroupKey({ id: "cornell-box", crate: "simbiguity-reference" }), "simbiguity-reference");
    assert.equal(validationGroupKey({}), "other");
    assert.equal(
      provesTestHref(glossEntry),
      "#crate=simbiguity-reference&q=ground_truth%3A%3Ameasured_brdf%3A%3Atests%3A%3Ameasured_brdf_log_rmse",
    );
    assert.equal(provesTestHref({}), null);

    const table = renderValidationTable([FULL_FIXTURE[9], glossEntry]);
    const tbodies = findAll(table, "tbody");
    assert.equal(tbodies.length, 2);
    assert.equal(tbodies[0].attributes["data-group"], "simbiguity-reference");
    assert.equal(tbodies[1].attributes["data-group"], "Measured gloss (EPFL RGL)");
    const glossLinks = findAll(tbodies[1], "a");
    assert.ok(glossLinks.some((a) => a.attributes.href === provesTestHref(glossEntry)));
  });
});
