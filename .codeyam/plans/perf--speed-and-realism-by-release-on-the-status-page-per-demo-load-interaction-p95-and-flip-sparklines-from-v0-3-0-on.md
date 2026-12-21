---
title: "perf -- Speed and realism by release on the status page: per-demo load, interaction p95 and FLIP sparklines from v0.3.0 on, regressions highlighted"
mode: ui
createdAt: "2026-12-21T21:09:25Z"
prefix: "perf"
order: 17
source: manual
dependsOn: ["perf--every-demo-healthy-on-a-real-gpu-ready-signal-everywhere-blank-and-broken-readout-checks-and-frame-cost-during"]
---

## Summary

The status page gets a new **Speed & realism by release** section. Each demo gets one row showing three things:

- **load time** (ms to `dataset.ready`);
- **interaction frame p95** (ms per frame while its main interaction runs);
- **realism FLIP** (error against the path-traced reference; lower is better).

Each number has a small sparkline that runs from v0.3.0 through v0.4.0 and v0.5.0 to the current build. When a number got worse past its tolerance since the previous release, the sparkline point turns red and the row is highlighted. The cell says by how much (for example "load 2.0 s → 2.6 s, +30%"). A "Regressions only" toggle narrows the table to the rows that slipped. Anyone, including a teacher choosing a demo, can see whether the engine is getting faster and more realistic over time or quietly getting worse.

Today this history does not exist anywhere:

- `site/status/bench.json` and `site/status/report.json` are gitignored and rebuilt on every deploy.
- `flagship-scorecard.json` keeps a `history` array for one demo only.
- The 2026-12-21 real-GPU survey of all 78 demos lives in a scratch file. 22 of those 78 demos never signal ready, and the slowest loads are air 4.0 s, house 3.8 s and clouds 3.1 s.

This plan stores each release's numbers compactly in the repo, one append-only JSONL file per release. It backfills the three existing tags and makes `cargo xtask release` refuse to tag without a snapshot.

## Key Decisions

- **Build on the health sweep. Do not re-measure.** The queued plan `perf--every-demo-healthy-on-a-real-gpu-ready-signal-everywhere-blank-and-broken-readout-checks-and-frame-cost-during` writes `site/status/demo-health.json`, with per-demo ready time and interaction p95 on a real GPU. Realism FLIP already comes from `report.realism`, which `cargo xtask site-report` fills (`xtask/src/site_report_cmd.rs`, CPU path, deterministic). This plan only snapshots, stores, compares and draws. It depends on the health sweep. The realism-for-every-demo plan (`perf--realism-scores-for-every-3d-demo-a-derived-realism-board-with-floors-for-all-of-them`) is not a prerequisite. FLIP sparklines fill in for its ~45 demos as soon as it lands. Until then, the 18 floored demos have FLIP and the rest show "—".
- **Storage layout.** Files live in `site/status/history/`, and all of them are committed:
  - `next.jsonl` is the current build. A sweep on the reference Mac overwrites it.
  - `v0.3.0.jsonl`, `v0.4.0.jsonl` and `v0.5.0.jsonl` are frozen per-release files.
  - `releases.json` is the ordered index. A static site cannot list a directory, so the page needs it.
- **JSONL line format.** Line 1 of each file is a header: `{"release":"v0.5.0","commit":"…","at":"2026-12-21","adapter":"Apple Metal","viewport":"1440x900@2","runs":3}`. Each following line is one demo, sorted by slug, with short keys: `{"d":"air","l":3986,"p":16.7,"f":null,"r":["l"]}`.
  - `l` is load in ms, `p` is interaction p95 in ms, `f` is FLIP, and `r` lists the axes that regressed against the previous release.
  - At about 45 bytes × 78 demos, each release is roughly 3.5 KB. Ten releases stay under 40 KB.
- **Release files are append-only.** Once committed, a `v*.jsonl` file never changes. A repo rule compares each file at HEAD with the commit that first added it. A remeasurement goes into `next.jsonl` and the next release.
- **Regression judgement runs in Rust and is stored in the file.** `xtask perf-history` computes the `r` flags when it writes a snapshot, so the JS only draws them. The tolerances are the scorecard's existing cross-build values in `SCORECARD_TARGETS` (`scripts/browser-bench/scorecard.js`):
  - load must be ≥ 1.25× the previous value **and** ≥ +0.5 s;
  - p95 must be ≥ 1.25× **and** ≥ +3 ms;
  - FLIP must be > previous + 0.01, or above its floor in `site/realism-floor.txt`.

  Measurement noise must clear both the ratio and the absolute delta before a regression is flagged. FLIP is deterministic, so any rise past +0.01 is real.
