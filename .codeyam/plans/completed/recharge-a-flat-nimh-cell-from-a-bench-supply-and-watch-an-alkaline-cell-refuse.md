---
title: "Recharge a flat NiMH cell from a bench supply and watch an alkaline cell refuse"
mode: ui
createdAt: "2026-12-28T11:44:25Z"
source: manual
---

## Summary

The RC-charging page's "Torch running down" preset shows an alkaline and a NiMH cell draining through the same bulb. The other half of the story, why you can recharge one and must never try with the other, has been in the engine since the batteries plan but was never put on a page: that plan's scenario "Recharging a NiMH cell from a supply" was left unbuilt ("recharging is proved by `nimh_cell_recharges_and_alkaline_refuses` only"). This plan adds a **Recharging from a bench supply** preset. A flat NiMH AA and a flat alkaline AA each sit across a 1.6 V supply through a 1 Ω charging resistor. You watch the NiMH cell's charge climb and its terminal voltage rise toward 1.4 V, while the alkaline cell's charge stays where it is and the page shows the engine's own warning that it is not rechargeable.

## Investigation

- Engine: `Charge::count` in `crates/simbiguity-circuits/src/chemistry.rs:262` raises a NiMH cell's state of charge for negative (charging) current, caps it at 1, and returns `ChargeFlow::Refused` for alkaline. `nimh_cell_recharges_and_alkaline_refuses` (line 369) proves it. The solver reports a refused charge as `CircuitIssue::ChargeRefused` (`crates/simbiguity-circuits/src/diagnostics.rs:74`; built in `crates/simbiguity-circuits/src/mna.rs` around line 1338).
- Bridge: `circuits_add_cell` (`crates/simbiguity-circuits-wasm/src/lib.rs:98`) always builds a **full** cell (`Component::cell(chem, capacity_ah, 1.0)`). There is no way to start a cell flat from the browser. `Component::cell(chemistry, capacity_ah, soc)` (`crates/simbiguity-circuits/src/component.rs:222`) already takes a state of charge. `ChargeRefused` maps to issue kind 11 (`crates/simbiguity-circuits-wasm/src/issues.rs:24`), named `"charge-refused"` in `site/js/simbiguity.js:27`. `stateOfCharge(id)` is on the JS `Circuit` (`site/js/simbiguity.js:133`).
- Page: `site/demos/rc-charging/state.js` `PRESETS = ["torch", "lc"]`, with `stateFromHash` / `hashFromState`. `site/demos/rc-charging/demo.js` `setupPreset` builds each preset; the torch preset's wiring is in `site/demos/rc-charging/torch-preset.js` (`buildTorches`, `updateTorches`) and its pure helpers in `site/demos/rc-charging/torch.js` (`TORCH_CELLS`, `torchStatus`, `formatPercent`, `presetStepSeconds`, `presetPlotRange`). Each has a `.test.js`.

## Key Decisions

- **Add one export that places a cell at a given charge.** `circuits_add_cell_at(h, plus, minus, chemistry, capacity_ah, soc)`, with `soc` checked to `0..=1`. Keep `circuits_add_cell` as is (it stays the full-cell shorthand). Adding an export keeps the circuits ABI at its current version; regenerate `api/browser-abi/circuits.txt` and `site/js/engines/circuits.exports.js` with the xtask commands. Add `cellAt(plus, minus, chemistry, capacityAh, soc)` on the JS `Circuit`.
- **Use a supply and a resistor, not an ideal charger.** An ideal 1.6 V `battery` in series with a 1 Ω `resistor` across each cell gives a real charging current that falls as the cell's voltage rises. That is how a simple trickle charger behaves and needs no new engine part.
- **Start both cells at 10 % charge**, so the NiMH climb is visible within a minute of page time at the preset's speed, and the alkaline cell is clearly "flat" too.
- **Show the refusal as the engine words it.** The alkaline row's status is the `charge-refused` issue's message, the same way `torchStatus` shows `battery-drained`. Do not write a second message in JS.
- **Reuse the torch table.** The same two-row readout (charge, terminal voltage, status) with a "charging current" column instead of brightness. Put the recharge wiring in its own `recharge-preset.js` so `torch-preset.js` does not grow two jobs.

## Implementation

### 1. A cell at any charge

**File**: `crates/simbiguity-circuits-wasm/src/lib.rs`

Add `circuits_add_cell_at`, refusing a `soc` outside `0..=1` or non-finite with a readable error. Tests: a cell placed at 0.1 reads `circuits_state_of_charge` 0.1; `soc = 1.5` and `NaN` are refused.

**File**: `site/js/simbiguity.js`

Add `cellAt(…)` beside `cell(…)`.

### 2. The preset

**New file**: `site/demos/rc-charging/recharge-preset.js`

`buildRecharge(c, doc)` places the two flat cells, supplies and resistors; `updateRecharge(c, parts, issues, doc)` writes charge, voltage, current and status, and plots the NiMH voltage on line 1 and the alkaline voltage on line 2.

**New file**: `site/demos/rc-charging/recharge-preset.test.js`

With a fake `Circuit`: the alkaline row shows the `charge-refused` message, the NiMH row shows no warning, current is shown in mA.

**File**: `site/demos/rc-charging/state.js`

Add `"recharge"` to `PRESETS` and to `hashFromState`.

**File**: `site/demos/rc-charging/torch.js`

Give `presetStepSeconds` and `presetPlotRange` a `recharge` case (minutes per second like the torch; voltage range 0.9–1.5 V).

**File**: `site/demos/rc-charging/demo.js`
**File**: `site/demos/rc-charging/index.html`

A `<option value="recharge">Recharging from a bench supply</option>`, a readout block, and the `setupPreset` branch.

### 3. Records

Add a `changelog.d/` fragment naming the new export and the preset.

## Reused existing code

- `Component::cell` in `crates/simbiguity-circuits/src/component.rs`
- `chemistry_from_code` in `crates/simbiguity-circuits-wasm/src/lib.rs`
- `torchStatus`, `formatPercent`, `formatClock` in `site/demos/rc-charging/torch.js`
- `buildTorches` / `updateTorches` in `site/demos/rc-charging/torch-preset.js` as the shape for the new preset

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `nimh_on_supply_charges` | > 0.1 | — | required | NiMH soc after 1 h simulated, started at 0.1 |
| `alkaline_on_supply_holds_charge` | 0.1 | 1e-9 | required | alkaline soc after 1 h simulated |
| `alkaline_on_supply_reports_refused` | 1 | — | required | one `ChargeRefused` issue on the alkaline cell |
| `nimh_charging_current_falls` | < 1 | — | target | current at 1 h ÷ current at start |

## Scenarios to Demonstrate

- `#recharge` at page open: both cells at 10 %, the NiMH charging, the alkaline flagged as not rechargeable.
- The same preset after an hour of simulated time: NiMH well above 10 %, its voltage risen; alkaline unchanged at 10 %.
- Switching back to the torch preset: the torch table returns unchanged.