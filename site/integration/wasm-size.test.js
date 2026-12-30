import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";

import {
  countImportedFunctions,
  parseWasmSections,
  readCodeBodies,
  readLeb128,
  readNameSubsection,
  readUtf8Name,
} from "../../scripts/wasm-size/parse.js";
import {
  classifyCategory,
  classifyCrate,
  demangleRustSymbol,
  groupGenericStems,
  normalizeGenericStem,
} from "../../scripts/wasm-size/symbols.js";
import {
  analyzeWasmBytes,
  analyzeWasmFile,
  detectUnusedCodeFlags,
} from "../../scripts/wasm-size/analyze.js";
import {
  computeGrowth,
  loadBudgetEntries,
  parseBudgetFile,
  selectAuditTargets,
} from "../../scripts/wasm-size/budget.js";
import {
  formatBytes,
  formatContributorsSection,
  formatReport,
  formatSignedBytes,
  formatSignedPct,
  formatSizeTable,
  parseCandidateSavings,
} from "../../scripts/wasm-size/report.js";
import {
  computeTourReport,
  discoverDemoWasmFiles,
  extractWasmFilesFromSource,
  measureWasmTour,
  simdFilenameFor,
} from "../../scripts/wasm-size/tour.js";

const REPO_ROOT = path.resolve(new URL("../..", import.meta.url).pathname);

/** Encode an unsigned integer as LEB128 bytes for synthetic WASM fixtures. */
function encodeLeb128(value) {
  const out = [];
  let n = value;
  do {
    let byte = n & 0x7f;
    n >>>= 7;
    if (n !== 0) byte |= 0x80;
    out.push(byte);
  } while (n !== 0);
  return out;
}

/** Encode a UTF-8 string with a LEB128 length prefix for synthetic WASM fixtures. */
function encodeName(text) {
  const bytes = Array.from(new TextEncoder().encode(text));
  return [...encodeLeb128(bytes.length), ...bytes];
}

/** Wrap a section id and payload bytes into a WASM section frame. */
function encodeSection(id, payload) {
  return [id, ...encodeLeb128(payload.length), ...payload];
}

/** Build a valid synthetic WASM binary with imports, code bodies, data, and name section. */
function buildSyntheticWasm({ importedFnCount = 1, bodies = [], names = [], dataBytes = [] } = {}) {
  const magic = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  const chunks = [...magic];

  if (importedFnCount > 0) {
    const imp = [...encodeLeb128(importedFnCount)];
    for (let i = 0; i < importedFnCount; i++) {
      imp.push(...encodeName("env"), ...encodeName(`imp_${i}`), 0x00, 0x00);
    }
    chunks.push(...encodeSection(2, imp));
  }

  if (bodies.length > 0) {
    const code = [...encodeLeb128(bodies.length)];
    for (const body of bodies) {
      code.push(...encodeLeb128(body.length), ...body);
    }
    chunks.push(...encodeSection(10, code));
  }

  if (dataBytes.length > 0) {
    chunks.push(...encodeSection(11, dataBytes));
  }

  if (names.length > 0) {
    const subPayload = [...encodeLeb128(names.length)];
    for (const [idx, name] of names) {
      subPayload.push(...encodeLeb128(idx), ...encodeName(name));
    }
    const customPayload = [
      ...encodeName("name"),
      1, // subsection 1: function names
      ...encodeLeb128(subPayload.length),
      ...subPayload,
    ];
    chunks.push(...encodeSection(0, customPayload));
  }

  return new Uint8Array(chunks);
}

