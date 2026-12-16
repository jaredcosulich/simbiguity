// Parsing site/pkg-budget/*.txt (or legacy site/pkg-budget.txt), computing growth vs baseline, and selecting audit targets.

import fs from "node:fs";
import path from "node:path";

/** Parse budget text into ordered `{ file, budgetBytes }` entries. */
export function parseBudgetFile(text) {
  if (typeof text !== "string") {
    throw new TypeError("Budget file content must be a string");
  }
  const entries = [];
  for (const rawLine of text.split(/\r?\n/)) {
    const trimmed = rawLine.trim();
    if (!trimmed || trimmed.startsWith("#")) continue;
    const parts = trimmed.split(/\s+/);
    if (parts.length !== 2 || !/^\d+$/.test(parts[1])) {
      throw new Error(`Malformed budget line: ${rawLine}`);
    }
    entries.push({ file: parts[0], budgetBytes: Number(parts[1]) });
  }
  return entries;
}

/**
 * Load ordered `{ file, budgetBytes }` entries from either a directory of
 * per-bundle `*.txt` files (sorted by filename) or a single budget file.
 */
export function loadBudgetEntries(budgetPath) {
  const stat = fs.statSync(budgetPath);
  if (stat.isDirectory()) {
    const files = fs
      .readdirSync(budgetPath)
      .filter((name) => name.endsWith(".txt"))
      .sort();
    if (files.length === 0) {
      throw new Error(`No budget files found in ${budgetPath}`);
    }
    const entries = [];
    for (const file of files) {
      const text = fs.readFileSync(path.join(budgetPath, file), "utf8");
      entries.push(...parseBudgetFile(text));
    }
    return entries;
  }
  return parseBudgetFile(fs.readFileSync(budgetPath, "utf8"));
}

/** Compute byte and percentage growth between `currentBytes` and `baselineBytes`. */
export function computeGrowth(currentBytes, baselineBytes) {
  if (typeof currentBytes !== "number" || currentBytes < 0) {
    throw new RangeError(`Invalid currentBytes: ${currentBytes}`);
  }
  if (baselineBytes === null || baselineBytes === undefined || baselineBytes <= 0) {
    return { growthBytes: null, growthPct: null };
  }
  const growthBytes = currentBytes - baselineBytes;
  const growthPct = (growthBytes / baselineBytes) * 100;
  return { growthBytes, growthPct };
}

/**
 * Select the `topN` largest scalar `.wasm` entries plus `simbiguity_house_wasm.wasm`
 * (if present and not already in the top N).
 */
export function selectAuditTargets(entries, topN = 5) {
  const scalar = entries
    .filter((e) => !e.file.includes(".simd.") && typeof e.currentBytes === "number" && e.currentBytes > 0)
    .sort((a, b) => b.currentBytes - a.currentBytes);

  const selected = scalar.slice(0, topN);
  const houseName = "simbiguity_house_wasm.wasm";
  if (!selected.some((e) => e.file === houseName)) {
    const house = scalar.find((e) => e.file === houseName);
    if (house) selected.push(house);
  }
  return selected;
}