- **Results are compared only when the adapter and viewport match.** A header that names a different adapter (for example SwiftShader) produces no flags. The page draws a gap marker instead of a red point. This is the speed guard against comparing different machines.
- **Each snapshot uses the median of 3 sweep runs per demo** (`--runs 3`), so one hitch cannot fake a regression.
- **Backfill the existing tags once.** For v0.3.0, v0.4.0 and v0.5.0, check out each tag in a temporary `git worktree`, build its site with that tag's own `scripts/build-site.sh`, and sweep it with HEAD's health runner pointed at that site root.
  - Before v0.5.0 there was no `site/demos/manifest.json` and no ready signal. The runner therefore falls back to the demo directories, and to the first non-blank canvas frame as "ready".
  - FLIP comes from that tag's own `cargo run -p xtask -- site-report` `report.realism`, when the tag has one. Otherwise it is `null`.
  - Backfilled headers carry `"backfilled":true` so the page can label them.
- **Follow-ups (not in this plan):** a per-demo drill-down that charts all sweep runs between releases; wasm bytes per demo (survey total is 56 MB) as a fourth axis; and an RSS/Atom feed of regressions.

## Implementation

### 1. Snapshot, compare and backfill tool

**New file**: `xtask/src/perf_history.rs`

This file contains:

- `PerfLine` and `PerfHeader` structs, written with a small hand-rolled JSONL writer and parser (no serde).
- `fn snapshot(root, release)`. It reads `site/status/demo-health.json` and `site/status/report.json` (`realism[].flip`) and joins them by slug. It loads the previous release named in `releases.json`, then calls `fn regressions(prev, cur, floors) -> Vec<Axis>` using the tolerances above. It writes `site/status/history/next.jsonl`, or `v<version>.jsonl` when passed `--release`.
- `fn backfill(root, tag)` for the worktree flow in Key Decisions. It removes the worktree afterwards.

Every `#[test]` has a `///` teaching comment, and the worked examples use hand-computed thresholds (2.0 s → 2.6 s is +30% and +0.6 s, so it is flagged; 2.0 s → 2.4 s is +20%, so it is not).

### 2. Command wiring

**File**: `xtask/src/main.rs`

Add `mod perf_history;` and a `Some("perf-history")` arm with `snapshot [--release vX.Y.Z]` and `backfill <tag>`, following the existing `run_subcommand` pattern.

### 3. Release refuses to tag without a snapshot

**File**: `xtask/src/release.rs`

`run` calls a new `check_perf_snapshot(root, &tag)` after `check_tree_ready`. This check:

- requires `site/status/history/next.jsonl`, with a header commit equal to HEAD or HEAD's parent;
- renames it to `v<version>.jsonl` and appends the tag to `releases.json`;
- commits these with the folded changelog, so the tag contains its own snapshot.

`--dry-run` reports what is missing. Add tests to `xtask/src/release_tests.rs`.

### 4. History data and sparkline view

**New file**: `site/status/perf-history.js`

This module contains pure functions:

- `historyUrl(search)` supports a same-site `?history=` fixture override, like `scorecardUrl`.
- `loadHistory(base, fetchFn)` fetches `releases.json` plus each JSONL file and returns `null` on any shape error.
- `parseJsonl(text)`.
- `seriesByDemo(releases)` returns per demo `{ load: [...], p95: [...], flip: [...], flags: [...] }`, with `null` gaps.
- `formatDelta(prev, cur, unit)`.

**New file**: `site/status/sparkline.js`

`sparkline(values, flags, { width: 96, height: 20 })` builds an inline SVG with `document.createElementNS`. It draws a polyline with gaps at `null` values, a red dot on flagged points and an end-value label. There is no logic beyond scaling.

Tests go in `site/status/perf-history.test.js` and use the FakeElement pattern from `site/status/realism-section.test.js`.

### 5. The section on the status page

**New file**: `site/status/speed-realism-section.js`

This module provides `renderSpeedRealism(history)`:

- an intro via `renderSectionIntro("speed-realism", "Speed & realism by release", …)`;
- one table row per demo, with cells for load, p95 and FLIP. Each cell holds a sparkline and the latest value, plus a delta when flagged. Flagged rows get the class `regressed`;
- a "Regressions only" checkbox that toggles a class on the table (CSS does the hiding; no re-render);
- a footnote with the adapter and viewport, which labels backfilled releases.

