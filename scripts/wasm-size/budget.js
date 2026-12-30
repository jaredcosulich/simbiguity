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

/** Parse one per-feature allowance file (`+<bytes> <reason>`) into its byte delta. */
function parseAllowanceFile(text, filePath) {
  const lines = [];
  for (const rawLine of text.split(/\r?\n/)) {
    const trimmed = rawLine.trim();
    if (!trimmed || trimmed.startsWith("#")) continue;
    lines.push(trimmed);
  }
  if (lines.length !== 1) {
    throw new Error(
      `Malformed allowance file ${filePath}: expected exactly one '+<bytes> <reason>' line, found ${lines.length}`,
    );
  }
  const match = /^\+(\d+)\s+\S/.exec(lines[0]);
  if (!match) {
    throw new Error(
      `Malformed allowance file ${filePath}: expected '+<bytes> <reason>' (got '${lines[0]}')`,
    );
  }
  return Number(match[1]);
}

/** Sum per-feature allowances under `<budgetDir>/allowances/<artifact>/*.txt`. */
function loadBudgetAllowances(budgetDir) {
  const allowancesDir = path.join(budgetDir, "allowances");
  if (!fs.existsSync(allowancesDir)) {
    return new Map();
  }
  if (!fs.statSync(allowancesDir).isDirectory()) {
    throw new Error(`Allowance store ${allowancesDir} is not a directory`);
  }
  const extras = new Map();
  for (const artifact of fs.readdirSync(allowancesDir).sort()) {
    const artifactDir = path.join(allowancesDir, artifact);
    if (!fs.statSync(artifactDir).isDirectory()) continue;
    const files = fs
      .readdirSync(artifactDir)
      .filter((name) => name.endsWith(".txt"))
      .sort();
    for (const name of files) {
      const filePath = path.join(artifactDir, name);
      const delta = parseAllowanceFile(fs.readFileSync(filePath, "utf8"), filePath);
      extras.set(artifact, (extras.get(artifact) || 0) + delta);
    }
  }
  return extras;
}

/**
 * Load ordered `{ file, budgetBytes }` entries from either a directory of
 * per-bundle `*.txt` files (sorted by filename, with any per-feature
 * `allowances/<file>/*.txt` deltas applied) or a single budget file.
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
    const allowances = loadBudgetAllowances(budgetPath);
    if (allowances.size > 0) {
      const seen = new Set();
      for (const entry of entries) {
        const delta = allowances.get(entry.file);
        if (delta) {
          entry.budgetBytes += delta;
          seen.add(entry.file);
        }
      }
      for (const artifact of allowances.keys()) {
        if (!seen.has(artifact)) {
          throw new Error(`Allowance for unknown budget artifact ${artifact}`);
        }
      }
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
