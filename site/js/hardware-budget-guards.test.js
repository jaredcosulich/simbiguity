// Static guard and unit tests ensuring hardware-only WebGPU budget assertions
// explicitly skip on software adapters instead of passing silently.

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import {
  HARDWARE_ADAPTER_SKIP_REASON,
  findSilentHardwareGuards,
  findSilentHardwareGuardsInSource,
  listSiteTestFiles,
  requireHardwareAdapter,
} from "../integration/hardware-adapter.js";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

describe("requireHardwareAdapter helper", () => {
  // Verifies requireHardwareAdapter skips with the standard reason on fallback adapters and allows hardware assertions to run and fail when budgets are exceeded.
  it("skips on fallback adapters and enforces hardware budget assertions otherwise", () => {
    const skipped = [];
    const fakeT = {
      skip(reason) {
        skipped.push(reason);
      },
    };

    assert.equal(requireHardwareAdapter(fakeT, true), false);
    assert.deepEqual(skipped, [HARDWARE_ADAPTER_SKIP_REASON]);

    assert.equal(requireHardwareAdapter(fakeT, false), true);
    assert.equal(requireHardwareAdapter(fakeT, undefined), true);
    assert.equal(requireHardwareAdapter(fakeT, null), true);
    assert.equal(skipped.length, 1);

    const runBudget = (t, res) => {
      if (!requireHardwareAdapter(t, res.telemetry.isFallbackAdapter)) return false;
      assert.ok(
        res.p95Ms <= 16.7,
        `hardware indirect default view p95 ${res.p95Ms.toFixed(2)} ms exceeded 16.7 ms 60 fps target`,
      );
      return true;
    };

    assert.equal(runBudget(fakeT, { p95Ms: 20, telemetry: { isFallbackAdapter: true } }), false);
    assert.equal(skipped.length, 2);

    assert.equal(runBudget(fakeT, { p95Ms: 12.5, telemetry: { isFallbackAdapter: false } }), true);
    assert.throws(
      () => runBudget(fakeT, { p95Ms: 20, telemetry: { isFallbackAdapter: false } }),
      /exceeded 16\.7 ms/,
    );
  });
});

