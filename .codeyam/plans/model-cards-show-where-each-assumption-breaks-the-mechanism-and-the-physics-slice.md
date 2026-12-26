---
title: "Model cards show where each assumption breaks: the mechanism and the physics slice"
mode: ui
createdAt: "2026-12-26T22:45:37Z"
source: manual
---

## Summary

A model card lists the assumptions behind each simulation capability, for example "the textbook pendulum period holds only for small swings". The point of an assumption is the place where it stops being true, but a learner reading the card can almost never see that place demonstrated. Today an assumption is a plain string. Only 18 of the repo's **615** assumptions even mention a test name, and only in free text. None link to a demo that shows the edge. The 49 in obs-2d9addc65c23 was the count on 2026-12-06; the corpus has grown about twelvefold since.

This plan builds the mechanism and one complete first slice:

- An assumption can name a **breaks** test (a fast test that shows the assumption failing) and a **watch** demo link (the same edge, live).
- A repo rule checks that both resolve.
- The status page model card shows "Watch it break" next to every assumption that has one, and reports overall coverage, so the remaining work is visible.
- The `simbiguity-physics` cards get their edges filled in: 8 assumptions, of which 4 already have the test and 4 need a new one.

Later crates are follow-up plans, one per engine, each reusing this mechanism. Their size makes splitting necessary.

## Investigation

- **Where cards live:** one file per capability at `crates/<crate>/capabilities/<slug>.toml`. The loader and migration are in `repo-rules/src/capabilities_store.rs`, and the format is documented at the top of `repo-rules/src/capabilities.rs`. In `Capability` (`repo-rules/src/capabilities.rs`), `assumptions: Vec<String>` carries the doc "Where a test shows the edge of an assumption, the assumption names it". That convention lives in free text only.
- **Counts on 2026-12-26:** 285 capability files, 246 with assumptions, 615 assumptions in all. The largest crates are physics 72, circuits 45, audio 23, chemistry 22, plants 21, optics 19, sky 19, colour 18 and waves 17.
- **The parser:** it is hand-rolled (`repo-rules/src/capabilities.rs`, around lines 84–257) and rejects unknown keys. It already parses inline tables inside arrays for `references` (`{ title = …, url = … }`).
- **Existing validator to extend:** `every_proves_entry_in_the_repo_matches_a_test` (`repo-rules/src/capabilities_tests.rs:294`) uses `dangling_proves` (`repo-rules/src/capabilities.rs:378`) and `source_tests` (`repo-rules/src/capabilities.rs:337`). It reads source without running tests, so it takes milliseconds. `xtask/src/site_report_cmd.rs` reuses it.
- **Site rendering:** `site/status/assumption-list.js` renders each assumption as a plain bullet inside the card's `<details>` (`site/status/model-card.js`). Its tests are in `site/status/model-card.test.js`. The data reaches the site through `xtask/src/report.rs` → `xtask/src/report_json.rs`.
- **The physics demo already restores state from the URL:** `parseState` in `site/demos/physics/state.js` reads `#preset=&integrator=&timeScale=&restitution=&friction=&wind=`. It has no pendulum amplitude parameter.
- **The first slice's assumptions,** verbatim from `crates/simbiguity-physics/capabilities/`:

| File | Assumption | Edge test | Demo |
|---|---|---|---|
| `springs-and-rods.toml` | "The textbook period T = 2π√(L/g) holds only for small swings…" | exists: `pendulum_large_angle` (`crates/simbiguity-physics/src/world_tests.rs:83`) | `#preset=pendulum&angle=90` (new `angle`) |
| `springs-and-rods.toml` | "Rods are massless and never stretch; the solver corrects their length a little each step…" | new: at a large `dt` the rod-length drift exceeds tolerance | `#preset=chain&timeScale=4` |
| `integrators.toml` | "Explicit Euler adds energy on every step…" | exists: `undamped_spring_energy_grows_under_euler` (`world_tests.rs:239`) | `#preset=spring&integrator=explicit` |
| `gravity-and-orbits-kepler-checked.toml` | "…explicit Euler spirals outward (circular_orbit_euler_explodes)." | exists: `circular_orbit_euler_explodes` (`crates/simbiguity-physics/src/gravity_tests.rs:89`) | `#preset=orbit&integrator=explicit` |
| `collisions-and-restitution.toml` | "Contacts are found at the end of each step, so a ball moving more than its own radius in one step can pass through another." | new: speed·dt > 2r tunnels through, slower does not | `#preset=cradle` (+ a speed parameter if needed) |
| `friction.toml` | "One coefficient μ serves as both static and kinetic friction." | new: a pull just above μmg starts the block at once, with no stick-slip jump | `#preset=sliding_block&friction=0.2` |
| `friction.toml` | "Friction does not depend on speed or contact area." | new: stopping distance equals v²/(2μg) at two contact areas | `#preset=sliding_block` |
| `damped-and-driven-oscillators-resonance.toml` | "The spring stays linear however far it is driven." | exists in substance; add a test that the amplitude grows without saturating | `#preset=driven_oscillator` |

