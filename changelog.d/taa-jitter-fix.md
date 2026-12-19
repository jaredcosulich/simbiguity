---
section: fixed
---
- **Moving objects no longer pick up TAA jitter in their motion vectors (`simbiguity-render`).** The velocity pass now cancels the Halton sub-pixel jitter between the current and previous view-projection, so moving nodes stop smearing under TAA and motion blur.
