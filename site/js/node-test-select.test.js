import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import {
  buildTestNamePattern,
  collectAllSiteTestFiles,
  crateBridgeNameForPath,
  escapeRegex,
  normalizeRelPath,
  runNodeTestSelectCli,
  selectNodeTestFiles,
  stripRegistrySuitePrefix,
} from "../../scripts/node-test-select.js";
import {
  globPatternToRegex,
  loadMatchingPartitionScope,
  parseWithinCliArgs,
  selectWithinFilesByBridgeName,
  selectWithinPartitionTests,
  shouldFallbackToWholePartition,
} from "../../scripts/node-test-partition.js";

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

  // Routes shader edits under site/js/shaders/ to the existing shader test files including caustics-parity without sweeping in unrelated unit tests.
  it("selects runnable shader test files for shader edits", () => {
    withTempRepo(
      (root) => {
        writeText(root, "site/js/shaders/pbr.frag");
        writeText(root, "site/js/shader-limits.test.js");
        writeText(root, "site/integration/caustics-parity.test.js");
        writeText(root, "site/integration/p0-shader-parity.test.js");
        writeText(root, "site/js/unrelated.test.js");
        writeShard(root, "site/js", {
          "site/js/unrelated.test.js::t": { filePath: "site/js/unrelated.test.js" },
        });
      },
      (root) => {
        assert.deepEqual(selectNodeTestFiles(["site/js/shaders/pbr.frag"], root), [
          "site/integration/caustics-parity.test.js",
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

  // A Rust-only change under a node-browser dependency must stay inside the partition files rather than widening to all site shard tests.
  it("within_never_widens_past_the_partition", () => {
    withTempRepo(
      (fixtureRoot) => {
        writeText(fixtureRoot, "site/integration/photo-mode.test.js", "import 'simbiguity_house_wasm';");
        writeText(
          fixtureRoot,
          "site/integration/caustics-parity.test.js",
          "import 'simbiguity_render_wasm';",
        );
        writeText(fixtureRoot, "site/js/unrelated.test.js", "// outside partition");
        writeShard(fixtureRoot, "site/js", {
          "site/js/unrelated.test.js::t": { filePath: "site/js/unrelated.test.js" },
        });
        writeShard(fixtureRoot, "site/integration", {
          "site/integration/photo-mode.test.js::t": {
            filePath: "site/integration/photo-mode.test.js",
          },
          "site/integration/caustics-parity.test.js::t": {
            filePath: "site/integration/caustics-parity.test.js",
          },
        });
      },
      (fixtureRoot) => {
        const within = [
          "site/integration/photo-mode.test.js",
          "site/integration/caustics-parity.test.js",
        ];
        const picked = selectNodeTestFiles(
          ["crates/simbiguity-house-wasm/src/lib.rs"],
          fixtureRoot,
          { within },
        );
        const outsideCount = picked.filter((f) => !within.includes(f)).length;
        assert.equal(outsideCount, 0, `selected outside the partition: ${picked}`);
        assert.ok(picked.length > 0, "expected at least one partition test to be selected");
        assert.ok(
          picked.every((f) => within.includes(f)),
          `selected outside the partition: ${picked}`,
        );
      },
    );
  });

  // Maps WASM crate edits to only the within partition files that reference that crate bridge module name.
  it("within_selects_files_referencing_the_changed_bridge", () => {
    withTempRepo(
      (fixtureRoot) => {
        writeText(
          fixtureRoot,
          "site/integration/photo-mode.test.js",
          "loadPkg('simbiguity_house_wasm'); loadPkg('simbiguity_render_wasm');",
        );
        writeText(
          fixtureRoot,
          "site/integration/caustics-parity.test.js",
          "loadPkg('simbiguity_render_wasm');",
        );
        writeText(fixtureRoot, "site/integration/demo-health.test.js", "// no wasm bridge reference");
        writeText(fixtureRoot, "site/js/unrelated.test.js", "loadPkg('simbiguity_house_wasm');");
        writeShard(fixtureRoot, "site/js", {
          "site/js/unrelated.test.js::t": { filePath: "site/js/unrelated.test.js" },
        });
      },
      (fixtureRoot) => {
        const within = [
          "site/integration/caustics-parity.test.js",
          "site/integration/demo-health.test.js",
          "site/integration/photo-mode.test.js",
        ];
        const housePicked = selectNodeTestFiles(
          ["crates/simbiguity-house-wasm/src/lib.rs"],
          fixtureRoot,
          { within },
        );
        assert.ok(housePicked.length <= 19, `expected <= 19 selected files, got ${housePicked.length}`);
        assert.deepEqual(housePicked, ["site/integration/photo-mode.test.js"]);

        const renderPicked = selectNodeTestFiles(
          ["crates/simbiguity-render-wasm/src/lib.rs"],
          fixtureRoot,
          { within },
        );
        assert.ok(renderPicked.length <= 19, `expected <= 19 selected files, got ${renderPicked.length}`);
        assert.deepEqual(renderPicked, [
          "site/integration/caustics-parity.test.js",
          "site/integration/photo-mode.test.js",
        ]);
      },
    );
  });

  // Falls back to the full within set on unmapped Rust edits and returns empty for out-of-scope edits or an empty within list.
  it("handles within partition fallback out of scope edits and empty within list", () => {
    withTempRepo(
      (root) => {
        writeText(root, "site/integration/a.test.js", "// a");
        writeText(root, "site/integration/b.test.js", "// b");
        writeText(root, "site/js/outside.test.js", "// outside");
        writeShard(root, "site/js", {
          "site/js/outside.test.js::t": { filePath: "site/js/outside.test.js" },
        });
        writeText(
          root,
          ".codeyam/editor.json",
          JSON.stringify({
            testPartitions: [
              {
                name: "node-browser",
                dependsOn: ["simbiguity-render-wasm"],
                sourceFilePatterns: ["scripts/realism/**/*.js"],
                testFilePatterns: ["site/integration/a.test.js", "site/integration/b.test.js"],
                testInputs: ["site/status/demo-health.json"],
              },
            ],
          }),
        );
      },
      (root) => {
        const within = ["site/integration/a.test.js", "site/integration/b.test.js"];
        assert.deepEqual(
          selectNodeTestFiles(["crates/simbiguity-core/src/lib.rs"], root, { within }),
          within,
        );
        assert.deepEqual(
          selectNodeTestFiles(["scripts/realism/score.js"], root, { within }),
          within,
        );
        assert.deepEqual(
          selectNodeTestFiles(["site/status/demo-health.json"], root, { within }),
          within,
        );
        assert.deepEqual(selectNodeTestFiles(["README.md"], root, { within }), []);
        assert.deepEqual(selectNodeTestFiles(["README.md"], root, { within: [] }), []);
      },
    );
  });
});

describe("crateBridgeNameForPath", () => {
  // Maps Rust crate paths to underscored simbiguity bridge names and returns null for non-crate or blank inputs.
  it("maps crate paths to bridge module names and rejects non crate paths", () => {
    assert.equal(
      crateBridgeNameForPath("crates/simbiguity-render-wasm/src/lib.rs"),
      "simbiguity_render_wasm",
    );
    assert.equal(
      crateBridgeNameForPath("crates/physics-wasm/src/solver.rs"),
      "simbiguity_physics_wasm",
    );
    assert.equal(
      crateBridgeNameForPath("crates/simbiguity_waves_wasm/Cargo.toml"),
      "simbiguity_waves_wasm",
    );
    assert.equal(crateBridgeNameForPath("site/js/app.js"), null);
    assert.equal(crateBridgeNameForPath(""), null);
    assert.equal(crateBridgeNameForPath(null), null);
  });
});

describe("globPatternToRegex", () => {
  // Compiles recursive double-star, single-star, single-char, and literal metacharacter globs into anchored regexes.
  it("matches recursive single segment wildcard and escaped literal glob patterns", () => {
    const deep = globPatternToRegex("scripts/realism/**/*.js");
    assert.ok(deep.test("scripts/realism/score.js"));
    assert.ok(deep.test("scripts/realism/nested/a/b.js"));
    assert.ok(!deep.test("scripts/realism/score.ts"));

    const trailing = globPatternToRegex("site/js/shaders/**");
    assert.ok(trailing.test("site/js/shaders/pbr.frag"));
    assert.ok(trailing.test("site/js/shaders/sub/water.wgsl"));

    const single = globPatternToRegex("site/demos/*/tour.?.json");
    assert.ok(single.test("site/demos/ocean/tour.1.json"));
    assert.ok(!single.test("site/demos/a/b/tour.1.json"));
    assert.ok(!single.test("site/demos/ocean/tourX1.json"));

    const empty = globPatternToRegex("");
    assert.ok(empty.test(""));
    assert.ok(!empty.test("a"));
  });
});

describe("loadMatchingPartitionScope", () => {
  // Loads dependsOn and source/input glob regexes for matching literal or glob partitions while tolerating missing or corrupt config.
  it("loads scope from overlapping partitions and returns empty on missing or corrupt config", () => {
    withTempRepo(
      () => {},
      (root) => {
        const empty = loadMatchingPartitionScope(root, new Set(["site/a.test.js"]), normalizeRelPath);
        assert.equal(empty.dependsOn.size, 0);
        assert.equal(empty.sourceRegexes.length, 0);
      },
    );

    withTempRepo(
      (root) => {
        writeText(root, ".codeyam/editor.json", "{corrupt-json");
      },
      (root) => {
        const empty = loadMatchingPartitionScope(root, new Set(["site/a.test.js"]), normalizeRelPath);
        assert.equal(empty.dependsOn.size, 0);
        assert.equal(empty.sourceRegexes.length, 0);
      },
    );

    withTempRepo(
      (root) => {
        writeText(
          root,
          ".codeyam/editor.json",
          JSON.stringify({
            testPartitions: [
              {
                name: "other",
                dependsOn: ["simbiguity-unrelated"],
                sourceFilePatterns: ["crates/unrelated/**"],
                testFilePatterns: ["site/js/other.test.js"],
              },
              {
                name: "matched-glob",
                dependsOn: ["simbiguity-render-wasm"],
                sourceFilePatterns: ["scripts/realism/**/*.js"],
                testFilePatterns: ["site/integration/*.test.js"],
                testInputs: ["site/status/demo-health.json"],
              },
              {
                name: "node-excluded",
                dependsOn: ["simbiguity-should-not-leak"],
                excludePatterns: ["site/integration/**", "site/js/shader-limits.test.js"],
                sourceFilePatterns: ["site/js/**/*.js"],
                testFilePatterns: ["site/js/**/*.test.js"],
              },
            ],
          }),
        );
      },
      (root) => {
        const scope = loadMatchingPartitionScope(
          root,
          new Set(["site/integration/photo-mode.test.js", "site/js/shader-limits.test.js"]),
          normalizeRelPath,
        );
        assert.deepEqual([...scope.dependsOn], ["simbiguity-render-wasm"]);
        assert.ok(scope.sourceRegexes.some((re) => re.test("scripts/realism/a.js")));
        assert.ok(scope.sourceRegexes.some((re) => re.test("site/status/demo-health.json")));
        assert.ok(!scope.sourceRegexes.some((re) => re.test("crates/unrelated/lib.rs")));
        assert.ok(!scope.sourceRegexes.some((re) => re.test("site/js/node-test-select.test.js")));
      },
    );
  });
});

describe("selectWithinFilesByBridgeName", () => {
  // Matches only whole identifier references to the bridge name so shorter names never false-match longer bridge identifiers.
  it("enforces identifier boundaries and ignores absent files or blank bridge names", () => {
    withTempRepo(
      (root) => {
        writeText(root, "site/integration/wasm.test.js", "import '../pkg/simbiguity_render_wasm.js';");
        writeText(root, "site/integration/core.test.js", "const mod = 'simbiguity_render';");
      },
      (root) => {
        const within = [
          "site/integration/wasm.test.js",
          "site/integration/core.test.js",
          "site/integration/missing.test.js",
        ];
        assert.deepEqual(
          selectWithinFilesByBridgeName("simbiguity_render", within, root, escapeRegex),
          ["site/integration/core.test.js"],
        );
        assert.deepEqual(
          selectWithinFilesByBridgeName("simbiguity_render_wasm", within, root, escapeRegex),
          ["site/integration/wasm.test.js"],
        );
        assert.deepEqual(selectWithinFilesByBridgeName("", within, root, escapeRegex), []);
      },
    );
  });
});

describe("shouldFallbackToWholePartition", () => {
  // Returns true for empty changes, unmapped Rust files, dependsOn crate files, and partition source/input matches while returning false for unrelated files.
  it("decides whole partition fallback from changed paths and partition scope", () => {
    withTempRepo(
      (root) => {
        writeText(
          root,
          ".codeyam/editor.json",
          JSON.stringify({
            testPartitions: [
              {
                name: "node-browser",
                dependsOn: ["simbiguity-house-wasm"],
                sourceFilePatterns: ["scripts/browser-bench/**/*.js"],
                testFilePatterns: ["site/integration/photo-mode.test.js"],
                testInputs: ["site/js/shaders/**"],
              },
            ],
          }),
        );
      },
      (root) => {
        const withinSet = new Set(["site/integration/photo-mode.test.js"]);
        assert.equal(shouldFallbackToWholePartition([], root, withinSet, normalizeRelPath), true);
        assert.equal(
          shouldFallbackToWholePartition(["crates/any/src/lib.rs"], root, withinSet, normalizeRelPath),
          true,
        );
        assert.equal(
          shouldFallbackToWholePartition(
            ["crates/simbiguity-house-wasm/Cargo.toml"],
            root,
            withinSet,
            normalizeRelPath,
          ),
          true,
        );
        assert.equal(
          shouldFallbackToWholePartition(
            ["crates/simbiguity-other/Cargo.toml"],
            root,
            withinSet,
            normalizeRelPath,
          ),
          false,
        );
        assert.equal(
          shouldFallbackToWholePartition(
            ["site/js/shaders/pbr.frag"],
            root,
            withinSet,
            normalizeRelPath,
          ),
          true,
        );
        assert.equal(
          shouldFallbackToWholePartition(["docs/notes.md"], root, withinSet, normalizeRelPath),
          false,
        );
      },
    );
  });
});

describe("selectWithinPartitionTests", () => {
  // Combines graph hits inside within and bridge matches, falling back to withinList only when in scope and never returning outside files.
  it("intersects graph hits adds bridge hits and respects out of scope emptiness", () => {
    withTempRepo(
      (root) => {
        writeText(root, "site/integration/a.test.js", "import 'simbiguity_waves_wasm';");
        writeText(root, "site/integration/b.test.js", "// plain");
      },
      (root) => {
        const withinList = ["site/integration/a.test.js", "site/integration/b.test.js"];
        const withinSet = new Set(withinList);
        assert.deepEqual(
          selectWithinPartitionTests({
            graphSelected: new Set(["site/js/outside.test.js", "site/integration/b.test.js"]),
            normalizedChanged: ["crates/simbiguity-waves-wasm/src/lib.rs"],
            withinList,
            withinSet,
            repoRoot: root,
            normalizePath: normalizeRelPath,
            escapeRegexFn: escapeRegex,
          }),
          ["site/integration/a.test.js", "site/integration/b.test.js"],
        );
        assert.deepEqual(
          selectWithinPartitionTests({
            graphSelected: new Set(["site/js/outside.test.js"]),
            normalizedChanged: ["site/js/unrelated.js"],
            withinList,
            withinSet,
            repoRoot: root,
            normalizePath: normalizeRelPath,
            escapeRegexFn: escapeRegex,
          }),
          [],
        );
      },
    );
  });
});

describe("parseWithinCliArgs", () => {
  // Parses --within with explicit double-dash separator, implicit test-file boundary, and equals-comma form while returning null for other modes.
  it("parses all within CLI forms and returns null for non within argv", () => {
    assert.deepEqual(
      parseWithinCliArgs([
        "--within",
        "site/a.test.js",
        "site/b.test.js",
        "--",
        "site/b.test.js",
        "crates/simbiguity-render-wasm/src/lib.rs",
      ]),
      {
        within: ["site/a.test.js", "site/b.test.js"],
        changed: ["site/b.test.js", "crates/simbiguity-render-wasm/src/lib.rs"],
      },
    );
    assert.deepEqual(
      parseWithinCliArgs(["--within", "site/a.test.js", "crates/simbiguity-render-wasm/src/lib.rs"]),
      {
        within: ["site/a.test.js"],
        changed: ["crates/simbiguity-render-wasm/src/lib.rs"],
      },
    );
    assert.deepEqual(parseWithinCliArgs(["--within", "site/a.test.js"]), {
      within: ["site/a.test.js"],
      changed: [],
    });
    assert.deepEqual(
      parseWithinCliArgs(["--within=site/a.test.js,site/b.test.js", "--", "README.md"]),
      {
        within: ["site/a.test.js", "site/b.test.js"],
        changed: ["README.md"],
      },
    );
    assert.deepEqual(
      parseWithinCliArgs(["--within=site/a.test.js", "README.md"]),
      {
        within: ["site/a.test.js"],
        changed: ["README.md"],
      },
    );
    assert.equal(parseWithinCliArgs(["site/a.test.js"]), null);
    assert.equal(parseWithinCliArgs([]), null);
  });
});

describe("runNodeTestSelectCli", () => {
  // Dispatches --pattern mode, --within mode, and default file-selection mode to the matching selector output.
  it("handles pattern mode within mode and changed file selection mode", () => {
    assert.equal(
      runNodeTestSelectCli(["--pattern", "test › checks one", "test › checks two"], "/unused"),
      "(checks\\x20one|checks\\x20two)",
    );

    withTempRepo(
      (root) => {
        writeText(root, "site/js/a.test.js");
        writeText(root, "site/js/b.test.js");
        writeText(root, "site/integration/photo-mode.test.js", "import 'simbiguity_house_wasm';");
        writeText(root, "site/integration/demo-health.test.js", "// no bridge");
      },
      (root) => {
        assert.equal(
          runNodeTestSelectCli(["site/js/b.test.js", "site/js/a.test.js"], root),
          "site/js/a.test.js site/js/b.test.js",
        );
        assert.equal(
          runNodeTestSelectCli(
            [
              "--within",
              "site/integration/photo-mode.test.js",
              "site/integration/demo-health.test.js",
              "--",
              "crates/simbiguity-house-wasm/src/lib.rs",
            ],
            root,
          ),
          "site/integration/photo-mode.test.js",
        );
        assert.equal(
          runNodeTestSelectCli(
            [
              "--within=site/integration/photo-mode.test.js,site/integration/demo-health.test.js",
              "README.md",
            ],
            root,
          ),
          "",
        );
      },
    );
  });
});
