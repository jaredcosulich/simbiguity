---
section: added
---
- **3D Paddock for Walking & Running Animals (`simbiguity-locomotion-wasm`, `site/demos/gaits/`).** Upgraded the horse, human, and dog locomotion panels from Canvas2D stick silhouettes to a photorealistic WebGL2 3D paddock rendered with `simbiguity-render` (`Look::realistic`, `SkyIbl`, `ScreenGi`, sun + contact shadows, sheen-PBR coats, `GrassLayer`, instanced touchdown dust + gallop `DensityVolume`) and `simbiguity-anim` (critically damped chase camera springs, dust `Tween`s, human counter-phase arm swing `Track`s), paired with a live 2D Hildebrand footfall strip beneath the 3D viewport while keeping `simbiguity-locomotion` physics unchanged.
