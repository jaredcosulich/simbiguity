// Ratio-budget parsing, enforcement, and history-preserving bench.json merges.

/**
 * Parses `max_ratio <key> <limit>` lines from budget text.
 * Ignores comments, blank lines, two-token native budgets, and `min_ratio`
 * SIMD-speedup floors so both formats coexist in `site/bench-budget.txt`.
 */
export function parseMaxRatioBudgets(text) {
  if (typeof text !== "string") {
    throw new TypeError("budget text must be a string");
  }
  const map = new Map();
  for (const rawLine of text.split(/\r?\n/)) {
    const trimmed = rawLine.trim();
    if (!trimmed || trimmed.startsWith("#")) continue;
    const parts = trimmed.split(/\s+/);
    if (parts[0] !== "max_ratio") continue;
    if (parts.length !== 3) {
      throw new Error(`malformed max_ratio line: ${rawLine}`);
    }
    const limit = Number(parts[2]);
    if (!Number.isFinite(limit) || limit <= 0) {
      throw new Error(`invalid max_ratio limit for ${parts[1]}: ${parts[2]}`);
    }
    map.set(parts[1], limit);
  }
  return map;
}

/** Canonical budget key for a browser-demo entry (`<slug>` or `<slug>_simd`). */
export function budgetKeyForEntry(entry) {
  const slug = entry.slug ?? entry.name.replace(/ \(SIMD\)$/, "");
  const isSimd = entry.variant === "simd" || entry.name.endsWith(" (SIMD)");
  return isSimd ? `${slug}_simd` : slug;
}

/** Filters a budget map to the requested demo slugs and variants for subset runs. */
export function filterBudgetsForSelection(budgets, demos, variants) {
  const allowed = new Set();
  const wantScalar = variants.includes("scalar");
  const wantSimd = variants.includes("simd");
  for (const demo of demos) {
    const slug = typeof demo === "string" ? demo : demo.slug;
    if (wantScalar) allowed.add(slug);
    if (wantSimd) {
      allowed.add(`${slug}_simd`);
      allowed.add(`${slug} (SIMD)`);
    }
  }
  const filtered = new Map();
  for (const [key, limit] of budgets.entries()) {
    if (allowed.has(key)) filtered.set(key, limit);
  }
  return filtered;
}

/**
 * Evaluates all budgeted keys against measured browser-demo entries.
 * Returns `{ ok: boolean, failures: string[] }`.
 */
export function checkDemoRatioBudgets(budgets, entries) {
  const byKey = new Map();
  for (const entry of entries) {
    byKey.set(budgetKeyForEntry(entry), entry);
    byKey.set(entry.name, entry);
  }
  const failures = [];
  for (const [key, limit] of budgets.entries()) {
    const entry = byKey.get(key);
    if (!entry) {
      failures.push(`Missing browser bench result for ${key}`);
      continue;
    }
    if (typeof entry.ratio !== "number" || !Number.isFinite(entry.ratio) || entry.ratio <= 0) {
      failures.push(`Invalid ratio for ${entry.name}: ${entry.ratio}`);
      continue;
    }
    if (entry.ratio > limit) {
      failures.push(
        `Budget exceeded for ${entry.name} (${key}): ratio ${entry.ratio.toFixed(3)}x > max_ratio ${limit.toFixed(3)}x`,
      );
    }
  }
  return { ok: failures.length === 0, failures };
}

/**
 * Returns `true` when `entries` contains at least one non-partial
 * `browser-demo` timing row, distinguishing a full-catalog snapshot from
 * a partial local `--demo` or single-variant run.
 */
export function hasFullCatalogBrowserRows(entries) {
  if (!Array.isArray(entries)) return false;
  return entries.some((row) => row && row.kind === "browser-demo" && row.partial !== true);
}

/**
 * Merges fresh browser-demo entries into existing `bench.json` entries,
 * preserving native entries, untouched demos, and a bounded per-demo history.
 */
export function mergeBenchEntries(existing, fresh, historyLimit = 10) {
  const base = Array.isArray(existing) ? existing : [];
  const cap = Math.max(1, historyLimit);
  const priorByName = new Map(base.map((entry) => [entry.name, entry]));
  const replaced = new Set(fresh.map((entry) => entry.name));

  const kept = base.filter((entry) => !replaced.has(entry.name));
  const updated = fresh.map((entry) => {
    const prev = priorByName.get(entry.name);
    const prevHistory = Array.isArray(prev?.history) ? prev.history : [];
    const snapshot = {
      recordedAt: entry.recordedAt,
      frameP50: entry.frameP50,
      stepP50: entry.stepP50,
      ratio: entry.ratio,
    };
    const nextHistory = [...prevHistory, snapshot].slice(-cap);
    return { ...entry, history: nextHistory };
  });

  return [...kept, ...updated];
}
