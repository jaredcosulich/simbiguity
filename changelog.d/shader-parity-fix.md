---
section: fixed
---
- **Aerial perspective in the Rust reference matches the shaders (`simbiguity-render`).** `media::march_atmosphere` was missing the 0.85 sky-ambient multiple-scatter factor used by `air.frag` and `air.wgsl`, a 2.6% drift found by the new shader parity tests.