describe("wasm-size parse helpers", () => {
  // Decodes single-byte and multi-byte unsigned LEB128 values and advances the cursor accurately.
  it("decodes single-byte and multi-byte LEB128 integers", () => {
    assert.deepEqual(readLeb128(new Uint8Array([0]), 0), [0, 1]);
    assert.deepEqual(readLeb128(new Uint8Array([127]), 0), [127, 1]);
    assert.deepEqual(readLeb128(new Uint8Array([0x80, 0x01]), 0), [128, 2]);
    assert.deepEqual(readLeb128(new Uint8Array([0xff, 0xe5, 0x8e, 0x26]), 1), [624485, 4]);
  });

  // Rejects truncated or overflowing LEB128 sequences so malformed WASM never loops or returns NaN.
  it("throws RangeError on truncated or overflowing LEB128", () => {
    assert.throws(() => readLeb128(new Uint8Array([0x80]), 0), RangeError);
    assert.throws(() => readLeb128(new Uint8Array([]), 0), RangeError);
    assert.throws(
      () => readLeb128(new Uint8Array([0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80]), 0),
      RangeError,
    );
  });

  // Decodes length-prefixed UTF-8 names including empty strings and Unicode characters, and rejects truncation.
  it("decodes UTF-8 names and rejects truncated payloads", () => {
    const buf = new Uint8Array([...encodeName(""), ...encodeName("name"), ...encodeName("αβ")]);
    const [empty, p1] = readUtf8Name(buf, 0);
    assert.equal(empty, "");
    const [ascii, p2] = readUtf8Name(buf, p1);
    assert.equal(ascii, "name");
    const [uni, p3] = readUtf8Name(buf, p2);
    assert.equal(uni, "αβ");
    assert.equal(p3, buf.length);
    assert.throws(() => readUtf8Name(new Uint8Array([5, 0x61, 0x62]), 0), RangeError);
  });

  // Counts only function imports while correctly skipping table, memory, global, and tag imports.
  it("counts imported functions across mixed import kinds", () => {
    const payload = new Uint8Array([
      ...encodeLeb128(5),
      ...encodeName("env"), ...encodeName("f0"), 0x00, 0x00, // func
      ...encodeName("env"), ...encodeName("tbl"), 0x01, 0x70, 0x01, 0x01, 0x04, // table with max
      ...encodeName("env"), ...encodeName("mem"), 0x02, 0x00, 0x01, // memory without max
      ...encodeName("env"), ...encodeName("glb"), 0x03, 0x7f, 0x00, // global
      ...encodeName("env"), ...encodeName("f1"), 0x00, 0x02, // func
    ]);
    assert.equal(countImportedFunctions(payload, 0), 2);
    assert.throws(() => countImportedFunctions(new Uint8Array([1, 1, 97, 1, 98, 9]), 0), RangeError);
  });

  // Parses code body ranges and subsection-1 function names and detects truncated bodies.
  it("reads code bodies and name subsection entries cleanly", () => {
    const codePayload = new Uint8Array([2, 3, 1, 2, 3, 2, 4, 5]);
    assert.deepEqual(readCodeBodies(codePayload, 0), [
      [2, 5],
      [6, 8],
    ]);
    assert.throws(() => readCodeBodies(new Uint8Array([1, 10, 0, 1]), 0), RangeError);

    const names = new Map();
    const sub = new Uint8Array([
      0, 2, 0xaa, 0xbb, // module name subsection (ignored)
      1, ...encodeLeb128(1 + 1 + 4), 1, 3, ...encodeName("foo"),
    ]);
    readNameSubsection(sub, 0, sub.length, names);
    assert.equal(names.get(3), "foo");
    assert.equal(names.size, 1);
  });

  // Parses a complete synthetic WASM binary into section sizes, imports, bodies, and names, and rejects invalid headers.
  it("parses full WASM sections and rejects invalid headers", () => {
    const wasm = buildSyntheticWasm({
      importedFnCount: 2,
      bodies: [
        [0, 0x0b, 0, 0],
        [0, 0x0b, 1, 2, 3, 4],
      ],
      names: [
        [2, "house_new"],
        [3, "house_encode"],
      ],
      dataBytes: [1, 2, 3, 4, 5],
    });
    const parsed = parseWasmSections(wasm);
    assert.equal(parsed.totalBytes, wasm.length);
    assert.equal(parsed.importedFunctions, 2);
    assert.equal(parsed.bodies.length, 2);
    assert.equal(parsed.names.get(2), "house_new");
    assert.equal(parsed.names.get(3), "house_encode");
    assert.ok(parsed.sections.code > 0);
    assert.ok(parsed.sections.data > 0);
    assert.ok(parsed.sections["custom:name"] > 0);

    assert.throws(() => parseWasmSections(new Uint8Array([0, 1, 2, 3])), /Invalid WebAssembly/);
    assert.throws(
      () => parseWasmSections(new Uint8Array([0x00, 0x61, 0x73, 0x6d, 1, 0, 0, 0, 10, 99, 1])),
      RangeError,
    );
  });
});

