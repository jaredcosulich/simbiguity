// Partition-scoped test selection helpers for `scripts/node-test-select.js`.
// Keeps narrowed runs inside a partition's allowed test list (`--within`) and
// maps Rust/WASM crate edits to partition tests that reference the built bridge.

import fs from "node:fs";
import path from "node:path";

/** Maps a `crates/<crate>/...` path to its built WASM bridge module name. */
export function crateBridgeNameForPath(normPath) {
  const match = /^crates\/([^/]+)\//.exec(String(normPath ?? ""));
  if (!match) return null;
  const underscored = match[1].replaceAll("-", "_");
  return underscored.startsWith("simbiguity_") ? underscored : `simbiguity_${underscored}`;
}

/** Compiles a POSIX glob pattern (`**`, `*`, `?`) into an anchored RegExp. */
export function globPatternToRegex(pattern) {
  const text = String(pattern ?? "");
  let out = "^";
  for (let i = 0; i < text.length; i += 1) {
    const ch = text[i];
    if (ch === "*") {
      if (text[i + 1] === "*") {
        if (text[i + 2] === "/") {
          out += "(?:.+/)?";
          i += 2;
        } else {
          out += ".*";
          i += 1;
        }
      } else {
        out += "[^/]*";
      }
    } else if (ch === "?") {
      out += "[^/]";
    } else if (/[.+^${}()|[\]\\]/.test(ch)) {
      out += `\\${ch}`;
    } else {
      out += ch;
    }
  }
  out += "$";
  return new RegExp(out);
}

function partitionOverlapsWithin(partition, withinSet, normalizePath, repoRoot) {
  const testPatterns = Array.isArray(partition?.testFilePatterns)
    ? partition.testFilePatterns
    : [];
  if (testPatterns.length === 0) return false;
  const excludeRegexes = (Array.isArray(partition?.excludePatterns) ? partition.excludePatterns : [])
    .map((p) => normalizePath(p, repoRoot))
    .filter(Boolean)
    .map((p) => globPatternToRegex(p));

  const eligible = [];
  for (const file of withinSet) {
    if (!excludeRegexes.some((re) => re.test(file))) {
      eligible.push(file);
    }
  }
  if (eligible.length === 0) return false;

  for (const raw of testPatterns) {
    const norm = normalizePath(raw, repoRoot);
    if (!norm) continue;
    if (!/[*?]/.test(norm)) {
      if (eligible.includes(norm)) return true;
      continue;
    }
    const re = globPatternToRegex(norm);
    if (eligible.some((file) => re.test(file))) return true;
  }
  return false;
}

/** Reads `.codeyam/editor.json` partitions overlapping `withinSet` and collects their crate deps and source/input globs. */
export function loadMatchingPartitionScope(repoRoot, withinSet, normalizePath) {
  const dependsOn = new Set();
  const sourceRegexes = [];
  const configPath = path.join(repoRoot, ".codeyam", "editor.json");
  if (!fs.existsSync(configPath)) {
    return { dependsOn, sourceRegexes };
  }
  let parsed;
  try {
    parsed = JSON.parse(fs.readFileSync(configPath, "utf8"));
  } catch {
    return { dependsOn, sourceRegexes };
  }
  const partitions = Array.isArray(parsed?.testPartitions) ? parsed.testPartitions : [];
  for (const partition of partitions) {
    if (!partitionOverlapsWithin(partition, withinSet, normalizePath, repoRoot)) {
      continue;
    }
    for (const dep of Array.isArray(partition?.dependsOn) ? partition.dependsOn : []) {
      if (typeof dep === "string" && dep) dependsOn.add(dep);
    }
    const patterns = [
      ...(Array.isArray(partition?.sourceFilePatterns) ? partition.sourceFilePatterns : []),
      ...(Array.isArray(partition?.testInputs) ? partition.testInputs : []),
    ];
    for (const pattern of patterns) {
      if (typeof pattern === "string" && pattern) {
        sourceRegexes.push(globPatternToRegex(normalizePath(pattern, repoRoot)));
      }
    }
  }
  return { dependsOn, sourceRegexes };
}

