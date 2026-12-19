---
section: changed
---
- **Zero-allocation simulation steps (`simbiguity-core`, `simbiguity-wind`, `simbiguity-groundwater`, `simbiguity-stigmergy`, `simbiguity-fluids`, `simbiguity-math`).** These engines keep their transient solver buffers in reusable scratch storage (`FluidScratch`, `FlipScratch`, `SparseLuScratch`, `CgScratch`, `advect_into` and friends), so a warmed-up step allocates nothing; `simbiguity_core::alloc_count` (`CountingAllocator`, `count_allocations`) is the test tool that enforces it.
