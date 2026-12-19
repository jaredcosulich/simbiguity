---
section: changed
---
- **Procedural wood bakes about 4.5× faster (`simbiguity-texture`).** A row-precomputed `F64x2` wood kernel with fused normal, height and cavity-AO derivation bakes a 512² wood map in about 24 ms instead of about 110 ms, bit-identical to the scalar path for oak, walnut and pine; marble shares the same row-noise kernels (about 2× faster), and sRGB encoding uses a 4096-entry lookup table.
