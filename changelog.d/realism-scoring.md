---
section: added
---
- **Realism you can see (`simbiguity-reference`, `xtask site-report --gpu`, `xtask check-realism --gpu`).** The realism harness captures real headless-Chromium GPU frames (linear HDR and tonemapped, plus consecutive still frames), renders deterministic 1280×720 / 1024-spp WebGPU path-traced references including instanced foliage, grass, terrain clipmaps and ocean, and scores all 18 flagship demos for FLIP, high-frequency detail and temporal stability (`detail_energy`, `temporal_stability`, `texture_repetition_score`, `FloatImage`) plus plausibility checks, with floors in `site/realism-floor.txt` and a realism section on the status page.
