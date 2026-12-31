#!/usr/bin/env node
// Selects minimal Node test files for changed paths or builds a safe
// --test-name-pattern regex for targeted `node --test` invocations.
//
// Usage:
//   node scripts/node-test-select.js <changed-file...>
//   node scripts/node-test-select.js --within <allowed-test...> -- <changed-file...>
//   node scripts/node-test-select.js --pattern <test-name...>

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  crateBridgeNameForPath,
  parseWithinCliArgs,
  selectWithinPartitionTests,
} from "./node-test-partition.js";

export { crateBridgeNameForPath };

const SHADER_TEST_FILES = [
  "site/js/shader-limits.test.js",
  "site/js/water-shader.test.js",
  "site/integration/caustics-parity.test.js",
  "site/integration/clouds-parity.test.js",
  "site/integration/gpu-sim-parity.test.js",
  "site/integration/p0-shader-parity.test.js",
  "site/integration/p1-p2-shader-parity.test.js",
  "site/integration/refraction-parity.test.js",
  "site/integration/shadow-parity.test.js",
  "site/integration/webgpu-photo-parity.test.js",
  "site/integration/webgpu-prototype.test.js",
  "site/integration/webgpu-renderer-parity.test.js",
];

/** Normalizes a path to a repo-relative POSIX path without leading `./`. */
export function normalizeRelPath(rawPath, repoRoot) {
  let text = String(rawPath ?? "").trim().replaceAll("\\", "/");
  if (!text) return "";
  if (repoRoot && path.isAbsolute(text)) {
    const rel = path.relative(repoRoot, text).replaceAll("\\", "/");
    if (!rel.startsWith("..")) {
      text = rel;
    }
  }
  while (text.startsWith("./")) {
    text = text.slice(2);
  }
  return text;
}

/** Strips JUnit-XML suite prefixes (e.g. `test › foo` -> `foo`). */
export function stripRegistrySuitePrefix(testName) {
  const text = String(testName ?? "");
  const sep = " › ";
  const idx = text.lastIndexOf(sep);
  return (idx >= 0 ? text.slice(idx + sep.length) : text).trim();
}

const SHELL_SAFE_REGEX_ESCAPES = {
  " ": "\\x20",
  "\t": "\\x09",
  "\n": "\\x0a",
  "\r": "\\x0d",
  "*": "\\x2a",
  "?": "\\x3f",
  "[": "\\x5b",
  "]": "\\x5d",
};

/** Escapes regular-expression metacharacters and shell whitespace/glob characters. */
export function escapeRegex(text) {
  return String(text).replace(
    /[.*+?^${}()|[\]\\\s]/g,
    (ch) => SHELL_SAFE_REGEX_ESCAPES[ch] ?? `\\${ch}`,
  );
}

/** Builds a shell-safe `--test-name-pattern` regex matching any of the supplied test names. */
export function buildTestNamePattern(rawNames) {
  const cleaned = [];
  const seen = new Set();
  for (const raw of rawNames) {
    const stripped = stripRegistrySuitePrefix(raw);
    if (!stripped || seen.has(stripped)) continue;
    seen.add(stripped);
    cleaned.push(escapeRegex(stripped));
  }
  if (cleaned.length === 0) return ".+";
  if (cleaned.length === 1) return cleaned[0];
  return `(${cleaned.join("|")})`;
}

function readShardJson(shardPath) {
  if (!fs.existsSync(shardPath)) return null;
  try {
    const parsed = JSON.parse(fs.readFileSync(shardPath, "utf8"));
    if (!parsed || typeof parsed.entities !== "object" || parsed.entities === null) {
      return null;
    }
    return parsed;
  } catch {
    return null;
  }
}

// Collects all known site test files from the dependency-graph shards.
export function collectAllSiteTestFiles(repoRoot) {
  const shardsDir = path.join(repoRoot, ".codeyam", "dependency-graph", "shards");
  const out = new Set();
  if (!fs.existsSync(shardsDir)) return [];

  for (const name of fs.readdirSync(shardsDir)) {
    if (!name.endsWith(".json") || !name.startsWith("site")) continue;
    const shard = readShardJson(path.join(shardsDir, name));
    if (!shard) continue;
    for (const entity of Object.values(shard.entities)) {
      const rel = entity && typeof entity.filePath === "string" ? entity.filePath : "";
      if (isRunnableSiteTest(rel, repoRoot)) {
        out.add(rel);
      }
    }
  }
  return [...out].sort();
}

