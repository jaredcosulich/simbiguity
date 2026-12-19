---
section: added
---
- **Terrain that looks like real ground (`simbiguity-render`, `simbiguity-render-wasm`, `site/demos/landscape/`).** The landscape replaces per-vertex colouring with an 8-layer scanned and procedural ground material (grass, soil, rock, scree, sand, snow, wet soil, dry ridge) whose weights come from `simbiguity-terrain` hydrology, `simbiguity-moisture` soil moisture and `simbiguity-snow` retention (`compute_terrain_splat_weights`, `height_blend_weights`, `bake_terrain_material_atlas`, `TERRAIN_LAYER_COUNT`), streamed through a 4-band toroidal clipmap (`Clipmap::layered_splat`) and shaded with height-based blending, triplanar cliffs, near parallax occlusion and outdoor sky IBL. New views: `LandscapeViewMode::Path`, `Cliff`, `WetValley` and `Fly2km`.
