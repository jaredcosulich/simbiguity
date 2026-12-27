---
title: "Perf-history tests read the newest release in releases.json, not next.jsonl"
mode: backend
createdAt: "2026-12-26T22:22:06Z"
source: manual
---

## Summary

`main` is red because two perf-history tests read `site/status/history/next.jsonl`, and the v0.6.0 release deleted that file as designed. `speed_realism_history_fetch_kb_10_releases` and `speed_realism_section_render_ms` in `site/status/perf-history.test.js` load it with `fs.readFileSync` to get one release's worth of real demo rows, then fail with `ENOENT`. The release contract is that `next.jsonl` exists only between a reference-Mac sweep and the next release: `cargo xtask release` turns it into `v<version>.jsonl` and removes it. So the tests must read the newest file that `releases.json` names, never `next.jsonl` by name. This fix still holds after the next release and after the next sweep.

## Investigation

Evidence gathered 2026-12-26 (UTC):

- **CI run 51870783960 on `main` (commit 41290218), job `site`, both attempts** (jobs 160367333571 and 160392894193): `not ok 3 - speed_realism_history_fetch_kb_10_releases` and `not ok 3 - speed_realism_section_render_ms`, each with `ENOENT: no such file or directory, open '.../site/status/history/next.jsonl'`. Attempt 2 also hit an unrelated timing flake (`photo_mode_idle_cost_while_moving`), which the queued plan `ci-timing-ratios-that-survive-runner-noise-and-a-timeout-on-every-job` covers. That plan names this ENOENT as out of scope.
- **Release commit 41290218** (`release: snapshot performance history for v0.6.0`) is exactly `rename site/status/history/{next.jsonl => v0.6.0.jsonl}` plus `releases.json` going from `[..., "v0.5.0", "next"]` to `[..., "v0.5.0", "v0.6.0"]`. The tree now has `releases.json`, `v0.3.0.jsonl` … `v0.6.0.jsonl` and no `next.jsonl`.
- **The rename is the contract, not an accident.** `promote_next_snapshot` in `xtask/src/perf_history_io.rs:320` writes `<tag>.jsonl` with the header's `release` set to the tag, calls `fs::remove_file(&next_path)`, and drops `"next"` from the index (`index.retain(|entry| entry != "next")`). `release_tags_only_a_clean_checked_version` in `xtask/src/release_tests.rs` asserts `!dir.join("site/status/history/next.jsonl").exists()` after a release. `snapshot_with_inputs` in `xtask/src/perf_history.rs` writes `next.jsonl` again and re-adds `"next"` to the index only on the next `cargo xtask perf-history snapshot` sweep. The originating plan (`.codeyam/plans/completed/perf--speed-and-realism-by-release-on-the-status-page-per-demo-load-interaction-p95-and-flip-sparklines-from-v0-3-0-on.md`) says the same: "`next.jsonl` is the current build. A sweep on the reference Mac overwrites it."
- **The two failing tests** read the file directly:
  - `site/status/perf-history.test.js:256` (`speed_realism_history_fetch_kb_10_releases`) reads `history/next.jsonl`, then renames each copy with `realText.replace('"release":"next"', …)`. Against a frozen `v0.6.0.jsonl` that string replace silently does nothing. That does not change the byte count much, but it shows the test was written assuming `next`.
  - `site/status/perf-history.test.js:402` (`speed_realism_section_render_ms`) reads `history/next.jsonl` on its first line and spreads its header into 10 synthetic releases.
  - Nothing else in `site/` or `scripts/` reads `next.jsonl` by name. `site/status/speed-realism-section.js:23` only maps the id `"next"` to the label "now".
- **Why the release did not catch it:** `cargo xtask release` commits the promotion and pushes it directly to `main`. It runs no site tests, so CI on `main` was the first thing to run these tests against the post-release tree.
- `speed_realism_section_shows_flip_for_every_floored_demo` in the same file already goes through the history index rather than a hardcoded filename, and it passes.

## Key Decisions

