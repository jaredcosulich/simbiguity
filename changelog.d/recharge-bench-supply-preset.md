---
section: added
---
- **Battery cell at arbitrary starting charge (`simbiguity-circuits-wasm`, `site/js/simbiguity.js`, `site/demos/rc-charging`).** Added `circuits_add_cell_at` and `Circuit.cellAt` to place a battery cell at any state of charge in `0..=1`, plus a **Recharging from a bench supply** preset (`#recharge`) comparing a flat NiMH AA that recharges against a flat alkaline AA that refuses charge with the engine's `charge-refused` warning.