describe("wasm-size symbol demangling and classification", () => {
  // Demangles Rust v0, legacy _ZN...E, and plain C export names without external dependencies.
  it("demangles Rust v0 legacy and plain symbol names", () => {
    assert.equal(demangleRustSymbol(""), "");
    assert.equal(demangleRustSymbol("house_encode"), "house_encode");
    assert.equal(
      demangleRustSymbol("_ZN4core3fmt5write17h1234567890abcdefE"),
      "core::fmt::write",
    );
    assert.equal(
      demangleRustSymbol("_RINvNtCs8hZryZq3oeI_4core3ptr9drop_glueINtNtCshrt81WbuBY1_5alloc3vec3VechEECsdFvnfuv03op_23simbiguity_ciphers_wasm"),
      "core::ptr::drop_glue<alloc::vec::Vec<u8>>",
    );
    assert.equal(
      demangleRustSymbol("_RNvMs0_NtCsh2fK6zObE8o_8dlmalloc8dlmallocINtB5_8DlmallocNtNtB7_3sys6SystemE6mallocCs4BkbFkxXoBt_3std"),
      "<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc",
    );
  });

  // Extracts the owning crate from plain paths, inherent impls, trait impls, exports, and unknowns.
  it("classifies owning crates for Rust paths and exports", () => {
    assert.equal(classifyCrate("simbiguity_render::frame::encode<Orbit>"), "simbiguity_render");
    assert.equal(classifyCrate("<simbiguity_physics::world::World>::step"), "simbiguity_physics");
    assert.equal(classifyCrate("<alloc::vec::Vec<u8> as core::ops::Drop>::drop"), "alloc");
    assert.equal(classifyCrate("house_encode"), "<export>");
    assert.equal(classifyCrate("__wasm_call_ctors"), "compiler_rt");
    assert.equal(classifyCrate("<unknown_4>"), "unknown");
    assert.equal(classifyCrate(""), "unknown");
  });

  // Assigns diagnostic bloat categories for float formatting, core fmt, panics, allocator, materials, and render.
  it("classifies symbols into diagnostic bloat categories", () => {
    assert.equal(classifyCategory("core::num::imp::flt2dec::strategy::dragon::format_shortest"), "float_fmt");
    assert.equal(classifyCategory("core::fmt::write"), "fmt");
    assert.equal(classifyCategory("core::panicking::panic_bounds_check"), "panic");
    assert.equal(classifyCategory("<dlmalloc::dlmalloc::Dlmalloc<S>>::malloc"), "alloc");
    assert.equal(classifyCategory("simbiguity_materials::catalog::lookup"), "materials");
    assert.equal(classifyCategory("simbiguity_render::frame::encode<Orbit>"), "render");
    assert.equal(classifyCategory("simbiguity_ciphers::caesar"), "other");
  });

  // Collapses nested generic type arguments into a single stem and aggregates duplicated monomorphizations.
  it("normalizes generic stems and groups repeated monomorphizations", () => {
    assert.equal(
      normalizeGenericStem("simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>"),
      "simbiguity_render::frame::encode<_>",
    );
    assert.equal(normalizeGenericStem("plain_fn"), "plain_fn");

    const groups = groupGenericStems([
      { name: "simbiguity_render::frame::encode<OrbitCamera>", size: 10628 },
      { name: "simbiguity_render::frame::encode<FirstPersonCamera>", size: 10628 },
      { name: "core::ptr::drop_glue<Vec<u8>>", size: 200 },
      { name: "core::ptr::drop_glue<Vec<f64>>", size: 220 },
      { name: "single_generic<u32>", size: 9000 },
      { name: "<unknown_0>", size: 5000 },
    ]);
    assert.equal(groups.length, 2);
    assert.equal(groups[0].stem, "simbiguity_render::frame::encode<_>");
    assert.equal(groups[0].count, 2);
    assert.equal(groups[0].extraBytes, 10628);
    assert.equal(groups[1].stem, "core::ptr::drop_glue<_>");
    assert.equal(groups[1].extraBytes, 200);
  });
});

