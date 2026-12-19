---
section: added
---
- **Runtime parity tests for every mirrored GLSL shader (`xtask shader-parity-ref`, `site/integration/p1-p2-shader-parity.test.js`).** All 21 GLSL shaders that mirror a Rust model are now checked at runtime in headless WebGL2 (vertex shaders through transform feedback) against the Rust reference within 1e-3, with fault-injection checks proving each test can fail.