function loadShard(shardsDir, relFile, cache) {
  const dir = path.posix.dirname(relFile);
  if (cache.has(dir)) return cache.get(dir);
  const parsed = readShardJson(path.join(shardsDir, `${encodeURIComponent(dir)}.json`));
  cache.set(dir, parsed);
  return parsed;
}

function isRunnableSiteTest(relPath, repoRoot) {
  return (
    relPath.startsWith("site/") &&
    !relPath.startsWith("site/pkg/") &&
    relPath.endsWith(".test.js") &&
    fs.existsSync(path.join(repoRoot, relPath))
  );
}

function directTestsForChangedPath(normPath, repoRoot) {
  const matches = [];
  if (normPath.startsWith("site/js/shaders/")) {
    for (const shaderTest of SHADER_TEST_FILES) {
      if (isRunnableSiteTest(shaderTest, repoRoot)) {
        matches.push(shaderTest);
      }
    }
  }
  if (normPath.endsWith(".js") && !normPath.endsWith(".test.js")) {
    const sibling = `${normPath.slice(0, -3)}.test.js`;
    if (isRunnableSiteTest(sibling, repoRoot)) {
      matches.push(sibling);
    }
  }
  return matches;
}

function extractImporterFiles(shard, relFile) {
  if (!shard) return [];
  const importers = [];
  for (const entity of Object.values(shard.entities)) {
    if (!entity || entity.filePath !== relFile || !Array.isArray(entity.importedBy)) {
      continue;
    }
    for (const importerKey of entity.importedBy) {
      const sep = importerKey.indexOf("::");
      importers.push(sep >= 0 ? importerKey.slice(0, sep) : importerKey);
    }
  }
  return importers;
}

function collectGraphSelectedTests(normalizedChanged, repoRoot) {
  const shardsDir = path.join(repoRoot, ".codeyam", "dependency-graph", "shards");
  const shardCache = new Map();
  const visited = new Set();
  const queue = [];
  const graphSelected = new Set();

  const enqueue = (relPath) => {
    const norm = normalizeRelPath(relPath, repoRoot);
    if (!norm || visited.has(norm)) return;
    visited.add(norm);
    queue.push(norm);
  };

  for (const norm of normalizedChanged) {
    enqueue(norm);
    for (const directTest of directTestsForChangedPath(norm, repoRoot)) {
      graphSelected.add(directTest);
    }
  }

  while (queue.length > 0) {
    const current = queue.shift();
    if (isRunnableSiteTest(current, repoRoot)) {
      graphSelected.add(current);
    }
    const shard = loadShard(shardsDir, current, shardCache);
    for (const importerFile of extractImporterFiles(shard, current)) {
      enqueue(importerFile);
    }
  }

  return graphSelected;
}

// Resolves changed repo-relative paths to the minimal set of affected site test files.
export function selectNodeTestFiles(changedPaths, repoRoot, options = {}) {
  const hasWithin = Boolean(options && Array.isArray(options.within));
  const withinList = hasWithin
    ? [...new Set(options.within.map((f) => normalizeRelPath(f, repoRoot)).filter(Boolean))].sort()
    : null;
  if (hasWithin && withinList.length === 0) {
    return [];
  }

  const normalizedChanged = changedPaths
    .map((raw) => normalizeRelPath(raw, repoRoot))
    .filter(Boolean);
  const graphSelected = collectGraphSelectedTests(normalizedChanged, repoRoot);

  if (hasWithin) {
    return selectWithinPartitionTests({
      graphSelected,
      normalizedChanged,
      withinList,
      withinSet: new Set(withinList),
      repoRoot,
      normalizePath: normalizeRelPath,
      escapeRegexFn: escapeRegex,
    });
  }

  if (graphSelected.size === 0) {
    return collectAllSiteTestFiles(repoRoot);
  }
  return [...graphSelected].sort();
}

/** CLI entry point for `--pattern`, `--within`, and changed-file test selection modes. */
export function runNodeTestSelectCli(argv, repoRoot) {
  if (argv[0] === "--pattern") {
    return buildTestNamePattern(argv.slice(1));
  }
  const withinParsed = parseWithinCliArgs(argv);
  if (withinParsed) {
    return selectNodeTestFiles(withinParsed.changed, repoRoot, {
      within: withinParsed.within,
    }).join(" ");
  }
  return selectNodeTestFiles(argv, repoRoot).join(" ");
}

const THIS_FILE = fileURLToPath(import.meta.url);
if (process.argv[1] && path.resolve(process.argv[1]) === THIS_FILE) {
  const repoRoot = path.resolve(path.dirname(THIS_FILE), "..");
  process.stdout.write(`${runNodeTestSelectCli(process.argv.slice(2), repoRoot)}\n`);
}