describe("wasm-size analyze budget and report helpers", () => {
  // Analyzes a synthetic WASM module end to end and emits accurate crate totals, categories, and unused-code flags.
  it("analyzes synthetic WASM bytes and flags unused code", () => {
    const wasm = buildSyntheticWasm({
      importedFnCount: 0,
      bodies: [
        new Array(5000).fill(0),
        new Array(3000).fill(0),
        new Array(2000).fill(0),
      ],
      names: [
        [0, "_ZN4core3num3imp7flt2dec8strategy6dragon15format_shortest17h0123456789abcdefE"],
        [1, "_ZN17simbiguity_render5frame6encode17h0123456789abcdefE"],
        [2, "circuits_step"],
      ],
      dataBytes: new Array(100).fill(7),
    });
    const a = analyzeWasmBytes(wasm);
    assert.equal(a.bodyCount, 3);
    assert.equal(a.namedCount, 3);
    assert.equal(a.categories.float_fmt, 5000);
    assert.equal(a.crates[0].crate, "core");
    assert.equal(a.crates[0].bytes, 5000);

    const flags = detectUnusedCodeFlags("simbiguity_circuits_wasm.wasm", a);
    assert.ok(flags.some((f) => f.includes("simbiguity_render")));
    assert.ok(flags.some((f) => f.includes("core::fmt/float/panic")));
  });

  // Reads a real compiled WASM file from site/pkg when present via analyzeWasmFile.
  it("analyzes a real site/pkg WASM binary without throwing", () => {
    const p = path.join(REPO_ROOT, "site/pkg/simbiguity_ciphers_wasm.wasm");
    if (!fs.existsSync(p)) return;
    const a = analyzeWasmFile(p);
    assert.ok(a.totalBytes > 10000);
    assert.ok(a.sections.code > 10000);
    assert.ok(a.bodyCount > 20);
  });

  // Parses budget files ignoring comments/blank lines, rejects malformed lines, computes growth, and selects audit targets.
  it("parses budget entries computes growth and selects audit targets", () => {
    const entries = parseBudgetFile("# comment\n\nfoo.wasm 1000\nfoo.simd.wasm 950\n");
    assert.deepEqual(entries, [
      { file: "foo.wasm", budgetBytes: 1000 },
      { file: "foo.simd.wasm", budgetBytes: 950 },
    ]);
    assert.throws(() => parseBudgetFile("bad_line_no_budget\n"), /Malformed/);
    assert.throws(() => parseBudgetFile("bad.wasm notanumber\n"), /Malformed/);

    assert.deepEqual(computeGrowth(200, 100), { growthBytes: 100, growthPct: 100 });
    assert.deepEqual(computeGrowth(200, null), { growthBytes: null, growthPct: null });
    assert.throws(() => computeGrowth(-1, 100), RangeError);

    const targets = selectAuditTargets(
      [
        { file: "a.wasm", currentBytes: 500 },
        { file: "a.simd.wasm", currentBytes: 490 },
        { file: "b.wasm", currentBytes: 900 },
        { file: "c.wasm", currentBytes: 700 },
        { file: "simbiguity_house_wasm.wasm", currentBytes: 300 },
      ],
      2,
    );
    assert.deepEqual(
      targets.map((t) => t.file),
      ["b.wasm", "c.wasm", "simbiguity_house_wasm.wasm"],
    );
  });

  // Loads per-bundle budget directories in sorted order, supports single budget files, and rejects empty directories.
  it("loads budget entries from per-bundle directories and single files", () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "wasm-size-budget-"));
    try {
      const budgetDir = path.join(tmp, "pkg-budget");
      fs.mkdirSync(budgetDir);
      fs.writeFileSync(
        path.join(budgetDir, "simbiguity_beta_wasm.txt"),
        "# reason: beta\nsimbiguity_beta_wasm.wasm 2000\n",
      );
      fs.writeFileSync(
        path.join(budgetDir, "simbiguity_alpha_wasm.txt"),
        "# reason: alpha\nsimbiguity_alpha_wasm.wasm 1000\nsimbiguity_alpha_wasm.simd.wasm 950\n",
      );
      fs.writeFileSync(path.join(budgetDir, "README.md"), "ignored non-txt file\n");

      assert.deepEqual(loadBudgetEntries(budgetDir), [
        { file: "simbiguity_alpha_wasm.wasm", budgetBytes: 1000 },
        { file: "simbiguity_alpha_wasm.simd.wasm", budgetBytes: 950 },
        { file: "simbiguity_beta_wasm.wasm", budgetBytes: 2000 },
      ]);

      const allowAlpha = path.join(budgetDir, "allowances", "simbiguity_alpha_wasm.wasm");
      fs.mkdirSync(allowAlpha, { recursive: true });
      fs.writeFileSync(path.join(allowAlpha, "feat-a.txt"), "# comment\n+250 feature a\n");
      fs.writeFileSync(path.join(allowAlpha, "feat-b.txt"), "+50 feature b\n");
      assert.deepEqual(loadBudgetEntries(budgetDir), [
        { file: "simbiguity_alpha_wasm.wasm", budgetBytes: 1300 },
        { file: "simbiguity_alpha_wasm.simd.wasm", budgetBytes: 950 },
        { file: "simbiguity_beta_wasm.wasm", budgetBytes: 2000 },
      ]);

      const allowUnknown = path.join(budgetDir, "allowances", "unknown.wasm");
      fs.mkdirSync(allowUnknown, { recursive: true });
      fs.writeFileSync(path.join(allowUnknown, "bad.txt"), "+10 orphan\n");
      assert.throws(() => loadBudgetEntries(budgetDir), /unknown budget artifact/);
      fs.rmSync(allowUnknown, { recursive: true, force: true });

      fs.writeFileSync(path.join(allowAlpha, "bad.txt"), "not-a-delta\n");
      assert.throws(() => loadBudgetEntries(budgetDir), /Malformed allowance file/);
      fs.rmSync(path.join(budgetDir, "allowances"), { recursive: true, force: true });

      const singleFile = path.join(tmp, "pkg-budget.txt");
      fs.writeFileSync(singleFile, "solo.wasm 500\n");
      assert.deepEqual(loadBudgetEntries(singleFile), [
        { file: "solo.wasm", budgetBytes: 500 },
      ]);

      const emptyDir = path.join(tmp, "empty-budget");
      fs.mkdirSync(emptyDir);
      assert.throws(() => loadBudgetEntries(emptyDir), /No budget files found/);
    } finally {
      fs.rmSync(tmp, { recursive: true, force: true });
    }
  });

  // Formats byte tables, contributor sections, and complete Markdown reports cleanly.
  it("formats size tables contributor sections and complete reports", () => {
    assert.equal(formatBytes(null), "N/A");
    assert.equal(formatBytes(12345), "12,345");
    assert.equal(formatSignedBytes(-2500), "-2,500");
    assert.equal(formatSignedBytes(2500), "+2,500");
    assert.equal(formatSignedPct(12.34), "+12.3%");
    assert.equal(formatSignedPct(null), "N/A");

    const table = formatSizeTable([
      {
        file: "demo.wasm",
        v010Bytes: 1000,
        currentBytes: 1500,
        budgetBytes: 2000,
        growthBytes: 500,
        growthPct: 50,
        codeBytes: 1200,
        dataBytes: 200,
      },
    ]);
    assert.ok(table.includes("| `demo.wasm` | 1,000 | 1,500 | 2,000 | +500 | +50.0% | 1,200 | 200 |"));

    const contrib = formatContributorsSection([
      {
        file: "demo.wasm",
        strippedBytes: 1500,
        analysis: {
          sections: { code: 1200, data: 200 },
          namedCount: 2,
          bodyCount: 2,
          crates: [{ crate: "demo", bytes: 1200 }],
          functions: [{ name: "demo::run", size: 1200 }],
          categories: { fmt: 0, float_fmt: 0, panic: 0 },
          genericExtraBytes: 0,
          genericDuplicates: [],
        },
        flags: ["sample flag"],
      },
    ]);
    assert.ok(contrib.includes("#### `demo.wasm`"));
    assert.ok(contrib.includes("`demo::run`"));
    assert.ok(contrib.includes("sample flag"));

    const md = formatReport({
      metadata: { commit: "abc1234", tag: "v0.2.0", baselineTag: "v0.1.0", toolchain: "rustc 1.99" },
      sizeRows: [],
      contributorEntries: [],
      candidatesMarkdown: "Candidate details",
      limitsMarkdown: "Limit rules",
    });
    assert.ok(md.includes("## 1. Where the bytes go"));
    assert.ok(md.includes("## 2. What shrinks them, and at what cost"));
    assert.ok(md.includes("## 3. What a reasonable limit is"));
  });

  // Parses Section 2 candidate savings rows, handles unmeasured and Unavailable candidates, and returns empty on missing sections.
  it("parses Section 2 candidate savings table rows and edge cases", () => {
    assert.deepEqual(parseCandidateSavings(null), []);
    assert.deepEqual(parseCandidateSavings(""), []);
    assert.deepEqual(parseCandidateSavings("## 1. Intro\nNo section 2 here"), []);
    assert.deepEqual(parseCandidateSavings("## 2. Empty\nNo candidate table"), []);
    assert.deepEqual(
      parseCandidateSavings("## 2. Narrow\n| Candidate | Notes |\n| --- | --- |\n| A | note |\n"),
      [],
    );

    const sample = [
      "## 1. Where the bytes go",
      "| File | Current (B) |",
      "| --- | ---: |",
      "| `a.wasm` | 100 |",
      "",
      "## 2. What shrinks them, and at what cost",
      "",
      "| Candidate | `walk` (682,061 B) | `house` (402,366 B) | Cost |",
      "| --- | ---: | ---: | --- |",
      "| **1a. Feature-gate physics** | **-134,428 B** (-19.7%) | N/A | Zero |",
      "| **2. Strip fmt** | +208 B | **-25,166 B** (-6.3%) | Zero |",
      "| **3. Unmeasured idea** | +100 B | N/A | Needs build |",
      "| **4. Post-build opt** | Unavailable | Unavailable | Not installed |",
      "| short row only |",
      "",
      "| Workload | Scalar (B) | SIMD (B) |",
      "| --- | ---: | ---: |",
      "| `walk` | 682,061 | 671,334 |",
      "",
      "## 3. What a reasonable limit is",
      "Keep budgets tight in `site/pkg-budget.txt`.",
    ].join("\n");

    const rows = parseCandidateSavings(sample);
    assert.equal(rows.length, 4);

    assert.equal(rows[0].candidate, "1a. Feature-gate physics");
    assert.equal(rows[0].hasMeasuredSaving, true);
    assert.equal(rows[0].unavailable, false);
    assert.deepEqual(rows[0].savings, [{ bridge: "walk", bytes: -134428 }]);

    assert.equal(rows[1].candidate, "2. Strip fmt");
    assert.equal(rows[1].hasMeasuredSaving, true);
    assert.equal(rows[1].unavailable, false);
    assert.deepEqual(rows[1].savings, [{ bridge: "house", bytes: -25166 }]);

    assert.equal(rows[2].candidate, "3. Unmeasured idea");
    assert.equal(rows[2].hasMeasuredSaving, false);
    assert.equal(rows[2].unavailable, false);
    assert.deepEqual(rows[2].savings, []);

    assert.equal(rows[3].candidate, "4. Post-build opt");
    assert.equal(rows[3].hasMeasuredSaving, false);
    assert.equal(rows[3].unavailable, true);
    assert.deepEqual(rows[3].savings, []);
  });
});