## Key Decisions

- **Inline tables in `assumptions`, plain strings still valid.** `{ text = "…", breaks = "world_tests::pendulum_large_angle", watch = "demos/physics/#preset=pendulum&angle=90" }`. All 615 existing strings keep parsing, and no bulk migration is needed. This is the same inline-table syntax `references` already uses.
- **`breaks` resolves like `proves`.** It reuses `source_tests` matching, so a renamed test fails the existing fast repo rule rather than going stale on the status page.
- **`watch` must resolve to a real demo page.** The path before `#` must exist under `site/`, which is the same check the `demo` key implies. The fragment is not validated beyond parsing, because the demo's own `state.js` tests own its parameters.
- **The breaks test shows the failure, not that the engine works.** A breaks test asserts that the model is *wrong* past the edge, by a stated margin: the 90° pendulum takes about 18% longer than T₀, or the fast ball passes through. That is what makes it a "watch it break" test rather than another proof test.
- **Coverage is reported, not gated.** The status page shows "assumptions with a breaks test: N of 615". Gating would immediately fail 600+ assumptions. Follow-up per-engine plans move the number.

## Implementation

### 1. Schema and validator

**Files**: `repo-rules/src/capabilities.rs`, `repo-rules/src/capabilities_tests.rs`

- Change `assumptions` to `Vec<Assumption { text, breaks: Option<String>, watch: Option<String> }>`, parsing both a string and an inline table. Reject an inline table without `text`, and reject unknown keys inside it.
- Add `dangling_breaks` alongside `dangling_proves`.
- Add a test, `every_assumption_breaks_entry_matches_a_test`, that every `breaks` resolves and every `watch` page exists.
- Update every consumer of `.assumptions` that the compiler lists, including `xtask/src/new_engine_templates_meta.rs` and `xtask/src/report.rs`.

### 2. Report and status page

**Files**: `xtask/src/report_json.rs`, `site/status/assumption-list.js`, `site/status/model-card.js`, `site/status/model-card.test.js`

- Emit `{ text, breaks, watch }` per assumption, plus the coverage count.
- Render a "Watch it break" link and the test name when present.
- Show the coverage line on the status page.

### 3. Physics slice: tests

**Files**: `crates/simbiguity-physics/src/world_tests.rs`, `crates/simbiguity-physics/src/contact_tests.rs`

Add the four new breaks tests from the table, all fast and deterministic, with no timing. Before pinning any margin, confirm it empirically at execution (for example the tunnelling speed).

### 4. Physics slice: demo parameter and cards

**Files**: `site/demos/physics/state.js`, `crates/simbiguity-physics/capabilities/*.toml` (the six files in the table)

- Add `angle=` (degrees) to `parseState` and `formatState`, and add a speed parameter if the cradle edge needs one, each with a state test.
- Convert the 8 assumptions to the inline-table form with `breaks` and `watch`.

## Reused existing code

- `dangling_proves`, `source_tests` and the inline-table parser for `references` in `repo-rules/src/capabilities.rs`
- `every_proves_entry_in_the_repo_matches_a_test` in `repo-rules/src/capabilities_tests.rs`
- `parseState` / `formatState` in `site/demos/physics/state.js`
- The existing edge tests `pendulum_large_angle`, `undamped_spring_energy_grows_under_euler` and `circular_orbit_euler_explodes`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `every_assumption_breaks_entry_matches_a_test` | 0 | — | required | dangling `breaks` or `watch` entries |
| `pendulum_large_angle` | 1.18 | ±0.02 | required | period at 90° over T₀, unchanged |
| `assumption_coverage_count` | ≥ 8 | — | target | physics assumptions with a breaks test after this slice |

## Scenarios to Demonstrate

- The physics model card on the status page with 8 "Watch it break" links. Each one opens the demo at the edge, such as the pendulum at 90° or Euler gaining energy.
- A card with plain-string assumptions renders exactly as before.
- The status page coverage line reads "8 of 615" (or the then-current total).