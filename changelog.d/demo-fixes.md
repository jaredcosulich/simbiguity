---
section: fixed
---
- **Sandbox part readouts show the live circuit (`simbiguity-circuits-view-wasm`).** `circuits_view_sandbox_part_info` now reads the live sandbox solution (refreshed after wiring and loading a share link) instead of the fallback 3D view, and rejects null pointers, non-sandbox handles and part id 0.
- **No more main-thread stalls in WebGL2 demos.** `site/demos/analogies/`, `physics/`, `fluids/` and `rivers/` pace their render loops with GPU fences, and the analogies circuit no longer steps twice per substep.
- **The landscape demo no longer races its first draw.** `site/demos/landscape/` serialises its asynchronous draws on startup.