describe("wasm size investigation acceptance values", () => {
  // Proves every file in site/pkg-budget/ has current size, v0.1.0 baseline, and named contributors in docs/wasm-size-report.md.
  it("every_budgeted_file_is_measured", () => {
    const budgetEntries = loadBudgetEntries(path.join(REPO_ROOT, "site/pkg-budget"));
    const report = fs.readFileSync(
      path.join(REPO_ROOT, "docs/wasm-size-report.md"),
      "utf8",
    );

    const missing = [];
    for (const { file } of budgetEntries) {
      const hasTableRow = report.includes(`| \`${file}\` |`);
      const headingIdx = report.indexOf(`#### \`${file}\``);
      const nextHeadingIdx =
        headingIdx >= 0 ? report.indexOf("\n#### `", headingIdx + 1) : -1;
      const section =
        headingIdx >= 0
          ? report.slice(headingIdx, nextHeadingIdx >= 0 ? nextHeadingIdx : undefined)
          : "";
      const hasNamedContributors =
        section.includes("**Top crates (code body):**") &&
        section.includes("**Top functions:**") &&
        !section.includes("<unknown_");
      if (!hasTableRow || !hasNamedContributors) {
        missing.push(file);
      }
    }
    assert.equal(missing.length, 0, `Unmeasured budgeted files: ${missing.join(", ")}`);
  });

  // Proves every actionable WASM reduction candidate in docs/wasm-size-report.md cites a measured byte saving on at least one real .wasm file.
  it("candidates_have_measured_savings", () => {
    const report = fs.readFileSync(
      path.join(REPO_ROOT, "docs/wasm-size-report.md"),
      "utf8",
    );
    const candidates = parseCandidateSavings(report);
    const actionable = candidates.filter((entry) => !entry.unavailable);
    assert.ok(
      actionable.length >= 5,
      `Expected at least 5 actionable candidates in docs/wasm-size-report.md, found ${actionable.length}`,
    );
    const unmeasured = actionable
      .filter((entry) => !entry.hasMeasuredSaving)
      .map((entry) => entry.candidate);
    assert.equal(
      unmeasured.length,
      0,
      `Candidates lacking measured byte savings: ${unmeasured.join(", ")}`,
    );
    assert.ok(report.includes("-134,428 B"), "report must include measured walk physics gate saving");
    assert.ok(report.includes("-26,363 B"), "report must include measured circuits_view fmt/clamp saving");
    assert.ok(report.includes("-25,166 B"), "report must include measured house fmt/clamp saving");
    assert.ok(report.includes("-12,209 B"), "report must include measured house encode generic saving");
    assert.ok(report.includes("-38,760 B"), "report must include measured fluids opt-level z saving");
    assert.ok(
      report.includes("## 3. What a reasonable limit is") && report.includes("site/pkg-budget.txt"),
      "report must document the ratcheting rule for site/pkg-budget.txt",
    );
  });

  // Verifies candidates_have_measured_savings validates docs/wasm-size-report.md directly and never reads mutable plan archive paths.
  it("wasm_size_test_does_not_read_mutable_plans", () => {
    const testSource = fs.readFileSync(
      path.join(REPO_ROOT, "site/integration/wasm-size.test.js"),
      "utf8",
    );
    const start = testSource.indexOf('it("candidates_have_measured_savings"');
    const end = testSource.indexOf('it("wasm_size_test_does_not_read_mutable_plans"');
    assert.ok(start >= 0 && end > start, "could not locate candidates_have_measured_savings body");
    const body = testSource.slice(start, end);
    const mutablePlansDir = ".codeyam/" + "plans";
    const completedPlansDir = "plans/" + "completed";
    assert.ok(
      !body.includes(mutablePlansDir) && !body.includes(completedPlansDir),
      "candidates_have_measured_savings must not depend on mutable plan files",
    );
    assert.ok(
      body.includes("docs/wasm-size-report.md") && body.includes("parseCandidateSavings"),
      "candidates_have_measured_savings must validate docs/wasm-size-report.md via parseCandidateSavings",
    );
  });

  // Proves site/pkg-budget.txt had zero modifications in the WASM size investigation commit (29bff67a).
  it("limits_unchanged", () => {
    const diff = execFileSync(
      "git",
      ["diff", "--name-only", "29bff67a~1", "29bff67a", "--", "site/pkg-budget.txt"],
      { cwd: REPO_ROOT, encoding: "utf8" },
    ).trim();
    const changedFiles = diff ? diff.split("\n") : [];
    assert.equal(changedFiles.length, 0, "site/pkg-budget.txt must have 0 changes in investigation commit 29bff67a");
  });
});