- **Read the newest entry of `releases.json`, not `next.jsonl`.** The last id in `site/status/history/releases.json` is `next` between a sweep and a release, and `vX.Y.Z` right after a release. Either way it names a committed file holding the most recent real per-demo rows, which is what both tests need as a size and shape sample. This works in both states, so the next release does not break it again.
- **Do not make the release create a fresh `next.jsonl`.** The status page labels `next` as "now". A copied or empty `next.jsonl` would show the previous release's numbers as current measurements, or would fail `parseJsonl`. A sweep on the reference Mac is the only legitimate producer, and the release deliberately leaves the file absent until then.
- **Assertions and budgets are unchanged.** The 40 KB fetch budget and the 50 ms render budget stay exactly as they are. Only the source of the sample rows changes, so test expectations are untouched.
- **Rewrite the header `release` value with a regex, not a literal `"next"` replace,** so that each of the 10 synthetic copies really carries its own id whichever file was the sample.
- **Declined:** a new guard that forbids reading `next.jsonl` by name. Both readers are fixed here through one shared helper, the repo rule already checks that every `releases.json` entry has a file, and a lint for one filename would be a premature abstraction.

## Implementation

### 1. One helper that loads the newest committed history file

**File**: `site/status/perf-history.test.js`

Add a small module-local helper next to the existing `__dirname` / `SITE_DIR` constants. It reads `history/releases.json`, takes the last id, asserts that `history/<id>.jsonl` exists (the failure message names the id and the file, so a broken index fails clearly), and returns `{ id, text }`.

### 2. Point both failing tests at it

**File**: `site/status/perf-history.test.js`

- `speed_realism_history_fetch_kb_10_releases`: replace the `next.jsonl` read with the helper. Build each synthetic file with `text.replace(/"release":"[^"]*"/, `"release":"${id}"`)` so each header carries its own id.
- `speed_realism_section_render_ms`: replace the `next.jsonl` read with the helper and keep the rest of the test as it is.
- Update the `//` description comment above each `it()` so it says the sample is "the newest committed release in releases.json". The audit parses these comments.

## Reused existing code

- `loadHistory` and `parseJsonl` from `site/status/perf-history.js` (the code under test; unchanged)
- `promote_next_snapshot` in `xtask/src/perf_history_io.rs` and `snapshot_with_inputs` in `xtask/src/perf_history.rs`, which define the next.jsonl lifecycle the fix follows (unchanged)
- `release_tags_only_a_clean_checked_version` in `xtask/src/release_tests.rs`, which pins that a release removes `next.jsonl`
- Nothing equivalent exists today: no test helper in `site/status/` resolves the newest history file. Both readers hardcode `next.jsonl`.

## Reproduction Test

The two existing tests are already the red reproduction on the current tree. No new test is needed, and their assertions are not changed.

**Target**: `site/status/perf-history.test.js`. Run with `codeyam-editor editor refresh-tests --test speed_realism_history_fetch_kb_10_releases` and `codeyam-editor editor refresh-tests --test speed_realism_section_render_ms`.

- `speed_realism_history_fetch_kb_10_releases`: red today with `ENOENT … site/status/history/next.jsonl`.
- `speed_realism_section_render_ms`: red today with the same ENOENT.

Status: PROPOSED. Confirm red at execution. The expected failure is `ENOENT: no such file or directory, open '.../site/status/history/next.jsonl'` in both tests. Both go green once they read the newest `releases.json` entry (`v0.6.0` today).

To prove the fix holds in both lifecycle states, also run the file once with a temporary, uncommitted `next.jsonl` that is a copy of `v0.6.0.jsonl` with `"release":"next"` and `"next"` appended to `releases.json`, then revert it.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `speed_realism_history_fetch_kb_10_releases` | ≤ 40 | — | target | KB for 10 synthetic releases built from the newest committed file; budget unchanged |
| `speed_realism_section_render_ms` | ≤ 50 | — | advisory | ms to render 10 releases; budget unchanged |

## Scenarios to Demonstrate

- Post-release tree (today): `releases.json` ends in `v0.6.0`, there is no `next.jsonl`, and both tests pass
- Post-sweep tree: `releases.json` ends in `next` and `next.jsonl` exists, and both tests pass (local temporary check, not committed)
- Broken index: the last `releases.json` entry has no file, and the helper fails with a message naming the missing id
- The `site` job on `main` goes green on these two tests