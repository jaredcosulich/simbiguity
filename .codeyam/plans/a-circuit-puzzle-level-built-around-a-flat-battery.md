---
title: "A circuit puzzle level built around a flat battery"
mode: ui
createdAt: "2026-12-26T22:44:49Z"
source: manual
---

## Summary

A learner who wants to show a torch going dark has nothing to play with. No circuit-puzzle level is built around a flat battery, so the only way to see the "battery drained" reason is to read the status column of the RC-charging demo (obs-e78b828d3483). The circuits engine already models cells that run down: `Component::cell(chemistry, capacity_ah, soc)`, `Circuit::add_cell` and `CircuitIssue::BatteryDrained` all exist. The puzzle layer just cannot express one. Its level format places only ideal batteries, and its `IssueKind` has no drained variant, so no goal can name one. This plan teaches the level format a cell with a state of charge and adds the matching issue kind. It then authors level 9, "The torch is dead": the fixed battery is flat, and the learner finds this and swaps in a fresh cell from the palette.

## Investigation

- **The level format** (`crates/simbiguity-circuits-puzzle/src/level_format.rs`): `fixed <kind> x y rot R <value-key> V` lines, `palette`, `goal` and `solution` lines. `load_level` maps `"1"`…`"8"` to the compiled-in `levels/level_N.txt` files.
- **Building parts** (`crates/simbiguity-circuits-puzzle/src/lib.rs`, around line 428): `PartKind::Battery => c.add_battery(n1, n2, v1)`. There is no path to `add_cell`.
- **Issue kinds** (`crates/simbiguity-circuits-puzzle/src/lib.rs`, `IssueKind`, around line 38): SolverFailure, InvalidValue, ShortCircuit, VoltageSourceLoop, FloatingNode, OpenCircuit, BulbBlown, Inrush and InvalidTimeStep. There is no BatteryDrained, and `IssueKind::matches` maps each kind to a `CircuitIssue`.
- **The engine side is done:**
  - `Component::cell` is in `crates/simbiguity-circuits/src/component.rs:222`.
  - `Circuit::add_cell` is in `crates/simbiguity-circuits/src/netlist.rs:262`.
  - `CircuitIssue::BatteryDrained { battery }` is in `crates/simbiguity-circuits/src/diagnostics.rs:67`.
  - The capability file `crates/simbiguity-circuits/capabilities/batteries-that-run-down.toml` says a flat cell "becomes an open gap and reports that it is drained (drained_battery_sources_no_current)".
- **Why it is missing:** the journal entry for the batteries feature (`.codeyam/journal/entries/2026-12-06T18-13-31Z.json`) records that the drained-battery puzzle scenarios "were not built".
- **The level test:** `every_level_reference_solution_meets_all_its_goals` (`crates/simbiguity-circuits-puzzle/src/lib.rs:789`) runs every level's reference solution. Its doc comment says "Each of the 8 levels".

## Key Decisions

- **Extend the battery line rather than add a new part kind.** `fixed battery … emf 3 chem alkaline ah 1.2 soc 0` routes to `add_cell` when `chem` is present. It routes to `add_battery` otherwise, so the existing eight levels parse unchanged. The same keys work on `palette battery` entries, so the palette can hold a fresh cell.
- **Add `IssueKind::BatteryDrained`, matching `CircuitIssue::BatteryDrained`.** Level 9's goals are `goal lit_bulbs 1` and `goal no_issue battery_drained`. The status line shows the engine's drained message, which is the "watch it fail" moment.
- **Level 9 is a swap, not a timed drain.** Puzzle levels are solved as a DC snapshot. Draining a cell over time belongs to the RC-charging demo's `#torch` link, which the level's hint names. A flat cell (soc 0) is the clearest static case.

## Implementation

### 1. Cells in the level format

**File**: `crates/simbiguity-circuits-puzzle/src/level_format.rs`

Parse the optional `chem`, `ah` and `soc` keys on battery lines, rejecting an unknown chemistry or a `soc` outside 0–1. Add `"9"` to `load_level`, and update its doc to `"1"` to `"9"`.

### 2. Build cells, and the issue kind

**File**: `crates/simbiguity-circuits-puzzle/src/lib.rs`

- Route a battery that has a chemistry to `c.add_cell(...)`.
- Add `IssueKind::BatteryDrained` with its `matches` arm and its goal-keyword parse (`battery_drained`).
- Update the "8 levels" doc comment.

### 3. Level 9

**New file**: `crates/simbiguity-circuits-puzzle/levels/level_9.txt`

Title "The torch is dead". A fixed flat alkaline cell sits in a torch loop with a bulb. The palette holds one fresh cell and some wires. The goals are a lit bulb and no drained battery. The solution swaps the cell.

### 4. Demo listing

**Files**: `site/demos/circuit-puzzles/` (whichever module lists the levels)

Add level 9 to the picker. Link its hint to `demos/rc-charging/#torch`.

### 5. Tests

**Files**: `crates/simbiguity-circuits-puzzle/src/level_format.rs`, `crates/simbiguity-circuits-puzzle/src/lib.rs`

- Parser tests for the cell keys, including a bad `soc` and an unknown `chem`.
- `level_9_flat_cell_reports_drained_until_swapped`: the board as given reports BatteryDrained and an unlit bulb, and the reference solution lights it.
- The existing all-levels test covers level 9 automatically.

## Reused existing code

- `Component::cell` (`crates/simbiguity-circuits/src/component.rs`), `Circuit::add_cell` (`crates/simbiguity-circuits/src/netlist.rs`) and `CircuitIssue::BatteryDrained` (`crates/simbiguity-circuits/src/diagnostics.rs`)
- `load_level`, `parse_level` and `IssueKind` in the puzzle crate
- `every_level_reference_solution_meets_all_its_goals`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `level_9_flat_cell_reports_drained_until_swapped` | 1 | — | required | lit bulbs after the reference solution; 0 before |
| `every_level_reference_solution_meets_all_its_goals` | 9 | — | required | levels checked |

## Scenarios to Demonstrate

- Level 9 as given: the bulb is dark and the status says the battery is drained.
- After swapping in the fresh cell, the bulb lights and the goal is met.
- Levels 1–8 are unchanged.