describe("wasm_tour", () => {
  // Synthetic manifest where two demos share a frame module counts the shared file once with zero double-counted bytes.
  it("wasm_tour_counts_shared_files_once", () => {
    const manifest = [
      { slug: "glaciers", title: "Glaciers" },
      { slug: "lava", title: "Lava" },
      { slug: "dunes", title: "Dunes" },
    ];
    const demoWasmMap = {
      glaciers: ["simbiguity_glaciers_wasm.wasm", "simbiguity_frame_wasm.wasm"],
      lava: ["simbiguity_lava_wasm.wasm", "simbiguity_frame_wasm.wasm"],
      dunes: ["simbiguity_aeolian_wasm.wasm"],
    };
    const fileSizes = {
      "simbiguity_frame_wasm.simd.wasm": { rawBytes: 120_000, gzipBytes: 50_000 },
      "simbiguity_glaciers_wasm.simd.wasm": { rawBytes: 100_000, gzipBytes: 40_000 },
      "simbiguity_lava_wasm.simd.wasm": { rawBytes: 90_000, gzipBytes: 35_000 },
      "simbiguity_aeolian_wasm.simd.wasm": { rawBytes: 80_000, gzipBytes: 30_000 },
    };
    const renderCodeBytes = {
      "simbiguity_frame_wasm.simd.wasm": 95_000,
      "simbiguity_glaciers_wasm.simd.wasm": 0,
      "simbiguity_lava_wasm.simd.wasm": 0,
      "simbiguity_aeolian_wasm.simd.wasm": 65_000,
    };

    const report = computeTourReport({
      manifest,
      demoWasmMap,
      fileSizes,
      renderCodeBytes,
      tourSlugs: ["glaciers", "lava", "dunes"],
      measuredAt: "2026-12-23",
    });

    const expectedUniqueTotal = 50_000 + 40_000 + 35_000 + 30_000;
    const doubleCountedBytes = report.tour.totalGzipBytes - expectedUniqueTotal;
    assert.equal(doubleCountedBytes, 0);
    assert.equal(report.tour.uniqueFileCount, 4);
    assert.equal(report.tour.uncachedGzipBytes, 90_000 + 85_000 + 30_000);
    assert.equal(report.tour.savedBySharingGzipBytes, 50_000);
    assert.deepEqual(report.tour.steps[1].cachedFiles, ["simbiguity_frame_wasm.simd.wasm"]);
    assert.equal(report.tour.steps[1].incrementalGzipBytes, 35_000);
    assert.equal(report.demos[0].coldGzipBytes, 90_000);
    assert.equal(report.demos[2].renderCodeBytes, 65_000);
  });

  // Extracts deduplicated canonical .wasm basenames from static import.meta.url patterns and maps to .simd.wasm.
  it("extracts canonical wasm filenames and maps simd sibling names", () => {
    const src = `
      const a = new URL("../../pkg/simbiguity_glaciers_wasm.wasm", import.meta.url);
      const b = new URL('../../pkg/simbiguity_frame_wasm.simd.wasm', import.meta.url);
      const c = new URL("../../pkg/simbiguity_glaciers_wasm.wasm", import.meta.url);
    `;
    assert.deepEqual(extractWasmFilesFromSource(src), [
      "simbiguity_frame_wasm.wasm",
      "simbiguity_glaciers_wasm.wasm",
    ]);
    assert.equal(simdFilenameFor("simbiguity_frame_wasm.wasm"), "simbiguity_frame_wasm.simd.wasm");
    assert.equal(
      simdFilenameFor("simbiguity_frame_wasm.simd.wasm"),
      "simbiguity_frame_wasm.simd.wasm",
    );
  });

  // Discovers static wasm URLs from a synthetic demo directory and measures a full tour with gzip-9 sizes.
  it("discovers demo wasm files and measures a synthetic wasm tour", () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "wasm-tour-test-"));
    try {
      const demosDir = path.join(tmp, "demos");
      const pkgDir = path.join(tmp, "pkg");
      fs.mkdirSync(path.join(demosDir, "alpha"), { recursive: true });
      fs.mkdirSync(path.join(demosDir, "beta"), { recursive: true });
      fs.mkdirSync(pkgDir, { recursive: true });

      fs.writeFileSync(
        path.join(demosDir, "alpha", "demo.js"),
        `const a = new URL("../../pkg/simbiguity_alpha_wasm.wasm", import.meta.url);\n` +
          `const f = new URL("../../pkg/simbiguity_frame_wasm.wasm", import.meta.url);\n`,
      );
      fs.writeFileSync(
        path.join(demosDir, "beta", "demo.js"),
        `const b = new URL("../../pkg/simbiguity_beta_wasm.wasm", import.meta.url);\n` +
          `const f = new URL("../../pkg/simbiguity_frame_wasm.wasm", import.meta.url);\n`,
      );
      const manifestPath = path.join(demosDir, "manifest.json");
      fs.writeFileSync(
        manifestPath,
        JSON.stringify([
          { slug: "alpha", title: "Alpha" },
          { slug: "beta", title: "Beta" },
        ]),
      );
      fs.writeFileSync(path.join(pkgDir, "simbiguity_frame_wasm.simd.wasm"), Buffer.alloc(1024, 1));
      fs.writeFileSync(path.join(pkgDir, "simbiguity_alpha_wasm.simd.wasm"), Buffer.alloc(512, 2));
      fs.writeFileSync(path.join(pkgDir, "simbiguity_beta_wasm.simd.wasm"), Buffer.alloc(512, 3));

      assert.deepEqual(discoverDemoWasmFiles(path.join(demosDir, "alpha"), tmp), [
        "simbiguity_alpha_wasm.wasm",
        "simbiguity_frame_wasm.wasm",
      ]);
      assert.deepEqual(discoverDemoWasmFiles(path.join(demosDir, "missing"), tmp), []);

      const report = measureWasmTour({
        manifestPath,
        demosDir,
        siteRoot: tmp,
        pkgDir,
        tourSlugs: ["alpha", "beta"],
      });
      assert.equal(report.demoCount, 2);
      assert.equal(report.tour.uniqueFileCount, 3);
      assert.ok(report.tour.savedBySharingGzipBytes > 0);
      assert.ok(report.tour.totalGzipBytes < report.tour.uncachedGzipBytes);
    } finally {
      fs.rmSync(tmp, { recursive: true, force: true });
    }
  });
});
