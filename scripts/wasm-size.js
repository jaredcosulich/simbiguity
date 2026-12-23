#!/usr/bin/env node
// Small zero-dependency CLI for analyzing WASM binary sections and symbol
// contributors from the WebAssembly "name" section.
//
// Usage:
//   node scripts/wasm-size.js <file.wasm>
//   node scripts/wasm-size.js --tour [--out site/status/wasm-tour.json] \
//       [--unstripped-simd target/wasm-unstripped-simd/wasm32-unknown-unknown/release]
//   node scripts/wasm-size.js --budget site/pkg-budget --stripped site/pkg \
//       --unstripped-scalar target/wasm-unstripped-scalar/wasm32-unknown-unknown/release \
//       --unstripped-simd target/wasm-unstripped-simd/wasm32-unknown-unknown/release \
//       --baseline ../v0.1.0/site/pkg

import fs from "node:fs";
import path from "node:path";
import { analyzeWasmFile, detectUnusedCodeFlags } from "./wasm-size/analyze.js";
import { computeGrowth, loadBudgetEntries } from "./wasm-size/budget.js";
import { measureWasmTour } from "./wasm-size/tour.js";

function parseCliArgs(argv) {
  const opts = {};
  const positional = [];
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg.startsWith("--")) {
      const key = arg.slice(2);
      const next = argv[i + 1];
      if (next === undefined || next.startsWith("--")) {
        opts[key] = true;
      } else {
        opts[key] = argv[++i];
      }
    } else {
      positional.push(arg);
    }
  }
  return { opts, positional };
}

function unstrippedPathFor(file, scalarDir, simdDir) {
  if (file.endsWith(".simd.wasm")) {
    const stem = file.replace(/\.simd\.wasm$/, ".wasm");
    return path.join(simdDir, stem);
  }
  return path.join(scalarDir, file);
}

function runBatch(opts) {
  const budgetPath = opts.budget || "site/pkg-budget";
  const strippedDir = opts.stripped || "site/pkg";
  const scalarDir =
    opts["unstripped-scalar"] ||
    "target/wasm-unstripped-scalar/wasm32-unknown-unknown/release";
  const simdDir =
    opts["unstripped-simd"] ||
    "target/wasm-unstripped-simd/wasm32-unknown-unknown/release";
  const baselineDir = opts.baseline || "";

  const entries = loadBudgetEntries(budgetPath);
  const results = [];

  for (const { file, budgetBytes } of entries) {
    const strippedPath = path.join(strippedDir, file);
    const strippedBytes = fs.existsSync(strippedPath)
      ? fs.statSync(strippedPath).size
      : null;
    const baselinePath = baselineDir ? path.join(baselineDir, file) : "";
    const v010Bytes =
      baselinePath && fs.existsSync(baselinePath)
        ? fs.statSync(baselinePath).size
        : null;
    const { growthBytes, growthPct } =
      strippedBytes !== null
        ? computeGrowth(strippedBytes, v010Bytes)
        : { growthBytes: null, growthPct: null };

    const unstrippedPath = unstrippedPathFor(file, scalarDir, simdDir);
    const analysis = fs.existsSync(unstrippedPath)
      ? analyzeWasmFile(unstrippedPath)
      : analyzeWasmFile(strippedPath);
    const flags = detectUnusedCodeFlags(file, analysis);

    results.push({
      file,
      budgetBytes,
      strippedBytes,
      v010Bytes,
      growthBytes,
      growthPct,
      codeBytes: analysis.sections.code || 0,
      dataBytes: analysis.sections.data || 0,
      namedCount: analysis.namedCount,
      bodyCount: analysis.bodyCount,
      crates: analysis.crates.slice(0, 10),
      topFunctions: analysis.functions.slice(0, 10),
      categories: analysis.categories,
      genericExtraBytes: analysis.genericExtraBytes,
      topGenericStems: analysis.genericDuplicates.slice(0, 8),
      flags,
    });
  }

  return results;
}

const { opts, positional } = parseCliArgs(process.argv.slice(2));
if (opts.tour) {
  const report = measureWasmTour({
    manifestPath: typeof opts.manifest === "string" ? opts.manifest : "site/demos/manifest.json",
    demosDir: typeof opts.demos === "string" ? opts.demos : "site/demos",
    pkgDir: typeof opts.stripped === "string" ? opts.stripped : "site/pkg",
    unstrippedSimdDir: typeof opts["unstripped-simd"] === "string" ? opts["unstripped-simd"] : "",
  });
  const json = JSON.stringify(report, null, 2) + "\n";
  const outPath = typeof opts.out === "string" ? opts.out : "site/status/wasm-tour.json";
  fs.mkdirSync(path.dirname(outPath), { recursive: true });
  fs.writeFileSync(outPath, json);
  process.stdout.write(json);
} else if (opts.budget) {
  const out = runBatch(opts);
  process.stdout.write(JSON.stringify(out, null, 2) + "\n");
} else if (positional.length === 1) {
  const analysis = analyzeWasmFile(positional[0]);
  const summary = {
    totalBytes: analysis.totalBytes,
    sections: analysis.sections,
    bodyCount: analysis.bodyCount,
    namedCount: analysis.namedCount,
    crates: analysis.crates.slice(0, 15),
    topFunctions: analysis.functions.slice(0, 20),
    categories: analysis.categories,
    genericExtraBytes: analysis.genericExtraBytes,
    topGenericStems: analysis.genericDuplicates.slice(0, 15),
  };
  process.stdout.write(JSON.stringify(summary, null, 2) + "\n");
} else {
  process.stderr.write(
    "Usage: node scripts/wasm-size.js <file.wasm> | --tour [options] | --budget site/pkg-budget [options]\n",
  );
  process.exit(1);
}