**File**: `site/status/status.js`

Load the history in parallel with bench and scorecard (`Promise.all`), and render the section directly after `scorecardBlock`. Add the `.regressed` and `.spark` styles in `site/status/index.html`.

Add the fixtures `site/status/fixtures/perf-history-regression/releases.json` and `site/status/fixtures/perf-history-regression/*.jsonl`. They contain three releases, and air's load regresses from 2.0 s to 2.6 s.

### 6. Repo rule: history files are valid and frozen

**New file**: `repo-rules/src/perf_history_tests.rs`

This file is registered in `repo-rules/src/lib.rs`. It checks four things:

- every `site/status/history/*.jsonl` parses with `repo-rules/src/json.rs`;
- every file has a header and its demo lines are sorted;
- every `releases.json` entry has a file;
- every `v*.jsonl` file at HEAD is byte-identical to the commit that first added it (`git log --diff-filter=A`).

## Reused existing code

- `site/status/demo-health.json` and `scripts/browser-bench/demo-health.js`, from the queued health-sweep plan. They supply the per-demo ready time and interaction p95, and the real-GPU / SwiftShader refusal.
- `report.realism` (`RealismDemoReport.flip`, `floor_flip` in `xtask/src/report.rs`), filled by `xtask/src/site_report_cmd.rs`, and the floors in `site/realism-floor.txt`.
- The regression tolerances in `SCORECARD_TARGETS` (`scripts/browser-bench/scorecard.js`). The flagship scorecard's `history` array (`site/status/flagship-scorecard.json`) is the one-demo precedent for this format.
- The `release::run` / `check_tree_ready` flow in `xtask/src/release.rs`.
- `el` from `site/status/dom.js`, `renderSectionIntro` and `renderPill`, and the `scorecardUrl` fixture-override pattern in `site/status/scorecard-data.js`.
- The hand-written JSON reader in `repo-rules/src/json.rs`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `perf_history_line_round_trips` | 0 | 0 | required | Number of bytes that differ after writing then parsing a line |
| `perf_history_flags_load_regression` | 1 | 0 | required | 2.0 s → 2.6 s flagged; 2.0 s → 2.4 s gives 0 flags |
| `perf_history_flags_p95_regression` | 1 | 0 | required | 16.8 ms → 22 ms flagged; 16.8 ms → 19 ms gives 0 flags |
| `perf_history_flags_flip_regression` | 1 | 0 | required | 0.090 → 0.105 flagged; 0.090 → 0.095 gives 0 flags (realism guard) |
| `perf_history_skips_comparison_across_adapters` | 0 | 0 | required | Number of flags when the previous header is SwiftShader and the current one is Apple Metal |
| `release_requires_perf_snapshot` | 1 | 0 | required | `release --dry-run` with no `next.jsonl` returns an error |
| `release_history_files_are_append_only` | 0 | 0 | required | Number of `v*.jsonl` files changed since their first commit |
| `speed_realism_section_shows_flip_for_every_floored_demo` | 0 | 0 | required | Number of demos with a `flip` floor in `site/realism-floor.txt` that have no FLIP cell |
| `sparkline_marks_regression_point` | 1 | 0 | required | Number of red dots for one flagged point |
| `perf_history_release_count` | ≥ 3 | — | target | v0.3.0, v0.4.0 and v0.5.0 backfilled |
| `perf_history_bytes_per_release` | ≤ 8192 | — | target | 78 demos at about 45 B per line is about 3.5 KB |
| `speed_realism_history_fetch_kb_10_releases` | ≤ 40 | — | target | Extra bytes the status page downloads (speed guard) |
| `speed_realism_section_render_ms` | ≤ 50 | — | advisory | 10 releases × 78 demos, rendered with the fake DOM |

## Scenarios to Demonstrate

- **Status page with real history.** The "Speed & realism by release" section lists all 78 demos, with load, p95 and FLIP sparklines across v0.3.0, v0.4.0, v0.5.0 and "now". Backfilled releases are labelled, and demos without a FLIP floor show "—".
- **Regression fixture** (`?history=fixtures/perf-history-regression/`). The air row is highlighted, its load sparkline ends in a red dot, and the cell reads "2.0 s → 2.6 s (+30%)".
- **"Regressions only" toggled on.** Only the flagged rows remain.
- **Adapter change.** A fixture release recorded on SwiftShader shows a gap marker and no red points.