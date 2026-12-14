// Parsing site/pkg-budget.txt, computing growth vs baseline, and selecting audit targets.

/** Parse `site/pkg-budget.txt` text into ordered `{ file, budgetBytes }` entries. */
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
