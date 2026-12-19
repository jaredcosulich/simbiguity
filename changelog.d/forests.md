---
section: added
---
- **Real forests and grass (`simbiguity-render`, `simbiguity-plants-wasm`, `site/demos/forest/`).** Trees are now grown from botanical branch skeletons with alpha-tested leaf-card clusters, three scanned CC0 bark and foliage material sets, and 6×24 octahedral normal-plus-depth impostors, on flat and rolling hillside stands (`plants_forest_set_hillside`). Leaves transmit light through thin sheets (`Uniform::Foliage`, `Material::alpha_cutoff`, `Material::double_sided`), cast dappled alpha-cutout shadows, and grass and impostors receive full PBR, shadow, sky-IBL and AO lighting on WebGL2, WebGPU and the CPU path tracer (forest 0.087 FLIP against the reference).