describe("hardware budget static guard", () => {
  // Verifies the scanner flags silent negated isFallbackAdapter assertion blocks and accepts explicit skip patterns.
  it("flags silent guarded assertions and accepts explicit skip fixtures", () => {
    const positiveFixture = [
      'it("silent_budget", (t) => {',
      "  if (!res.available) { t.skip('no browser'); return; }",
      "  if (!res.telemetry.isFallbackAdapter) {",
      "    assert.ok(res.p95Ms <= 16.7, 'too slow');",
      "  }",
      "});",
    ].join("\n");
    assert.deepEqual(
      findSilentHardwareGuardsInSource(positiveFixture, "fixture/bad.test.js"),
      ["fixture/bad.test.js:3"],
    );

    const singleStmtPositive = [
      'it("single_stmt", () => {',
      "  if (res.adapter.isFallbackAdapter === false) assert.ok(res.ms <= 4.0);",
      "});",
    ].join("\n");
    assert.deepEqual(
      findSilentHardwareGuardsInSource(singleStmtPositive, "fixture/single.test.js"),
      ["fixture/single.test.js:2"],
    );

    const negativeHelperFixture = [
      'it("split_budget", (t) => {',
      "  if (!requireHardwareAdapter(t, res.telemetry.isFallbackAdapter)) return;",
      "  assert.ok(res.p95Ms <= 16.7, 'too slow');",
      "});",
    ].join("\n");
    assert.deepEqual(
      findSilentHardwareGuardsInSource(negativeHelperFixture, "fixture/good-helper.test.js"),
      [],
    );

    const negativeElseSkipFixture = [
      'it("else_skip_budget", (t) => {',
      "  if (!res.isFallbackAdapter) {",
      "    assert.ok(res.frameMs <= 50, 'too slow');",
      "  } else {",
      "    t.skip('requires hardware WebGPU adapter');",
      "  }",
      "});",
    ].join("\n");
    assert.deepEqual(
      findSilentHardwareGuardsInSource(negativeElseSkipFixture, "fixture/good-else.test.js"),
      [],
    );

    const negativeElseHelperFixture = [
      'it("else_helper_budget", (t) => {',
      "  if (!res.isFallbackAdapter) assert.ok(res.frameMs <= 50);",
      "  else requireHardwareAdapter(t, true);",
      "});",
    ].join("\n");
    assert.deepEqual(
      findSilentHardwareGuardsInSource(negativeElseHelperFixture, "fixture/good-else-helper.test.js"),
      [],
    );

    const nonAssertGuardFixture = [
      'it("non_assert_guard", () => {',
      "  let samples = 4;",
      "  if (!adapter.isFallbackAdapter) { samples = 25; }",
      "  assert.ok(samples >= 4);",
      "});",
    ].join("\n");
    assert.deepEqual(
      findSilentHardwareGuardsInSource(nonAssertGuardFixture, "fixture/non-assert.test.js"),
      [],
    );

    const softwarePositiveFixture = [
      'it("silent_software_budget", () => {',
      "  if (!report.adapter.software) {",
      "    assert.ok(entry.interactionP95Ms <= 16.7, 'too slow');",
      "  }",
      "});",
    ].join("\n");
    assert.deepEqual(
      findSilentHardwareGuardsInSource(softwarePositiveFixture, "fixture/bad-software.test.js"),
      ["fixture/bad-software.test.js:2"],
    );

    const softwareEqFalseFixture = [
      'it("silent_software_eq_false", () => {',
      "  if (bench.software === false && Number.isFinite(bench.gpuMs)) assert.ok(bench.gpuMs <= 3.0);",
      "});",
    ].join("\n");
    assert.deepEqual(
      findSilentHardwareGuardsInSource(softwareEqFalseFixture, "fixture/bad-software-eq.test.js"),
      ["fixture/bad-software-eq.test.js:2"],
    );

    const softwareHelperNegativeFixture = [
      'it("split_software_budget", (t) => {',
      "  if (!requireHardwareAdapter(t, report.adapter.software)) return;",
      "  assert.ok(entry.interactionP95Ms <= 16.7, 'too slow');",
      "});",
    ].join("\n");
    assert.deepEqual(
      findSilentHardwareGuardsInSource(softwareHelperNegativeFixture, "fixture/good-software-helper.test.js"),
      [],
    );

    const softwareElseSkipFixture = [
      'it("else_skip_software", (t) => {',
      "  if (!report.adapter.software) {",
      "    assert.ok(entry.interactionP95Ms <= 16.7);",
      "  } else {",
      "    t.skip('requires hardware WebGPU adapter');",
      "  }",
      "});",
    ].join("\n");
    assert.deepEqual(
      findSilentHardwareGuardsInSource(softwareElseSkipFixture, "fixture/good-software-else.test.js"),
      [],
    );

    const softwarePositiveBranchFixture = [
      'it("software_refusal_check", () => {',
      "  if (report.adapter.software) {",
      "    assert.ok(report.refused);",
      "  }",
      "});",
    ].join("\n");
    assert.deepEqual(
      findSilentHardwareGuardsInSource(softwarePositiveBranchFixture, "fixture/good-software-pos.test.js"),
      [],
    );
  });

  // Verifies comments, string literals, template literals, and regex literals containing isFallbackAdapter do not trigger false positives while preserving accurate line numbers.
  it("ignores comments strings templates and regex literals while preserving line numbers", () => {
    const fixture = [
      "// if (!res.isFallbackAdapter) { assert.ok(false); }",
      "/* multi-line comment",
      "   if (!res.isFallbackAdapter) { assert.ok(false); }",
      "*/",
      'const str = "if (!res.isFallbackAdapter) { assert.ok(false); }";',
      "const tpl = `line1\n  if (!res.isFallbackAdapter) { assert.ok(false); }\n`;",
      "const re = /if \\(!res\\.isFallbackAdapter\\) \\{ assert\\.ok\\(/;",
      "const ratio = 10 / 2;",
      "if (!res.isFallbackAdapter) {",
      "  assert.ok(res.ms <= 4.0);",
      "}",
    ].join("\n");
    assert.deepEqual(
      findSilentHardwareGuardsInSource(fixture, "fixture/lexer.test.js"),
      ["fixture/lexer.test.js:11"],
    );
  });

  // Verifies listSiteTestFiles and findSilentHardwareGuards discover sorted test files, skip hidden/node_modules dirs, and format repo-relative labels.
  it("lists site test files deterministically and reports file labels across temp trees", () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "hw-guard-scan-"));
    try {
      assert.deepEqual(listSiteTestFiles(tmpDir), []);

      fs.mkdirSync(path.join(tmpDir, "site/js"), { recursive: true });
      fs.mkdirSync(path.join(tmpDir, "site/integration"), { recursive: true });
      fs.mkdirSync(path.join(tmpDir, "site/node_modules/pkg"), { recursive: true });
      fs.mkdirSync(path.join(tmpDir, "site/.hidden"), { recursive: true });

      const cleanFile = path.join(tmpDir, "site/js/a.test.js");
      const badFile = path.join(tmpDir, "site/integration/b.test.js");
      fs.writeFileSync(cleanFile, "assert.ok(true);\n");
      fs.writeFileSync(
        badFile,
        "if (!res.isFallbackAdapter) {\n  assert.ok(res.ms <= 16.7);\n}\n",
      );
      fs.writeFileSync(path.join(tmpDir, "site/js/helper.js"), "export const x = 1;\n");
      fs.writeFileSync(
        path.join(tmpDir, "site/node_modules/pkg/ignored.test.js"),
        "if (!a.isFallbackAdapter) { assert.ok(true); }\n",
      );
      fs.writeFileSync(
        path.join(tmpDir, "site/.hidden/ignored.test.js"),
        "if (!a.isFallbackAdapter) { assert.ok(true); }\n",
      );

      const files = listSiteTestFiles(tmpDir);
      assert.deepEqual(files, [badFile, cleanFile]);
      assert.deepEqual(findSilentHardwareGuards(files, tmpDir), ["site/integration/b.test.js:1"]);
      assert.deepEqual(findSilentHardwareGuards(files), ["site/integration/b.test.js:1"]);
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });

  // A hardware-only budget hidden behind an isFallbackAdapter check, with no t.skip, reports green on CI's software GPU without checking anything; this scan keeps that false green out of every site test.
  it("no_silent_hardware_budget_guards", () => {
    const offenders = findSilentHardwareGuards(listSiteTestFiles(repoRoot));
    assert.equal(
      offenders.length,
      0,
      `expected 0 guarded budgets without t.skip:\n${offenders.join("\n")}`,
    );
    assert.deepEqual(offenders, [], `guarded budgets without t.skip:\n${offenders.join("\n")}`);
  });
});
