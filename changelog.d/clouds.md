---
section: added
---
- **Clouds at flight-simulator quality (`simbiguity-render`, `simbiguity-render-wasm`, WebGL2 and WebGPU).** Volumetric clouds now march a 128³ Perlin–Worley base-shape volume eroded by a 32³ curl-distorted Worley detail volume (`CloudDetailVolume`), shaped by an RGBA8 weather map (`pack_weather_map_texel`, `sample_weather_map`) and continuous height profiles (`height_gradient_continuous`), lit with 4-octave multiple scattering, a two-lobe Henyey–Greenstein phase and Beer–powder silver linings (`beer_powder`), tinted by sky-IBL ambient, and rendered at half resolution with checkerboard temporal reprojection (`CloudHistory`, `CloudFrame`) and depth-aware upsampling; ground cloud shadows and WebGPU/WebGL2 parity are restored in `site/demos/weather/`.
