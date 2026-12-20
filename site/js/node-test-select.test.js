import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import {
  buildTestNamePattern,
  collectAllSiteTestFiles,
  escapeRegex,
  normalizeRelPath,
  runNodeTestSelectCli,
  selectNodeTestFiles,
  stripRegistrySuitePrefix,
} from "../../scripts/node-test-select.js";

function withTempRepo(setup, fn) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "node-test-select-"));
  try {
    setup(root);
    fn(root);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
}

function writeText(root, relPath, content = "") {
  const full = path.join(root, relPath);
  fs.mkdirSync(path.dirname(full), { recursive: true });
  fs.writeFileSync(full, content, "utf8");
}

function writeShard(root, dirKey, entities) {
  const shardPath = path.join(
    root,
    ".codeyam",
    "dependency-graph",
    "shards",
    `${encodeURIComponent(dirKey)}.json`,
  );
  fs.mkdirSync(path.dirname(shardPath), { recursive: true });
  fs.writeFileSync(shardPath, JSON.stringify({ entities }), "utf8");
}

describe("normalizeRelPath", () => {
  // Normalizes relative paths, repeated leading dot-slash prefixes, and Windows separators to POSIX repo-relative paths.
  it("normalizes slashes whitespace and leading dot slash prefixes", () => {
    assert.equal(normalizeRelPath("  ././site\\js\\foo.js  ", "/repo"), "site/js/foo.js");
    assert.equal(normalizeRelPath("", "/repo"), "");
    assert.equal(normalizeRelPath(null, "/repo"), "");
    assert.equal(normalizeRelPath(undefined, "/repo"), "");
  });

  // Converts absolute paths inside the repository root to repo-relative paths while leaving paths outside the root intact.
  it("relativizes absolute paths under repoRoot and preserves outside paths", () => {
    const repoRoot = path.resolve("/tmp/example-repo");
    const inside = path.join(repoRoot, "site", "js", "bridge.js");
    const outside = path.resolve("/var/other/file.js");
    assert.equal(normalizeRelPath(inside, repoRoot), "site/js/bridge.js");
    assert.equal(normalizeRelPath(outside, repoRoot), outside.replaceAll("\\", "/"));
  });
});

describe("stripRegistrySuitePrefix", () => {
  // Strips JUnit XML suite prefixes separated by the registry delimiter so Node test names match --test-name-pattern.
  it("strips single and nested JUnit suite prefixes", () => {
    assert.equal(stripRegistrySuitePrefix("test › decodes a full readout"), "decodes a full readout");
    assert.equal(
      stripRegistrySuitePrefix("outer › inner › verifies edge case"),
      "verifies edge case",
    );
    assert.equal(stripRegistrySuitePrefix("  plain test title  "), "plain test title");
    assert.equal(stripRegistrySuitePrefix(""), "");
    assert.equal(stripRegistrySuitePrefix(null), "");
  });
});

describe("escapeRegex", () => {
  // Escapes regex metacharacters and encodes whitespace and POSIX glob characters as hex escapes so unquoted command substitution stays safe.
  it("escapes regex metacharacters and shell glob whitespace characters", () => {
    const escaped = escapeRegex("a b*c?d[0] (x+y).$^\t\n\r");
    assert.ok(!/[\s*?[\]]/.test(escaped), `must contain no raw whitespace or globs: ${escaped}`);
    const re = new RegExp(`^${escaped}$`);
    assert.ok(re.test("a b*c?d[0] (x+y).$^\t\n\r"));
    assert.ok(!re.test("aXbZcQd0 (x+y).$^\t\n\r"));
  });

  // Leaves plain alphanumeric and hyphenated test names unescaped so simple patterns stay readable.
  it("preserves plain identifier characters unchanged", () => {
    assert.equal(escapeRegex("decodes_state-v2"), "decodes_state-v2");
  });
});

describe("buildTestNamePattern", () => {
  // Builds a single shell-safe pattern or non-capturing alternation while deduplicating suite-prefixed and blank inputs.
  it("builds deduplicated shell safe patterns for empty single and multiple names", () => {
    assert.equal(buildTestNamePattern([]), ".+");
    assert.equal(buildTestNamePattern(["", "   ", "suite › "]), ".+");

    const single = buildTestNamePattern(["test › decodes readout", "other › decodes readout"]);
    assert.equal(single, "decodes\\x20readout");
    assert.ok(new RegExp(single).test("decodes readout"));

    const multi = buildTestNamePattern([
      "suite › handles [a*b]",
      "suite › handles second case",
    ]);
    assert.equal(multi, "(handles\\x20\\x5ba\\x2ab\\x5d|handles\\x20second\\x20case)");
    assert.ok(!/[\s*?[\]]/.test(multi), `pattern must stay shell safe: ${multi}`);
    const multiRe = new RegExp(multi);
    assert.ok(multiRe.test("handles [a*b]"));
    assert.ok(multiRe.test("handles second case"));
    assert.ok(!multiRe.test("unrelated test"));
  });
});

