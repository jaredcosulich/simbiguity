---
section: added
---
- **Every demo's speed measured in the browser (`cargo run -p xtask -- browser-bench`, `site/js/frame-pacer.js`, `site/js/gpu-timer.js`).** A headless-Chromium harness records per-demo step, encode, GPU and frame-interval histograms for scalar and SIMD builds of all 78 demos, gated by hardware-independent ratio budgets in `site/bench-budget.txt` against an embedded WebAssembly reference work loop, and published as a per-demo table with run history on the status page.