/** Returns files in `withinList` whose source text contains an identifier-bounded reference to `bridgeName`. */
export function selectWithinFilesByBridgeName(bridgeName, withinList, repoRoot, escapeRegexFn) {
  const name = String(bridgeName ?? "");
  if (!name) return [];
  const escaped = escapeRegexFn(name);
  const pattern = new RegExp(`(?<![A-Za-z0-9_])${escaped}(?![A-Za-z0-9_])`);
  const hits = [];
  for (const relFile of withinList) {
    const fullPath = path.join(repoRoot, relFile);
    if (!fs.existsSync(fullPath)) continue;
    try {
      const text = fs.readFileSync(fullPath, "utf8");
      if (pattern.test(text)) {
        hits.push(relFile);
      }
    } catch {
      // Ignore unreadable files; partition fallback handles unmapped cases.
    }
  }
  return hits;
}

/** Decides whether unmapped changed paths should fall back to running every test in the partition. */
export function shouldFallbackToWholePartition(
  normalizedChanged,
  repoRoot,
  withinSet,
  normalizePath,
) {
  if (normalizedChanged.length === 0) return true;
  const partitionScope = loadMatchingPartitionScope(repoRoot, withinSet, normalizePath);
  for (const norm of normalizedChanged) {
    if (norm.endsWith(".rs")) return true;
    const crateMatch = /^crates\/([^/]+)\//.exec(norm);
    if (crateMatch) {
      const crateName = crateMatch[1];
      if (partitionScope.dependsOn.size === 0 || partitionScope.dependsOn.has(crateName)) {
        return true;
      }
    }
    if (partitionScope.sourceRegexes.some((re) => re.test(norm))) {
      return true;
    }
  }
  return false;
}

/** Filters graph-selected and WASM-bridge-matched tests strictly to `withinList`, falling back only to `withinList` when in scope. */
export function selectWithinPartitionTests({
  graphSelected,
  normalizedChanged,
  withinList,
  withinSet,
  repoRoot,
  normalizePath,
  escapeRegexFn,
}) {
  const selected = new Set();
  for (const candidate of graphSelected) {
    if (withinSet.has(candidate)) {
      selected.add(candidate);
    }
  }
  for (const norm of normalizedChanged) {
    const bridgeName = crateBridgeNameForPath(norm);
    if (!bridgeName) continue;
    for (const hit of selectWithinFilesByBridgeName(bridgeName, withinList, repoRoot, escapeRegexFn)) {
      selected.add(hit);
    }
  }
  if (selected.size > 0) {
    return [...selected].sort();
  }
  if (shouldFallbackToWholePartition(normalizedChanged, repoRoot, withinSet, normalizePath)) {
    return withinList;
  }
  return [];
}

/** Parses `--within <files...> -- <changed...>` and `--within=a,b <changed...>` CLI arguments. */
export function parseWithinCliArgs(argv) {
  if (!Array.isArray(argv) || argv.length === 0) return null;
  if (argv[0] === "--within") {
    const rest = argv.slice(1);
    const sepIdx = rest.indexOf("--");
    if (sepIdx >= 0) {
      return { within: rest.slice(0, sepIdx), changed: rest.slice(sepIdx + 1) };
    }
    const firstNonTest = rest.findIndex((arg) => !String(arg).endsWith(".test.js"));
    if (firstNonTest >= 0) {
      return { within: rest.slice(0, firstNonTest), changed: rest.slice(firstNonTest) };
    }
    return { within: rest, changed: [] };
  }
  if (typeof argv[0] === "string" && argv[0].startsWith("--within=")) {
    const within = argv[0].slice("--within=".length).split(",").filter(Boolean);
    const rest = argv.slice(1);
    const changed = rest[0] === "--" ? rest.slice(1) : rest;
    return { within, changed };
  }
  return null;
}