describe("collectAllSiteTestFiles", () => {
  // Collects runnable site tests from dependency-graph shards while skipping non-site shards, malformed JSON, site/pkg files, and deleted files.
  it("collects sorted runnable site tests and skips invalid shards and absent files", () => {
    withTempRepo(
      (root) => {
        writeText(root, "site/boot.test.js");
        writeText(root, "site/js/alpha.test.js");
        writeText(root, "site/pkg/generated.test.js");
        writeText(root, "crates/other.test.js");

        writeShard(root, "site", {
          "site/boot.test.js::t": { filePath: "site/boot.test.js" },
          "site/deleted.test.js::t": { filePath: "site/deleted.test.js" },
        });
        writeShard(root, "site/js", {
          "site/js/alpha.test.js::t": { filePath: "site/js/alpha.test.js" },
          "site/js/alpha.js::fn": { filePath: "site/js/alpha.js" },
          "site/pkg/generated.test.js::t": { filePath: "site/pkg/generated.test.js" },
        });
        writeShard(root, "crates", {
          "crates/other.test.js::t": { filePath: "crates/other.test.js" },
        });
        writeText(root, ".codeyam/dependency-graph/shards/site%2Fbroken.json", "{not-json");
      },
      (root) => {
        assert.deepEqual(collectAllSiteTestFiles(root), [
          "site/boot.test.js",
          "site/js/alpha.test.js",
        ]);
      },
    );
  });

  // Returns an empty array when the dependency-graph shards directory does not exist.
  it("returns empty array when shards directory is absent", () => {
    withTempRepo(
      () => {},
      (root) => {
        assert.deepEqual(collectAllSiteTestFiles(root), []);
      },
    );
  });
});

describe("selectNodeTestFiles", () => {
  // Walks transitive dependency-graph importers and sibling test files to return the minimal sorted test set for changed JS sources.
  it("resolves sibling and transitive importer tests from shards", () => {
    withTempRepo(
      (root) => {
        writeText(root, "site/js/core.js");
        writeText(root, "site/js/core.test.js");
        writeText(root, "site/js/mid.js");
        writeText(root, "site/demos/app/view.test.js");
        writeText(root, "site/js/unrelated.test.js");

        writeShard(root, "site/js", {
          "site/js/core.js::calc": {
            filePath: "site/js/core.js",
            importedBy: ["site/js/mid.js::render"],
          },
          "site/js/mid.js::render": {
            filePath: "site/js/mid.js",
            importedBy: ["site/demos/app/view.test.js::test_view"],
          },
          "site/js/unrelated.test.js::t": { filePath: "site/js/unrelated.test.js" },
        });
      },
      (root) => {
        assert.deepEqual(selectNodeTestFiles(["./site/js/core.js"], root), [
          "site/demos/app/view.test.js",
          "site/js/core.test.js",
        ]);
      },
    );
  });

  // Routes shader edits under site/js/shaders/ to the existing shader test files without sweeping in unrelated unit tests.
  it("selects runnable shader test files for shader edits", () => {
    withTempRepo(
      (root) => {
        writeText(root, "site/js/shaders/pbr.frag");
        writeText(root, "site/js/shader-limits.test.js");
        writeText(root, "site/integration/p0-shader-parity.test.js");
        writeText(root, "site/js/unrelated.test.js");
        writeShard(root, "site/js", {
          "site/js/unrelated.test.js::t": { filePath: "site/js/unrelated.test.js" },
        });
      },
      (root) => {
        assert.deepEqual(selectNodeTestFiles(["site/js/shaders/pbr.frag"], root), [
          "site/integration/p0-shader-parity.test.js",
          "site/js/shader-limits.test.js",
        ]);
      },
    );
  });

  // Selects a newly created test file directly even before it appears in dependency-graph shards, and falls back to all shard tests when nothing matches.
  it("returns direct test files immediately and falls back to all shard tests for unmapped inputs", () => {
    withTempRepo(
      (root) => {
        writeText(root, "site/js/new-feature.test.js");
        writeText(root, "site/boot.test.js");
        writeShard(root, "site", {
          "site/boot.test.js::t": { filePath: "site/boot.test.js" },
        });
      },
      (root) => {
        assert.deepEqual(selectNodeTestFiles(["site/js/new-feature.test.js"], root), [
          "site/js/new-feature.test.js",
        ]);
        assert.deepEqual(selectNodeTestFiles(["scripts/unmapped.js"], root), [
          "site/boot.test.js",
        ]);
        assert.deepEqual(selectNodeTestFiles([], root), ["site/boot.test.js"]);
      },
    );
  });
});

describe("runNodeTestSelectCli", () => {
  // Dispatches --pattern mode to buildTestNamePattern and default file-selection mode to space-joined selectNodeTestFiles output.
  it("handles pattern mode and changed file selection mode", () => {
    assert.equal(
      runNodeTestSelectCli(["--pattern", "test › checks one", "test › checks two"], "/unused"),
      "(checks\\x20one|checks\\x20two)",
    );

    withTempRepo(
      (root) => {
        writeText(root, "site/js/a.test.js");
        writeText(root, "site/js/b.test.js");
      },
      (root) => {
        assert.equal(
          runNodeTestSelectCli(["site/js/b.test.js", "site/js/a.test.js"], root),
          "site/js/a.test.js site/js/b.test.js",
        );
      },
    );
  });
});
