//! The draw-command buffer: one frame as a flat stream of `u32` words.
//!
//! ## Byte layout (version 1)
//!
//! Little-endian `u32` words (`f32` values are stored as their bit pattern):
//!
//! ```text
//! word 0      MAGIC   0x4352_4253  ("SBRC" read as bytes)
//! word 1      VERSION 1
//! then, per command:
//!   header    opcode | (payload_words << 8)
//!   payload   payload_words words, layout per opcode below
//! ```
//!
//! | op | command          | payload                                   |
//! |----|------------------|-------------------------------------------|
//! | 1  | `Clear`          | r g b a (`f32`)                           |
//! | 2  | `Viewport`       | width height (`u32`)                      |
//! | 3  | `SetProgram`     | program (`u32`, see [`Program`])          |
//! | 4  | `SetUniformMat4` | slot (`u32`), 16 × `f32` column-major      |
//! | 5  | `SetUniformVec4` | slot (`u32`), 4 × `f32`                    |
//! | 6  | `SetUniformF32`  | slot (`u32`), `f32`                        |
//! | 7  | `BindMesh`       | mesh id (`u32`)                           |
//! | 8  | `DrawIndexed`    | index count, first index (`u32`)          |
//! | 9  | `DrawInstanced`  | index count (`u32`), then 3 × `f32` per instance offset |
//! | 10 | `SetBlend`       | mode (`u32`, see [`Blend`])               |
//! | 11 | `SetDepth`       | test (`0`/`1`), write (`0`/`1`)           |
//! | 12 | —                | retired (was `Bloom`; post-processing is now [`crate::pipeline`]) |
//! | 13 | `SetLights`      | `n × 16` `f32`, `n ≤ 8`: one packed light each (see [`Command::SetLights`]) |
//! | 14 | `BindTextures`   | albedo, metal/rough, normal texture ids (`u32`, `0xFFFF_FFFF` = none) |
//! | 15 | `CreateTarget`   | id, width, height, format (`u32`, see [`TargetFormat`]) |
//! | 16 | `BindTarget`     | target id (`u32`, `0xFFFF_FFFF` = the screen) |
//! | 17 | `BindTexture`    | unit, target id, attachment (`u32`)       |
//! | 18 | `FullscreenPass` | program (`u32`, see [`Program`])          |
//! | 19 | `BindCubeFace`   | target id, face `0..6` (`u32`)            |
//! | 20 | `BindShadow`     | slot `0..4`, target id (`u32`)            |
//! | 21 | `UpdateMesh`     | mesh id (`u32`), then 6 × `f32` per vertex |
//! | 22 | `BindVolume`     | volume id (`u32`)                         |
//! | 23 | `BindProjector`  | texture id (`u32`) a projector light throws |
//! | 24 | `UploadProbes`   | width height (`u32`), then `width · height · 4` `f32` |
//! | 25 | `SetCull`        | face (`u32`, see [`Cull`])                |
//! | 26 | `BindLut`        | texture id (`u32`) of the 32×32 multiscatter `E_ss` LUT |
//! | 27 | `BindFresnelLut` | texture id (`u32`) of a spectral Fresnel or thin-film LUT |
//! | 28 | `BindHeightMap`  | texture id (`u32`) of a normalised linear height map (POM) |
//! | 29 | `BindCloudShadow`| render target id (`u32`) of the 2D cloud shadow map |
//! | 30 | `DrawInstancedTransforms` | index count (`u32`), then `12 × f32` (3 `vec4` rows) per instance |
//! | 31 | `UploadTerrain`  | width height (`u32`), then `width · height` packed RGBA8 `u32`s |
//! | 32 | `UploadGrass`    | width height (`u32`), then `width · height` packed RGBA8 `u32`s |
//! | 33 | `UploadSkyIbl`   | width height (`u32`), then `width · height · 4` `f32`     |
//! | 34 | `UploadLightLut` | width height (`u32`), then `width · height · 4` `f32`     |
//! | 35 | `UploadGradingLut` | size (`u32`), then `size³` packed RGBA8 `u32`s (3D grading LUT) |
//! | 36 | `ViewportRect`   | x y width height (`u32`) sub-viewport for shadow-atlas cascades |
//! | 37 | `BindShadowLayer` | target id, layer `0..4` (`u32`)                          |
//! | 38 | `UploadBakedAtlas` | width height layers (`u32`), then `width · height · layers · 4` `f32` |
//! | 39 | `UploadCloudDetail` | size (`u32`), then `size³` packed RGBA8 `u32`s (3D Worley erosion + curl noise) |
//! | 40 | `UploadReflectionProbes` | width height (`u32`), then `width · height · 4` `f32` |
//! | 41 | `UploadTexture`  | id, width, height, srgb (`0`/`1`), then `width · height` packed RGBA8 `u32`s |
//! | 42 | `SetBonePalette` | `n × 16` `f32`, `1 ≤ n ≤ 32`: column-major `4×4` skinning matrices |
//! | 43 | `BeginSegment`   | id (`u32`), hash_lo (`u32`), hash_hi (`u32`) |
//! | 44 | `EndSegment`     | (no payload) |
//! | 45 | `ReplaySegment`  | id (`u32`), hash_lo (`u32`), hash_hi (`u32`) |
//! | 46 | `CullSegment`    | id (`u32`), 6 × 4 `f32` inward-facing frustum planes |
//! | 47 | `DrawBounds`     | min xyz, max xyz (`6 × f32`) world AABB of the next draw |
//! | 48 | `BuildCausticMap`| target, resolution, photons, seed, rev_lo, rev_hi (`6 × u32`), frame mat4 (`16 × f32`) |
//! | 49 | `BindCausticMap` | target (`u32`), slot (`0` shared `t_projMap`, `1` dedicated) |
//! | 50 | `ReplaceMesh`    | mesh id (`u32`), vertex_floats (`u32`), `vertex_floats` × `f32`, then index `u32`s |
//! | 51 | `SetLightSpectra`| `n × 8` `f32`, `n ≤ 8`: normalised 8-band spectrum per light (`0` = RGB light) |
//!
//! A decoder must reject a wrong magic, an unknown version and an unknown
//! opcode rather than guess; the payload length lets it skip nothing
//! silently. `site/js/webgl2-executor.js` is the reference consumer.

use alloc::boxed::Box;
use alloc::vec::Vec;

/// First word of every buffer.
pub const MAGIC: u32 = 0x4352_4253;
/// The layout version this crate writes and reads.
pub const VERSION: u32 = 1;

/// The built-in shader programs, by id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Program {
    /// Flat colour.
    Unlit = 0,
    /// Lambert + Blinn-Phong + emissive.
    Lit = 1,
    /// Additive view-facing halo.
    Glow = 2,
    /// Instanced self-lit particles.
    Instanced = 3,
    /// Physically based: GGX specular + Lambert diffuse under real-unit
    /// lights ([`crate::brdf`]).
    Pbr = 4,
    /// Full-screen pass: halve an image with a small blur
    /// ([`crate::bloom::downsample`]).
    BloomDown = 5,
    /// Full-screen pass: double an image with a tent filter and mix it with
    /// the level of the same size ([`crate::bloom::upsample_mix`]).
    BloomUp = 6,
    /// Full-screen pass to the screen: add the bloom back, then tone-map
    /// and encode for the screen ([`crate::tonemap`]).
    Tonemap = 7,
    /// Draws a shadow map: each fragment writes its distance from the
    /// light in metres ([`crate::shadow`]), nothing else.
    Depth = 8,
    /// Full-screen pass: temporal anti-aliasing. Blends this frame's
    /// jittered image into the reprojected history, clamped to this
    /// frame's neighbourhood ([`crate::taa`]).
    Taa = 9,
    /// Full-screen pass: march every pixel's ray through the scene's
    /// participating medium ([`crate::media`]), gathering the light the
    /// air scatters toward the eye and how much it dims what is behind.
    /// Writes in-scattered light (rgb) and transmittance (a).
    Air = 10,
    /// Full-screen pass: put the air on the picture, `scene · T + in-scatter`
    /// ([`crate::media::Scatter::apply`]).
    AirApply = 11,
    /// Instanced dust motes ([`crate::motes`]) lit by the scene's lights
    /// through the shadow maps, so they shine only inside a beam.
    Motes = 12,
    /// Ray-marches a 3D density texture (smoke, steam, fog) bound with
    /// [`Command::BindVolume`]. It is drawn on a unit cube mesh whose
    /// `u_model` scales and moves it onto the volume's world box; each
    /// fragment walks the ray through the box and lets light fade by
    /// Beer–Lambert absorption (`u_color` tints it, `u_scale` turns density
    /// into extinction per metre).
    Volume = 13,
    /// Full-screen pass: ground-truth ambient occlusion from the scene's
    /// depth ([`crate::screen_gi::gtao_slice`]). Writes the visible
    /// fraction (`0..1`) in r.
    Gtao = 14,
    /// Full-screen pass: puts the indirect light on the picture. Adds the
    /// probes' diffuse light (darkened by the ambient occlusion) and the
    /// specular reflections: marched through the depth image where the
    /// mirrored ray finds something on screen, from the probes where it
    /// does not ([`crate::screen_gi`]).
    Ssr = 15,
    /// Physically based screen-space transmission for glass, water and
    /// crystals: refracts the opaque scene behind it by Snell's law, blurs by
    /// roughness through the mip chain, attenuates by Beer–Lambert thickness
    /// from the back-face depth pass, and adds exact dielectric Fresnel
    /// reflection.
    Transmission = 16,
    /// Full-screen separable screen-space subsurface scattering pass
    /// ([`crate::subsurface`], `site/js/shaders/sss.frag`): blurs the diffuse
    /// buffer of SSS materials using Burley's normalised diffusion profile per
    /// RGB channel, then adds sharp specular lighting back on the vertical pass.
    Sss = 17,
    /// Full-screen pass: quarter-resolution volumetric cloud ray march between
    /// `[base_m, top_m]` ([`crate::clouds`], `site/js/shaders/clouds.frag`).
    /// Writes exposed in-scattered light (rgb) and transmittance (a).
    Clouds = 18,
    /// Full-screen pass: full-resolution depth-aware cloud composite
    /// (`site/js/shaders/cloud_apply.frag`) before the air/fog pass.
    CloudApply = 19,
    /// Full-screen pass: 2D cloud shadow transmittance map projected onto the
    /// ground (`site/js/shaders/cloud_shadow.frag`) for the sun's shadow term.
    CloudShadow = 20,
    /// Geometry clipmap terrain (`site/js/shaders/terrain.vert` + `pbr.frag`):
    /// fetches quantized 16-bit heights from the toroidal terrain atlas and
    /// morphs ring borders for zero cracks.
    Terrain = 21,
    /// Full-transform instanced PBR meshes (`site/js/shaders/instanced_xform.vert`
    /// and `pbr.frag`): translation, quaternion rotation, uniform scale and tint
    /// per instance.
    InstancedXform = 22,
    /// Octahedral billboard impostors (`site/js/shaders/impostor.vert` +
    /// `impostor.frag`) for distant instanced props.
    Impostor = 23,
    /// Instanced wind-bent grass (`site/js/shaders/grass.vert` + `grass.frag`):
    /// bends blades by the per-tile RGBA8 bend texture uploaded by Rust.
    Grass = 24,
    /// Three-cascade FFT ocean (`site/js/shaders/ocean.vert` + `pbr.frag`):
    /// displaces clipmap rings by three spectral cascades and shades water
    /// with Fresnel, absorption and Jacobian whitecap foam.
    Ocean = 25,
    /// Full-screen pass: thin-lens depth of field (`site/js/shaders/dof.frag`),
    /// half-resolution scatter-as-gather bokeh with near/far separation and
    /// full-resolution composite.
    Dof = 26,
    /// Full-screen pass: shutter-driven motion blur (`site/js/shaders/motion_blur.frag`),
    /// camera velocity base, tile max, 3×3 neighbourhood dilation and gather.
    MotionBlur = 27,
    /// Moving-object velocity overlay (`site/js/shaders/mesh.vert` + `velocity.frag`):
    /// writes per-pixel screen-space motion vectors for nodes with `prev_transform`.
    Velocity = 28,
    /// Instanced shadow-map pass (`site/js/shaders/instanced_depth.vert` +
    /// `depth.frag`): draws shadow-casting [`crate::InstanceSet`]s into sun
    /// cascades using the [`INSTANCE_TRANSFORM_STRIDE`] layout.
    InstancedDepth = 29,
    /// GPU-skinned PBR pass (`site/js/shaders/mesh_skinned.vert` + `pbr.frag`):
    /// linear blend skinning with four bone weights per vertex driven by
    /// [`Command::SetBonePalette`].
    PbrSkinned = 30,
    /// GPU-skinned shadow-map pass (`site/js/shaders/mesh_skinned.vert` +
    /// `depth.frag`): draws skinned meshes into shadow maps with the active
    /// bone palette so shadows track animated limbs.
    DepthSkinned = 31,
    /// Full-screen pass: quarter-resolution lens glare combining the soft bloom
    /// halo (`U1`), internal coating ghosts (`D2`) and aperture-blade
    /// diffraction starbursts (`D3`) into [`crate::pipeline::GLARE_TARGET`]
    /// (`site/js/shaders/glare.frag`, `site/js/shaders/wgsl/glare.wgsl`).
    Glare = 32,
    /// Full-screen pass: froxel light injection into an 8 × 8 tiled 2D RGBA16F
    /// atlas (`160 × 90 × 64` cells) with temporal reprojection against the
    /// previous frame's froxel history (`site/js/shaders/air_inject.frag`,
    /// `site/js/shaders/wgsl/air_inject.wgsl`).
    AirInject = 33,
    /// Full-screen pass: front-to-back accumulation along each froxel column of
    /// the injected atlas into [`crate::pipeline::AIR_INTEGRATED_TARGET`]
    /// (`site/js/shaders/air_integrate.frag`, `site/js/shaders/wgsl/air_integrate.wgsl`).
    AirIntegrate = 34,
}

impl Program {
    /// `true` for the programs [`Command::FullscreenPass`] draws: they read
    /// render targets and cover the whole viewport instead of drawing meshes.
    pub fn is_fullscreen(self) -> bool {
        matches!(
            self,
            Program::BloomDown
                | Program::BloomUp
                | Program::Tonemap
                | Program::Taa
                | Program::Air
                | Program::AirApply
                | Program::AirInject
                | Program::AirIntegrate
                | Program::Gtao
                | Program::Ssr
                | Program::Sss
                | Program::Clouds
                | Program::CloudApply
                | Program::CloudShadow
                | Program::Dof
                | Program::MotionBlur
                | Program::Glare
        )
    }
}

/// Uniform slots. A backend maps each slot to a named uniform
/// (`u_viewProj`, `u_model`, …) in whatever program is bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Uniform {
    /// `mat4 u_viewProj`: world → clip.
    ViewProj = 0,
    /// `mat4 u_model`: model → world.
    Model = 1,
    /// `vec4 u_color`: RGB + alpha.
    Color = 2,
    /// `vec4 u_lightDir`: direction toward the light (w unused).
    LightDir = 3,
    /// `vec4 u_lightColor`: RGB + ambient fraction in w.
    LightColor = 4,
    /// `vec4 u_eye`: camera position (w unused).
    Eye = 5,
    /// `float u_emissive`.
    Emissive = 6,
    /// `float u_scale`: instance mesh scale.
    Scale = 7,
    /// `vec4 u_surface`: PBR roughness, metallic, transmission, IOR.
    Surface = 8,
    /// `float u_exposure`: luminance (cd/m²) → pixel value multiplier.
    Exposure = 9,
    /// `float u_ambient`: even all-around illuminance, lux.
    Ambient = 10,
    /// `vec4 u_uvScale`: texture repeats along u and v, normal-map
    /// strength, and multiscatter flag (`1` = on, `0` = off).
    UvScale = 11,
    /// `vec4 u_pass`: a full-screen pass's parameters. `x`, `y` are its
    /// weights (see [`crate::pipeline`]); `z`, `w` the size of one pixel of
    /// the target being drawn, `1/width` and `1/height`.
    Pass = 12,
    /// `float u_linearOut`: `1` makes [`Program::Pbr`] write linear,
    /// exposed light for the tone-map pass; `0` (the default) encodes it
    /// for the screen directly.
    LinearOut = 13,
    /// `mat4 u_shadowMat[0]`: world → clip of shadow slot 0's map (sun and
    /// spot maps; a cube map is looked up by direction instead).
    ShadowMat0 = 14,
    /// `mat4 u_shadowMat[1]`.
    ShadowMat1 = 15,
    /// `mat4 u_shadowMat[2]`.
    ShadowMat2 = 16,
    /// `mat4 u_shadowMat[3]`.
    ShadowMat3 = 17,
    /// `vec4 u_shadowParams[0]`: shadow slot 0's texel size, light size,
    /// map kind and resolution ([`crate::shadow::ShadowMap::params`]).
    ShadowParams0 = 18,
    /// `vec4 u_shadowParams[1]`.
    ShadowParams1 = 19,
    /// `vec4 u_shadowParams[2]`.
    ShadowParams2 = 20,
    /// `vec4 u_shadowParams[3]`.
    ShadowParams3 = 21,
    /// `vec4 u_shadowLight`: for [`Program::Depth`], the light's position
    /// and `1`, or the direction toward the sun and `0`.
    ShadowLight = 22,
    /// `mat4 u_reproject`: for [`Program::Taa`], this frame's (jittered)
    /// clip position → last frame's clip position. It is the camera's
    /// motion vector field in one matrix: every pixel's depth plus this
    /// matrix says where that point was on screen a frame ago.
    Reproject = 23,
    /// `mat4 u_invViewProj`: clip → world, for [`Program::Air`] to turn a
    /// pixel and its depth back into a point in the room.
    InvViewProj = 24,
    /// `vec4 u_airMedium`: σs, σa (per metre at density 1), phase `g`, and
    /// how far to march into empty sky ([`crate::media::Medium::uniforms`]).
    AirMedium = 25,
    /// `vec4 u_airGrid`: everywhere-density, froxel slices, nearest slice.
    AirGrid = 26,
    /// `vec4 u_airVolume0Min`: density box 0's low corner and density.
    AirVolume0Min = 27,
    /// `vec4 u_airVolume0Max`: density box 0's high corner.
    AirVolume0Max = 28,
    /// `vec4 u_airVolume1Min`: density box 1's low corner and density.
    AirVolume1Min = 29,
    /// `vec4 u_airVolume1Max`: density box 1's high corner.
    AirVolume1Max = 30,
    /// `vec4 u_vision`: the tone-map pass's night-vision stage
    /// ([`crate::vision::uniform`]): x = 1 / exposure (0 = off), y = pixels
    /// per degree.
    Vision = 31,
    /// `vec4 u_probeOrigin`: the first irradiance probe's position, and
    /// the normal bias in w ([`crate::probes::Probes::uniforms`]).
    ProbeOrigin = 32,
    /// `vec4 u_probeSpacing`: metres between probes per axis, and the
    /// probe tiles per atlas row in w.
    ProbeSpacing = 33,
    /// `vec4 u_probeCounts`: probes per axis, and `1` in w when the
    /// probes are on (`0`: shade with the even ambient light instead).
    ProbeCounts = 34,
    /// `vec4 u_gi`: x `1` when the screen-space passes run (the PBR
    /// shader then writes its indirect light into the scene target's
    /// own images instead of adding it), y the occlusion radius (m),
    /// z the reflection distance (m), w `1` when reflections are on.
    Gi = 35,
    /// `vec4 u_attenuation`: Beer–Lambert absorption coefficients `σ_a` (`m⁻¹`) in
    /// xyz and Cauchy dispersion coefficient `B` (`µm²`) in w, for
    /// [`Program::Transmission`].
    Volume = 36,
    /// `vec4 u_coat`: layered-surface clearcoat strength (`x`), clearcoat
    /// roughness (`y`), specular anisotropy (`z`, `-1..=1`), and anisotropy
    /// rotation in radians (`w`).
    Coat = 37,
    /// `vec4 u_sheen`: layered-surface microfibre sheen linear RGB (`xyz`)
    /// and sheen perceptual roughness (`w`).
    Sheen = 38,
    /// `vec4 u_film`: spectral Fresnel / thin-film control — `x` = LUT enabled
    /// (`1` / `0`), `y` = `film_thickness_nm`, `z` = `film_max_thickness_nm`,
    /// `w` = `film_variation_nm`.
    Film = 39,
    /// `vec4 u_subsurface`: during [`Program::Pbr`], Burley diffusion shape
    /// `d.rgb` (metres) in `xyz` and thickness/enable in `w` (`0` = off,
    /// `< 0` = measure from back-face depth, `> 0` = constant thickness in m);
    /// during [`Program::Sss`], `x` = vertical focal length in pixels,
    /// `y` = combine flag (`0` = horizontal blur, `1` = vertical + add specular).
    Subsurface = 40,
    /// `float u_parallax`: parallax occlusion mapping depth in UV units
    /// (`0` = disabled, `> 0` = active using `u_heightMap`).
    Parallax = 41,
    /// `vec4 u_cloudLayer`: `base_m`, `top_m`, `cover`, `kind` (`0..3`).
    CloudLayer = 42,
    /// `vec4 u_cloudWind`: `wind_x`, `wind_z`, `time_s`, `extinction`.
    CloudWind = 43,
    /// `vec4 u_cloudSun`: `sun_dir.xyz`, `sun_lux`.
    CloudSun = 44,
    /// `vec4 u_cloudLight`: `sun_color.rgb`, `sky_nits`.
    CloudLight = 45,
    /// `vec4 u_cloudSky`: `sky_color.rgb`, `shadow_extent_m`.
    CloudSky = 46,
    /// `vec4 u_cloudShadow`: `anchor_x`, `anchor_z`, `inv_span`, `active` (`1`/`0`).
    CloudShadow = 47,
    /// `vec4 u_terrainRing`: camera-relative ring origin `xz`, `spacing`, `half_n`.
    TerrainRing = 48,
    /// `vec4 u_terrainAtlas`: integer `origin_gx`, `origin_gz`, `tile_size`, `level`.
    TerrainAtlas = 49,
    /// `vec4 u_terrainHeight`: `min_height`, `height_scale`, `levels`, `debug_rings`.
    TerrainHeight = 50,
    /// `vec4 u_atmosRayleigh`: sea-level Rayleigh `beta_R.rgb` (`m⁻¹`), `active` (`1`/`0`).
    AtmosRayleigh = 51,
    /// `vec4 u_atmosAerosol`: sea-level aerosol `beta_A.rgb` (`m⁻¹`), phase `g`.
    AtmosAerosol = 52,
    /// `vec4 u_atmosScale`: `H_R`, `H_A`, `floating_origin_y`, `sun_lux`.
    AtmosScale = 53,
    /// `vec4 u_atmosSun`: unit `sun_dir.xyz`, `turbidity`.
    AtmosSun = 54,
    /// `vec4 u_atmosSunColor`: linear `sun_color.rgb`, `sky_nits`.
    AtmosSunColor = 55,
    /// `vec4 u_atmosSkyColor`: linear `sky_color.rgb`, reserved `0`.
    AtmosSkyColor = 56,
    /// `vec4 u_impostor`: `grid`, `radius`, `0`, `0`.
    Impostor = 57,
    /// `float u_transmissionDiffuse`: thin-surface diffuse transmission
    /// fraction (`0..=1`) for leaves and backlit sheets.
    TransmissionDiffuse = 58,
    /// `vec4 u_grassBounds`: grass tile grid origin `(min_x, min_z)` relative to
    /// floating origin and inverse extent `(1/span_x, 1/span_z)`.
    GrassBounds = 59,
    /// `vec4 u_grassParams`: `x` = maximum horizontal bend per unit blade height.
    GrassParams = 60,
    /// `vec4 u_snow`: snow-layer blend over any PBR material — `x` = coverage
    /// (`0..=1`, `0` = off), `y` = snow albedo (`0.50..=0.90`), `z` = crystal
    /// glint sparkle strength (`0..=1`), `w` = `1` to modulate coverage by the
    /// Rust-uploaded mask in `u_metalRoughMap.r` (`0` = uniform coverage).
    Snow = 61,
    /// `vec4 u_oceanCascade`: `xyz` = `1 / patch_size` for the 3 cascades, `w` = atlas tile resolution `N`.
    OceanCascade = 62,
    /// `vec4 u_oceanScale`: `x` = max horizontal displacement (m), `y` = max height (m),
    /// `z` = choppiness, `w` = foam strength.
    OceanScale = 63,
    /// `vec4 u_oceanWater`: `rgb` = Beer–Lambert water body colour, `a` = water depth (m).
    OceanWater = 64,
    /// `vec4 u_skySh0`: Sloan SH irradiance polynomial row 0 (`shAr`).
    SkySh0 = 65,
    /// `vec4 u_skySh1`: Sloan SH irradiance polynomial row 1 (`shAg`).
    SkySh1 = 66,
    /// `vec4 u_skySh2`: Sloan SH irradiance polynomial row 2 (`shAb`).
    SkySh2 = 67,
    /// `vec4 u_skySh3`: Sloan SH irradiance polynomial row 3 (`shBr`).
    SkySh3 = 68,
    /// `vec4 u_skySh4`: Sloan SH irradiance polynomial row 4 (`shBg`).
    SkySh4 = 69,
    /// `vec4 u_skySh5`: Sloan SH irradiance polynomial row 5 (`shBb`).
    SkySh5 = 70,
    /// `vec4 u_skySh6`: Sloan SH irradiance polynomial row 6 (`shC.rgb`, `active` in `w`).
    SkySh6 = 71,
    /// `vec4 u_skyIblParams`: `[mip_count, tile_inner, tile_size, outdoor_flag]`.
    SkyIblParams = 72,
    /// `vec4 u_lightLutParams`: `[ltc_size, total_height, ies_rows, active_flag]`.
    LightLutParams = 73,
    /// `vec4 u_contactShadow`: `[distance_m, thickness_m, strength, active_flag]`.
    ContactShadow = 74,
    /// `vec4 u_cameraDof`: thin-lens depth of field parameters — `x` = signed
    /// circle-of-confusion scale in pixels at infinity (`0` = off), `y` = focus
    /// distance in metres, `z` = perspective `proj[10]`, `w` = perspective
    /// `proj[14]` (so `depth_m = w / (z_ndc + z)`). During [`Program::Taa`],
    /// `xy` carry the frame's Halton sub-pixel jitter in internal render pixels
    /// while `zw` carry `(proj[10], proj[14])` for linear-depth disocclusion.
    CameraDof = 75,
    /// `vec4 u_cameraMotion`: motion blur parameters — `x` = shutter / frame_dt
    /// velocity multiplier (`0` = off), `y` = max blur radius in pixels,
    /// `z` = per-node velocity scale (or deterministic jitter frame index in
    /// gather pass), `w` = tile size in pixels.
    CameraMotion = 76,
    /// `vec4 u_cameraLens`: physical lens vignette & dispersion — `x` =
    /// `sensor_w / focal_length` (`0` = off), `y` = `sensor_h / focal_length`,
    /// `z` = aperture-scaled optical vignetting coefficient, `w` = subtle
    /// lateral chromatic aberration strength.
    CameraLens = 77,
    /// `vec4 u_cameraGrade`: colour grading, sensor grain & post-TAA sharpening —
    /// `x` = 3D LUT blend strength (`0` = neutral/off, `1` = active), `y` =
    /// ISO-scaled grain amplitude (`0` = off), `z` = deterministic frame index
    /// seed, `w` = post-TAA RCAS sharpening strength (`0` = off, `(0..=1]` = active).
    CameraGrade = 78,
    /// `vec4 u_triplanar`: `xy` = UV offset `(du, dv)`, `z` = world-space
    /// repeats per metre, `w` = `1` when triplanar projection is active (`0` = UV).
    Triplanar = 79,
    /// `float u_shadowFrame`: deterministic TAA frame index used to rotate the
    /// shadow PCF disc each frame so temporal anti-aliasing averages out grain.
    ShadowFrame = 80,
    /// `mat4 u_shadowCascadeMat1`: world → clip of sun shadow cascade 1 (mid).
    ShadowCascadeMat1 = 81,
    /// `mat4 u_shadowCascadeMat2`: world → clip of sun shadow cascade 2 (far).
    ShadowCascadeMat2 = 82,
    /// `vec4 u_shadowCascadeSplits`: far view-depth split distances `(s0, s1, s2)`
    /// in metres, and `slot + 1` in `w` (`0` when no cascaded sun map is active).
    ShadowCascadeSplits = 83,
    /// `vec4 u_shadowCascadeTexels`: world-space texel size (m) of cascades 0, 1, 2
    /// in `xyz`, and each cascade quadrant's pixel resolution in `w`.
    ShadowCascadeTexels = 84,
    /// `vec4 u_shadowCascadeDir`: unit camera forward direction in `xyz` (for
    /// view-space depth selection) and camera near plane distance in `w`.
    ShadowCascadeDir = 85,
    /// `vec4 u_bakedParams`: `[light_count, use_lightmap_for_node, refl_mips, refl_inner]`.
    BakedParams = 86,
    /// `vec4 u_bakedReflPos`: `[refl_pos.x, refl_pos.y, refl_pos.z, refl_tile]`.
    BakedReflPos = 87,
    /// `vec4 u_bakedBoxMin`: `[box_min.x, box_min.y, box_min.z, has_volume]`.
    BakedBoxMin = 88,
    /// `vec4 u_bakedBoxMax`: `[box_max.x, box_max.y, box_max.z, vol_cols]`.
    BakedBoxMax = 89,
    /// `vec4 u_bakedVolOrigin`: `[vol_origin.x, vol_origin.y, vol_origin.z, normal_bias]`.
    BakedVolOrigin = 90,
    /// `vec4 u_bakedVolSpacing`: `[vol_spacing.x, vol_spacing.y, vol_spacing.z, 0.0]`.
    BakedVolSpacing = 91,
    /// `vec4 u_bakedVolCounts`: `[nx, ny, nz, total_probes]`.
    BakedVolCounts = 92,
    /// `vec4 u_bakedWeight0`: live RGB weight for baked light channel 0.
    BakedWeight0 = 93,
    /// `vec4 u_bakedWeight1`: live RGB weight for baked light channel 1.
    BakedWeight1 = 94,
    /// `vec4 u_bakedWeight2`: live RGB weight for baked light channel 2.
    BakedWeight2 = 95,
    /// `vec4 u_bakedWeight3`: live RGB weight for baked light channel 3.
    BakedWeight3 = 96,
    /// `vec4 u_bakedWeight4`: live RGB weight for baked light channel 4.
    BakedWeight4 = 97,
    /// `vec4 u_bakedWeight5`: live RGB weight for baked light channel 5.
    BakedWeight5 = 98,
    /// `vec4 u_bakedWeight6`: live RGB weight for baked light channel 6.
    BakedWeight6 = 99,
    /// `vec4 u_bakedWeight7`: live RGB weight for baked light channel 7.
    BakedWeight7 = 100,
    /// `vec4 u_cloudCoverage`: `[xmin, zmin, inv_dx, inv_dz]` for the optional
    /// 2D volumetric cloud coverage map (`z <= 0` = disabled).
    CloudCoverage = 101,
    /// `vec4 u_surfaceDetail`: `[detail_scale, detail_strength, macro_variation, flags]`
    /// where `flags` bit 0 = packed NxyRAO + detail map on unit 2,
    /// bit 1 = isotropic stochastic hex-tile, bit 2 = directional plank-aligned anti-tiling.
    SurfaceDetail = 102,
    /// `vec4 u_reflProbeParams`: `[active_count, mip_count, top_inner, probe_height]`
    /// for live local reflection probes (`x <= 0.5` = disabled).
    ReflProbeParams = 103,
    /// `vec4 u_reflProbePos0`: `[cx, cy, cz, blend_distance]` for live probe 0.
    ReflProbePos0 = 104,
    /// `vec4 u_reflProbePos1`: `[cx, cy, cz, blend_distance]` for live probe 1.
    ReflProbePos1 = 105,
    /// `vec4 u_reflProbePos2`: `[cx, cy, cz, blend_distance]` for live probe 2.
    ReflProbePos2 = 106,
    /// `vec4 u_reflProbePos3`: `[cx, cy, cz, blend_distance]` for live probe 3.
    ReflProbePos3 = 107,
    /// `vec4 u_reflProbeMin0`: `[min_x, min_y, min_z, active]` for live probe 0.
    ReflProbeMin0 = 108,
    /// `vec4 u_reflProbeMin1`: `[min_x, min_y, min_z, active]` for live probe 1.
    ReflProbeMin1 = 109,
    /// `vec4 u_reflProbeMin2`: `[min_x, min_y, min_z, active]` for live probe 2.
    ReflProbeMin2 = 110,
    /// `vec4 u_reflProbeMin3`: `[min_x, min_y, min_z, active]` for live probe 3.
    ReflProbeMin3 = 111,
    /// `vec4 u_reflProbeMax0`: `[max_x, max_y, max_z, 0.0]` for live probe 0.
    ReflProbeMax0 = 112,
    /// `vec4 u_reflProbeMax1`: `[max_x, max_y, max_z, 0.0]` for live probe 1.
    ReflProbeMax1 = 113,
    /// `vec4 u_reflProbeMax2`: `[max_x, max_y, max_z, 0.0]` for live probe 2.
    ReflProbeMax2 = 114,
    /// `vec4 u_reflProbeMax3`: `[max_x, max_y, max_z, 0.0]` for live probe 3.
    ReflProbeMax3 = 115,
    /// `vec4 u_weatherSurface`: `[wetness, porosity, puddle_level, dust]` for
    /// the unified PBR surface-weather layer (`surface_weather.rs`).
    WeatherSurface = 116,
    /// `vec4 u_weatherSnow`: `[snow_coverage, snow_albedo, snow_glint, exposure]`
    /// applied strictly to upward-facing slopes (`n·up > cos(50°)`).
    WeatherSnow = 117,
    /// `vec4 u_weatherAnim`: `[rain_strength, time_s, wind_slant, flags]` where
    /// `flags` bit 0 = height map bound, bit 1 = packed height in `albedo.a`,
    /// bit 2 = full puddle sheet override.
    WeatherAnim = 118,
    /// `vec4 u_glassRain`: `[intensity, time_s, wind_slant, scale]` for rain
    /// droplets and streaks on transmissive glass (`transmission.frag`) and
    /// camera-lens drops (`composite.frag`).
    GlassRain = 119,
    /// `vec4 u_foliage`: `[alpha_cutoff (>0 discards), translucency_glow, double_sided (>0.5), reserved]`.
    Foliage = 120,
    /// `vec4 u_lodFade`: `[fade, 0, 0, 0]` for 4×4 Bayer ordered-dither LOD
    /// cross-fade on non-instanced nodes (`0` = off, `> 0` = finer LOD fading
    /// out keeping `bayer < fade`, `< 0` = coarser LOD fading in keeping
    /// `bayer >= -fade`).
    LodFade = 121,
    /// `vec4 u_cameraGlare`: quarter-resolution lens glare parameters —
    /// `x` = aperture blade count (`0` = off), `y` = starburst rotation
    /// (radians), `z` = spike length in full-resolution pixels, `w` = fraction
    /// of the bloom budget redirected into starburst and ghosts (`0..=1`).
    CameraGlare = 122,
    /// `vec4 u_airFroxel`: froxel volume atlas layout `[columns, rows, tiles_x, tiles_y]`.
    AirFroxel = 123,
    /// `vec4 u_airTemporal`: froxel temporal reprojection `[prev_eye.x, prev_eye.y, prev_eye.z, history_weight]`.
    AirTemporal = 124,
    /// `mat4 u_causticMap`: light-space sun caustic ratio-map projection —
    /// col 0 = `(u_axis / span_u, -u_min / span_u)`,
    /// col 1 = `(v_axis / span_v, -v_min / span_v)`,
    /// col 2 = `(sun_dir.xyz, w_emit)`,
    /// col 3 = `(active_mode: 0 off / 1 shared / 2 dedicated, texels, span_u, span_v)`.
    CausticMap = 125,
    /// `vec4 u_wearBare`: linear RGB bare-substrate colour revealed by worn
    /// edges and floor scuffs in `xyz`, and active flag (`1`/`0`) in `w`.
    WearBare = 126,
    /// `vec4 u_wearTint`: linear RGB tint-shift target (sun-faded fabric,
    /// brass oxide tarnish, warm wood patina) in `xyz`, and metallic-tarnish
    /// flag (`1` for metal oxide dulling, `0` otherwise) in `w`.
    WearTint = 127,
    /// `vec4 u_spectralLo`: bands 0–3 of the current material's 8-band
    /// reflectance spectrum (`[0; 4]` with `SpectralHi = [0; 4]` disables
    /// band-by-band shading).
    SpectralLo = 128,
    /// `vec4 u_spectralHi`: bands 4–7 of the current material's 8-band
    /// reflectance spectrum.
    SpectralHi = 129,
}

impl Uniform {
    /// Number of slots.
    pub const COUNT: u32 = 130;

    /// The four live reflection-probe centre + blend uniform slots.
    pub const REFL_PROBE_POS: [Uniform; 4] = [
        Uniform::ReflProbePos0,
        Uniform::ReflProbePos1,
        Uniform::ReflProbePos2,
        Uniform::ReflProbePos3,
    ];

    /// The four live reflection-probe box-min + ready-flag uniform slots.
    pub const REFL_PROBE_MIN: [Uniform; 4] = [
        Uniform::ReflProbeMin0,
        Uniform::ReflProbeMin1,
        Uniform::ReflProbeMin2,
        Uniform::ReflProbeMin3,
    ];

    /// The four live reflection-probe box-max uniform slots.
    pub const REFL_PROBE_MAX: [Uniform; 4] = [
        Uniform::ReflProbeMax0,
        Uniform::ReflProbeMax1,
        Uniform::ReflProbeMax2,
        Uniform::ReflProbeMax3,
    ];

    /// The seven shared baked-light uniform slots in [`crate::BakedLight::scene_uniforms`] order.
    pub const BAKED_SCENE: [Uniform; 7] = [
        Uniform::BakedParams,
        Uniform::BakedReflPos,
        Uniform::BakedBoxMin,
        Uniform::BakedBoxMax,
        Uniform::BakedVolOrigin,
        Uniform::BakedVolSpacing,
        Uniform::BakedVolCounts,
    ];

    /// The eight per-light live mixing weight uniform slots (`u_bakedWeight0..7`).
    pub const BAKED_WEIGHTS: [Uniform; crate::bake::MAX_BAKED_LIGHTS] = [
        Uniform::BakedWeight0,
        Uniform::BakedWeight1,
        Uniform::BakedWeight2,
        Uniform::BakedWeight3,
        Uniform::BakedWeight4,
        Uniform::BakedWeight5,
        Uniform::BakedWeight6,
        Uniform::BakedWeight7,
    ];

    /// The seven spherical-harmonic sky-IBL uniform slots in [`crate::Sh9::pack_uniforms`] order.
    pub const SKY_SH: [Uniform; 7] = [
        Uniform::SkySh0,
        Uniform::SkySh1,
        Uniform::SkySh2,
        Uniform::SkySh3,
        Uniform::SkySh4,
        Uniform::SkySh5,
        Uniform::SkySh6,
    ];

    /// The aerial-perspective uniform slots, in [`crate::media::Atmosphere::uniforms`]
    /// order.
    pub const ATMOS: [Uniform; crate::media::ATMOS_UNIFORM_COUNT] = [
        Uniform::AtmosRayleigh,
        Uniform::AtmosAerosol,
        Uniform::AtmosScale,
        Uniform::AtmosSun,
        Uniform::AtmosSunColor,
        Uniform::AtmosSkyColor,
    ];

    /// The cloud layer's uniform slots, in [`crate::clouds::CloudLayer::uniforms`]
    /// order.
    pub const CLOUDS: [Uniform; crate::clouds::CLOUD_UNIFORM_COUNT] = [
        Uniform::CloudLayer,
        Uniform::CloudWind,
        Uniform::CloudSun,
        Uniform::CloudLight,
        Uniform::CloudSky,
    ];

    /// The medium's uniform slots, in [`crate::media::Medium::uniforms`]
    /// order.
    pub const AIR: [Uniform; 6] = [
        Uniform::AirMedium,
        Uniform::AirGrid,
        Uniform::AirVolume0Min,
        Uniform::AirVolume0Max,
        Uniform::AirVolume1Min,
        Uniform::AirVolume1Max,
    ];

    /// The `ShadowMat` slot of shadow slot `s` (`0..4`).
    pub fn shadow_mat(s: usize) -> Uniform {
        [
            Uniform::ShadowMat0,
            Uniform::ShadowMat1,
            Uniform::ShadowMat2,
            Uniform::ShadowMat3,
        ][s.min(3)]
    }

    /// The `ShadowParams` slot of shadow slot `s` (`0..4`).
    pub fn shadow_params(s: usize) -> Uniform {
        [
            Uniform::ShadowParams0,
            Uniform::ShadowParams1,
            Uniform::ShadowParams2,
            Uniform::ShadowParams3,
        ][s.min(3)]
    }
}

/// What a render target holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum TargetFormat {
    /// What a scene is drawn into: two half-float RGBA images (attachment
    /// 0 the light, attachment 1 the glow of glowing surfaces) and a depth
    /// image, readable as attachment 2.
    Scene = 0,
    /// One half-float RGBA image, for full-screen passes.
    Color = 1,
    /// A flat shadow-map array: [`crate::shadow::MAX_SHADOWS`] layers of
    /// 32-bit float images of distances (metres) and one shared depth buffer,
    /// sampled without filtering. Drawn one layer at a time
    /// ([`Command::BindShadowLayer`]).
    ShadowMap = 2,
    /// A point light's shadow map: six 32-bit float images on the faces
    /// of a cube, and one depth buffer they share. Drawn one face at a time
    /// ([`Command::BindCubeFace`]).
    ShadowCube = 3,
    /// A [`TargetFormat::Scene`] with two more half-float images for the
    /// screen-space indirect light ([`crate::screen_gi`]): attachment 3
    /// each pixel's specular reflectance (rgb) and roughness (a), and
    /// attachment 4 its diffuse indirect light, both written by the PBR
    /// shader. Attachments 0–2 are as in a scene target.
    GiScene = 4,
}

/// The [`Command::BindTarget`] word that means "the screen".
pub const SCREEN: u32 = u32::MAX;

/// `f32`s per light in [`Command::SetLights`].
pub const LIGHT_STRIDE: usize = 16;

/// `f32`s per light in [`Command::SetLightSpectra`] (8 spectral bands).
pub const LIGHT_SPECTRAL_STRIDE: usize = 8;

/// `f32`s per instance in [`Command::DrawInstancedTransforms`]: three 4-float
/// rows — `[tx, ty, tz, scale]`, `[qx, qy, qz, qw]`, `[r, g, b, a]`.
pub const INSTANCE_TRANSFORM_STRIDE: usize = 12;

/// How fragments combine with what is already drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Blend {
    /// Overwrite.
    Off = 0,
    /// `src·α + dst·(1 − α)`: glass.
    Alpha = 1,
    /// `src·α + dst`: light adding up.
    Additive = 2,
}

/// Which triangle winding is culled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Cull {
    /// Cull back faces (the default for closed solids seen from outside).
    Back = 0,
    /// Cull front faces (used by the back-face thickness pass and interior views).
    Front = 1,
    /// Draw both sides (two-sided sheets).
    Off = 2,
}

/// One decoded command.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Clear colour and depth.
    Clear([f32; 4]),
    /// Set the viewport, in pixels.
    Viewport(u32, u32),
    /// Bind a built-in program.
    SetProgram(Program),
    /// Set a `mat4` uniform.
    SetUniformMat4(Uniform, [f32; 16]),
    /// Set a `vec4` uniform.
    SetUniformVec4(Uniform, [f32; 4]),
    /// Set a `float` uniform.
    SetUniformF32(Uniform, f32),
    /// Bind a mesh's vertex and index buffers.
    BindMesh(u32),
    /// Draw `count` indices starting at `first`.
    DrawIndexed {
        /// Indices to draw.
        count: u32,
        /// First index.
        first: u32,
    },
    /// Draw the bound mesh once per offset.
    DrawInstanced {
        /// Indices per instance.
        count: u32,
        /// Per-instance world offsets.
        offsets: Vec<[f32; 3]>,
    },
    /// Set the blend mode.
    SetBlend(Blend),
    /// Enable/disable depth testing and depth writes.
    SetDepth {
        /// Depth test on.
        test: bool,
        /// Depth writes on.
        write: bool,
    },
    /// Sets the lights the [`Program::Pbr`] shader loops over
    /// (`vec4 u_lights[32]`, `int u_lightCount`). At most
    /// [`crate::MAX_LIGHTS`]: the decoder rejects a ninth. Each light is
    /// [`LIGHT_STRIDE`] floats, as four `vec4`s:
    ///
    /// ```text
    /// 0  position.xyz (sun: direction toward it)   kind (0 sun, 1 point, 2 spot)
    /// 4  colour.rgb                                intensity (sun: lux, else candela)
    /// 8  spot axis.xyz (away from the lamp)        range (0 = none)
    /// 12 cos(outer)  cos(inner)  shadow slot + 1 (0 = casts none)  0
    /// ```
    SetLights(Vec<[f32; LIGHT_STRIDE]>),
    /// Binds the textures the [`Program::Pbr`] shader samples: albedo,
    /// metal/roughness and normal map, by the ids the backend uploaded them
    /// under ([`crate::TextureId`]). [`crate::scene::NO_TEXTURE`] in a slot
    /// binds a neutral 1×1 texture (white; or a flat normal) so the
    /// material's own values come through unchanged.
    BindTextures([u32; 3]),
    /// Makes sure render target `id` exists at `width × height` pixels in
    /// `format`. A backend allocates it the first time, reallocates it when
    /// the size changes and otherwise does nothing, so a frame can (and
    /// does) carry its targets every time: each frame is complete on its
    /// own, whatever the backend saw before. Targets hold half-float
    /// (16-bit) colour, so light far brighter than white is kept.
    CreateTarget {
        /// The target's id, chosen by the frame.
        id: u32,
        /// Pixels across.
        width: u32,
        /// Pixels down.
        height: u32,
        /// What it holds.
        format: TargetFormat,
    },
    /// Draws from now on go into target `id`, or to the screen for `None`.
    BindTarget(Option<u32>),
    /// Lets the next full-screen pass read image number `attachment` of
    /// target `target` through texture unit `unit` (`u_src0` reads unit 0,
    /// `u_src1` unit 1).
    BindTexture {
        /// Texture unit, 0 or 1.
        unit: u32,
        /// The target to read.
        target: u32,
        /// Which of its images: 0 the light, 1 the glow, and for a
        /// [`TargetFormat::Scene`] target 2 its depth (what TAA reprojects).
        attachment: u32,
    },
    /// Draws one triangle covering the viewport with full-screen program
    /// `p` (see [`Program::is_fullscreen`]). It must already be the bound
    /// program: its uniforms are set first, then the pass is drawn.
    FullscreenPass(Program),
    /// Draws from now on go into face `face` (`0..6`: +x, −x, +y, −y, +z,
    /// −z) of [`TargetFormat::ShadowCube`] target `target`.
    BindCubeFace {
        /// The cube target.
        target: u32,
        /// Which face.
        face: u32,
    },
    /// Draws from now on go into layer `layer` (`0..4`,
    /// [`crate::shadow::MAX_SHADOWS`]) of [`TargetFormat::ShadowMap`] array
    /// target `target`.
    BindShadowLayer {
        /// The shadow-map array target.
        target: u32,
        /// Which layer (`0..4`, matching shadow slot `s`).
        layer: u32,
    },
    /// Lets [`Program::Pbr`] (plus [`Program::Air`] and [`Program::Motes`])
    /// read shadow map target `target`. A [`TargetFormat::ShadowMap`] target
    /// binds the shared 4-layer array on `u_shadowMaps`; a
    /// [`TargetFormat::ShadowCube`] target binds slot `slot` (`0..4`,
    /// [`crate::shadow::MAX_SHADOWS`]) on `u_shadowCube<slot>`.
    BindShadow {
        /// The shadow slot (used for cubes; `0` for the shared flat array).
        slot: u32,
        /// A [`TargetFormat::ShadowMap`] or [`TargetFormat::ShadowCube`] target.
        target: u32,
    },
    /// Replaces the vertices of mesh `mesh`, which the backend already
    /// holds, with new interleaved positions and normals
    /// ([`crate::mesh::VERTEX_STRIDE`] floats each). Its triangles stay the
    /// same, so only the moving part of a deforming surface (a curtain in a
    /// breeze, a falling tablecloth) crosses to the GPU each frame. The
    /// vertex count must match what was uploaded.
    UpdateMesh {
        /// The mesh to update.
        mesh: u32,
        /// Its new vertices.
        vertices: Vec<f32>,
    },
    /// Binds the 3D texture uploaded under volume id `id` for
    /// [`Program::Volume`] to sample as `u_volume`. Like meshes and
    /// textures, the backend uploads volumes outside the command stream (a
    /// simulation can refresh one every frame); the command only names it.
    BindVolume(u32),
    /// Binds the texture uploaded under `id` as the picture a
    /// [`crate::LightSource::Projector`] throws (`u_projMap` in the PBR
    /// shader). Sent after [`Command::SetLights`] when a projector is lit.
    BindProjector(u32),
    /// Uploads the irradiance probes' texture atlas
    /// ([`crate::probes::Probes::write_texels`]): `width × height` RGBA
    /// texels as `f32`s, rows from the top. The backend keeps it (half
    /// float, bilinear) and binds it as `u_probes` for every program that
    /// reads probes, until the next upload: a frame sends it only when the
    /// probes have changed, like [`Command::UpdateMesh`].
    UploadProbes {
        /// Texels across.
        width: u32,
        /// Texels down.
        height: u32,
        /// `width · height · 4` floats.
        texels: Vec<f32>,
    },
    /// Sets face culling (`Cull::Back` by default).
    SetCull(Cull),
    /// Binds the uploaded 32×32 directional-albedo lookup texture
    /// ([`crate::brdf::multiscatter_lut`]) as `u_essLut` in [`Program::Pbr`]
    /// for multiple-scattering energy compensation.
    BindLut(u32),
    /// Binds an uploaded spectral conductor or thin-film Fresnel lookup texture
    /// ([`crate::brdf::metal_fresnel_lut`] / [`crate::brdf::thin_film_lut`]) as
    /// `u_fresnelLut` in [`Program::Pbr`].
    BindFresnelLut(u32),
    /// Binds an uploaded linear height map texture as `u_heightMap` in
    /// [`Program::Pbr`] for parallax occlusion mapping.
    BindHeightMap(u32),
    /// Binds render target `id`'s colour image as `u_cloudShadowMap` in
    /// [`Program::Pbr`] for projected volumetric cloud shadows.
    BindCloudShadow(u32),
    /// Draws the bound mesh once per full per-instance transform (translation,
    /// rotation quaternion, uniform scale and colour tint).
    DrawInstancedTransforms {
        /// Indices per instance.
        count: u32,
        /// Packed per-instance transforms, [`INSTANCE_TRANSFORM_STRIDE`] floats
        /// each: `[tx, ty, tz, scale]`, `[qx, qy, qz, qw]`, `[r, g, b, a]`.
        transforms: Vec<[f32; INSTANCE_TRANSFORM_STRIDE]>,
    },
    /// Uploads the clipmap terrain's packed RGBA8 toroidal height atlas
    /// (`width × height` texels packed as `R | (G << 8) | (B << 16) | (A << 24)`).
    /// Only sent when a clipmap ring shifts.
    UploadTerrain {
        /// Texels across (`levels * tile_size`).
        width: u32,
        /// Texels down (`tile_size`).
        height: u32,
        /// `width · height` packed RGBA8 words.
        texels: Vec<u32>,
    },
    /// Uploads the per-tile wind bend texture (`width × height` packed RGBA8
    /// words: `R = bend_x`, `G = bend_z`, `B = gust_intensity`, `A = 255`) for
    /// [`Program::Grass`].
    UploadGrass {
        /// Tile columns.
        width: u32,
        /// Tile rows.
        height: u32,
        /// `width · height` packed RGBA8 words.
        texels: Vec<u32>,
    },
    /// Uploads the GGX-prefiltered octahedral sky IBL roughness mip strip
    /// (`width × height` RGBA float texels, stored as RGBA16F on `u_skyIbl`).
    UploadSkyIbl {
        /// Texels across (`mip_count * tile_size`).
        width: u32,
        /// Texels down (`tile_size`).
        height: u32,
        /// `width · height · 4` floats.
        texels: Vec<f32>,
    },
    /// Uploads the combined LTC + IES lighting lookup atlas (`width × height`
    /// RGBA float texels, stored as RGBA16F on `u_lightLut`).
    UploadLightLut {
        /// Texels across (`2 * LTC_TABLE_SIZE`).
        width: u32,
        /// Texels down (`LTC_TABLE_SIZE + ies_profile_count`).
        height: u32,
        /// `width · height · 4` floats.
        texels: Vec<f32>,
    },
    /// Uploads a `size × size × size` 3D colour-grading lookup table (packed
    /// RGBA8 words, R fastest then G then B) sampled by [`Program::Tonemap`].
    UploadGradingLut {
        /// Side length of the cube (typically `32`).
        size: u32,
        /// `size³` packed RGBA8 words.
        texels: Vec<u32>,
    },
    /// Sets a sub-viewport rectangle `(x, y, width, height)` in pixels, used to
    /// draw sun shadow cascades into quadrants of one shadow-atlas target.
    ViewportRect {
        /// Left pixel offset.
        x: u32,
        /// Bottom pixel offset.
        y: u32,
        /// Rectangle width in pixels.
        width: u32,
        /// Rectangle height in pixels.
        height: u32,
    },
    /// Uploads the combined per-light baked lighting stack (lightmaps, GGX
    /// reflection probes, and movable-object irradiance volume) as one
    /// `width × height × layers` RGBA16F `TEXTURE_2D_ARRAY` onto `u_bakedAtlas`.
    UploadBakedAtlas {
        /// Texels across.
        width: u32,
        /// Texels down (`lm_height + refl_height + vol_height`).
        height: u32,
        /// Number of baked light channels (`1..=MAX_BAKED_LIGHTS`).
        layers: u32,
        /// `width · height · layers · 4` linear RGBA floats.
        texels: Vec<f32>,
    },
    /// Uploads the `size × size × size` 3D RGBA8 high-frequency cloud detail
    /// volume (`R` = 3-octave Worley erosion, `GBA` = divergence-free 3D curl
    /// noise) sampled by [`Program::Clouds`] as `u_cloudDetail`.
    UploadCloudDetail {
        /// Side length of the cube (typically `32`).
        size: u32,
        /// `size³` packed RGBA8 words.
        texels: Vec<u32>,
    },
    /// Uploads the live local reflection-probe GGX octahedral mip-pyramid stack
    /// (`width × height` RGBA float texels, stored as RGBA16F on `u_reflProbes`).
    UploadReflectionProbes {
        /// Texels across (one compact pyramid width).
        width: u32,
        /// Texels down (`probe_count * probe_height`).
        height: u32,
        /// `width · height · 4` linear RGBA floats.
        texels: Vec<f32>,
    },
    /// Uploads (or replaces) RGBA8 2D texture `id` (`width × height` texels,
    /// rows from `v = 0`); backends generate mipmaps on the GPU. `srgb` marks
    /// colour data (`SRGB8_ALPHA8`, decoded to linear on sampling); `false`
    /// keeps linear data (`RGBA8`, e.g. roughness/metalness, normal or height
    /// maps).
    UploadTexture {
        /// Texture slot id ([`crate::TextureId`]).
        id: u32,
        /// Texels across (must be non-zero).
        width: u32,
        /// Texels down (must be non-zero).
        height: u32,
        /// `true` for sRGB colour (albedo), `false` for linear data.
        srgb: bool,
        /// `width · height · 4` RGBA8 bytes, rows from `v = 0`.
        pixels: Vec<u8>,
    },
    /// Uploads `1..=MAX_BONES` column-major `4×4` skinning matrices
    /// (`M_i = W_i · B_i⁻¹`) to `u_bones[32]` on the active skinned shader
    /// program ([`Program::PbrSkinned`] or [`Program::DepthSkinned`]).
    SetBonePalette(Vec<[f32; 16]>),
    /// Begins recording a reusable static geometry segment (`id`, 64-bit content `hash`).
    BeginSegment {
        /// Segment identifier unique within the frame's pass set.
        id: u32,
        /// 64-bit FNV-1a hash of the segment's draw-level command words.
        hash: u64,
    },
    /// Ends the currently open static geometry segment and executes it.
    EndSegment,
    /// Replays a previously recorded static geometry segment `(id, hash)`.
    ReplaySegment {
        /// Segment identifier matching an earlier [`Command::BeginSegment`].
        id: u32,
        /// Expected 64-bit content hash for validation.
        hash: u64,
    },
    /// Runs GPU frustum culling for static segment `id` against six inward-facing
    /// planes `[nx, ny, nz, d]` before its render pass opens.
    CullSegment {
        /// Segment identifier whose draws should be frustum-culled.
        id: u32,
        /// Six inward-facing frustum planes `[a, b, c, d]` (boxed to keep `Command` compact).
        planes: Box<[[f32; 4]; 6]>,
    },
    /// Supplies the camera-relative world-space AABB for the immediately following
    /// draw inside a static geometry segment.
    DrawBounds {
        /// Minimum corner `[x, y, z]`.
        min: [f32; 3],
        /// Maximum corner `[x, y, z]`.
        max: [f32; 3],
    },
    /// Program-less compute dispatch instructing the GPU backend to rebuild the
    /// light-space caustic transmittance-ratio map into render target `target`.
    /// Emitted only when [`crate::Scene::caustics`] carries a new revision.
    #[cfg(feature = "caustics")]
    BuildCausticMap {
        /// Render target id ([`crate::pipeline::CAUSTIC_MAP_TARGET`]).
        target: u32,
        /// Map side resolution in texels.
        resolution: u32,
        /// Photons traced per texel.
        photons_per_texel: u32,
        /// Deterministic RNG seed (`0` = unjittered regular grid).
        seed: u32,
        /// 64-bit caustic frame revision hash.
        revision: u64,
        /// Packed light-space frame matrix (see [`Uniform::CausticMap`]).
        frame_mat: Box<[f32; 16]>,
    },
    /// Binds caustic map target `target` onto the selected PBR texture slot
    /// (`0` = shared `t_projMap` / `u_projMap`, `1` = dedicated slot).
    #[cfg(feature = "caustics")]
    BindCausticMap {
        /// Render target id ([`crate::pipeline::CAUSTIC_MAP_TARGET`]).
        target: u32,
        /// Slot policy code (`0` = [`crate::trace::CausticTextureSlot::SharedProjMap`],
        /// `1` = [`crate::trace::CausticTextureSlot::Dedicated`]).
        slot: u32,
    },
    /// Replaces both the vertices and triangle indices of mesh `mesh`. Unlike
    /// [`Command::UpdateMesh`], which keeps fixed triangle topology and only
    /// moves existing vertices, `ReplaceMesh` allows both vertex count and
    /// triangle count to change every frame (e.g. a marching-tetrahedra liquid
    /// surface mesh whose topology changes each step).
    ReplaceMesh {
        /// The mesh to replace.
        mesh: u32,
        /// New interleaved positions and normals ([`crate::mesh::VERTEX_STRIDE`] floats each).
        vertices: Vec<f32>,
        /// New triangle indices (three per triangle).
        indices: Vec<u32>,
    },
    /// Sets the per-light normalised 8-band emission spectra for [`Program::Pbr`]
    /// (`vec4 u_lightBands[16]`, two `vec4`s per light, aligned 1:1 with
    /// [`Command::SetLights`]). A light with all-zero bands is shaded as plain
    /// RGB. At most [`crate::MAX_LIGHTS`] entries.
    SetLightSpectra(Vec<[f32; LIGHT_SPECTRAL_STRIDE]>),
}

/// A frame's commands, encoded. Decoding lives in [`crate::decode`].
#[derive(Debug, Clone, PartialEq)]
pub struct CommandBuffer {
    words: Vec<u32>,
}

impl Default for CommandBuffer {
    fn default() -> CommandBuffer {
        CommandBuffer::new()
    }
}

impl CommandBuffer {
    /// A buffer holding only the header.
    pub fn new() -> CommandBuffer {
        CommandBuffer {
            words: alloc::vec![MAGIC, VERSION],
        }
    }

    /// Empties back to the header, keeping the allocation.
    pub fn clear(&mut self) {
        self.words.truncate(2);
    }

    /// The encoded words.
    pub fn words(&self) -> &[u32] {
        &self.words
    }

    /// Appends one command.
    pub fn push(&mut self, c: &Command) {
        let w = &mut self.words;
        let header = w.len();
        w.push(0);
        let op = match c {
            Command::Clear(rgba) => {
                push_f32_bits(w, rgba);
                1
            }
            Command::Viewport(x, y) => {
                w.extend([*x, *y]);
                2
            }
            Command::SetProgram(p) => {
                w.push(*p as u32);
                3
            }
            Command::SetUniformMat4(u, m) => {
                w.push(*u as u32);
                push_f32_bits(w, m);
                4
            }
            Command::SetUniformVec4(u, v) => {
                w.push(*u as u32);
                push_f32_bits(w, v);
                5
            }
            Command::SetUniformF32(u, f) => {
                w.extend([*u as u32, f.to_bits()]);
                6
            }
            Command::BindMesh(id) => {
                w.push(*id);
                7
            }
            Command::DrawIndexed { count, first } => {
                w.extend([*count, *first]);
                8
            }
            Command::DrawInstanced { count, offsets } => {
                w.push(*count);
                push_f32_bits(w, offsets.as_flattened());
                9
            }
            Command::SetBlend(b) => {
                w.push(*b as u32);
                10
            }
            Command::SetDepth { test, write } => {
                w.extend([u32::from(*test), u32::from(*write)]);
                11
            }
            Command::SetLights(lights) => {
                push_f32_bits(w, lights.as_flattened());
                13
            }
            Command::BindTextures(ids) => {
                w.extend(ids);
                14
            }
            Command::CreateTarget {
                id,
                width,
                height,
                format,
            } => {
                w.extend([*id, *width, *height, *format as u32]);
                15
            }
            Command::BindTarget(t) => {
                w.push(t.unwrap_or(SCREEN));
                16
            }
            Command::BindTexture {
                unit,
                target,
                attachment,
            } => {
                w.extend([*unit, *target, *attachment]);
                17
            }
            Command::FullscreenPass(p) => {
                w.push(*p as u32);
                18
            }
            Command::BindCubeFace { target, face } => {
                w.extend([*target, *face]);
                19
            }
            Command::BindShadowLayer { target, layer } => {
                w.extend([*target, *layer]);
                37
            }
            Command::BindShadow { slot, target } => {
                w.extend([*slot, *target]);
                20
            }
            Command::UpdateMesh { mesh, vertices } => {
                w.push(*mesh);
                push_f32_bits(w, vertices);
                21
            }
            Command::BindVolume(id) => {
                w.push(*id);
                22
            }
            Command::BindProjector(id) => {
                w.push(*id);
                23
            }
            Command::SetCull(cull) => {
                w.push(*cull as u32);
                25
            }
            Command::BindLut(id) => {
                w.push(*id);
                26
            }
            Command::BindFresnelLut(id) => {
                w.push(*id);
                27
            }
            Command::BindHeightMap(id) => {
                w.push(*id);
                28
            }
            Command::BindCloudShadow(id) => {
                w.push(*id);
                29
            }
            Command::DrawInstancedTransforms { count, transforms } => {
                w.push(*count);
                push_f32_bits(w, transforms.as_flattened());
                30
            }
            Command::UploadTerrain {
                width,
                height,
                texels,
            }
            | Command::UploadGrass {
                width,
                height,
                texels,
            } => {
                w.extend([*width, *height]);
                w.extend_from_slice(texels);
                if matches!(c, Command::UploadTerrain { .. }) {
                    31
                } else {
                    32
                }
            }
            Command::UploadProbes {
                width,
                height,
                texels,
            }
            | Command::UploadSkyIbl {
                width,
                height,
                texels,
            }
            | Command::UploadLightLut {
                width,
                height,
                texels,
            }
            | Command::UploadReflectionProbes {
                width,
                height,
                texels,
            } => {
                w.extend([*width, *height]);
                push_f32_bits(w, texels);
                match c {
                    Command::UploadProbes { .. } => 24,
                    Command::UploadSkyIbl { .. } => 33,
                    Command::UploadLightLut { .. } => 34,
                    _ => 40,
                }
            }
            Command::UploadGradingLut { size, texels }
            | Command::UploadCloudDetail { size, texels } => {
                w.push(*size);
                w.extend_from_slice(texels);
                if matches!(c, Command::UploadGradingLut { .. }) {
                    35
                } else {
                    39
                }
            }
            Command::ViewportRect {
                x,
                y,
                width,
                height,
            } => {
                w.extend([*x, *y, *width, *height]);
                36
            }
            Command::UploadBakedAtlas {
                width,
                height,
                layers,
                texels,
            } => {
                w.extend([*width, *height, *layers]);
                push_f32_bits(w, texels);
                38
            }
            Command::UploadTexture {
                id,
                width,
                height,
                srgb,
                pixels,
            } => {
                write_upload_texture_payload(w, *id, *width, *height, *srgb, pixels);
                41
            }
            Command::SetBonePalette(matrices) => {
                push_f32_bits(w, matrices.as_flattened());
                42
            }
            Command::BeginSegment { id, hash } | Command::ReplaySegment { id, hash } => {
                w.extend_from_slice(&[*id, *hash as u32, (*hash >> 32) as u32]);
                if matches!(c, Command::BeginSegment { .. }) {
                    43
                } else {
                    45
                }
            }
            Command::EndSegment => 44,
            Command::CullSegment { id, planes } => {
                w.push(*id);
                push_f32_bits(w, planes.as_flattened());
                46
            }
            Command::DrawBounds { min, max } => {
                push_f32_bits(w, min);
                push_f32_bits(w, max);
                47
            }
            #[cfg(feature = "caustics")]
            Command::BuildCausticMap {
                target,
                resolution,
                photons_per_texel,
                seed,
                revision,
                frame_mat,
            } => {
                w.extend_from_slice(&[
                    *target,
                    *resolution,
                    *photons_per_texel,
                    *seed,
                    *revision as u32,
                    (*revision >> 32) as u32,
                ]);
                push_f32_bits(w, frame_mat.as_slice());
                48
            }
            #[cfg(feature = "caustics")]
            Command::BindCausticMap { target, slot } => {
                w.extend_from_slice(&[*target, *slot]);
                49
            }
            Command::ReplaceMesh {
                mesh,
                vertices,
                indices,
            } => {
                w.push(*mesh);
                w.push(vertices.len() as u32);
                push_f32_bits(w, vertices);
                w.extend_from_slice(indices);
                50
            }
            Command::SetLightSpectra(spectra) => {
                push_f32_bits(w, spectra.as_flattened());
                51
            }
        };
        let payload = (w.len() - header - 1) as u32;
        w[header] = op | (payload << 8);
    }

    #[inline(never)]
    pub(crate) fn push_cmd(&mut self, op: u32, prefix: &[u32], floats: &[f32], tail: &[u32]) {
        let payload = (prefix.len() + floats.len() + tail.len()) as u32;
        self.words.reserve(1 + payload as usize);
        self.words.push(op | (payload << 8));
        for &w in prefix {
            self.words.push(w);
        }
        for &f in floats {
            self.words.push(f.to_bits());
        }
        for &w in tail {
            self.words.push(w);
        }
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn push_small(&mut self, op: u32, n: u32, a: u32, b: u32, c: u32, d: u32, e: u32) {
        self.push_cmd(op, &[a, b, c, d, e][..n as usize], &[], &[]);
    }

    fn push_cmd_u32(&mut self, op: u32, prefix: &[u32], tail: &[u32]) {
        self.push_cmd(op, prefix, &[], tail);
    }

    fn push_cmd_f32(&mut self, op: u32, prefix: &[u32], floats: &[f32]) {
        self.push_cmd(op, prefix, floats, &[]);
    }

    /// Appends a [`Command::SetUniformVec4`] directly without building the large
    /// `Command` enum on the stack.
    #[inline(always)]
    pub(crate) fn push_vec4(&mut self, u: Uniform, v: [f32; 4]) {
        self.push_vec4_raw(u as u32, v[0], v[1], v[2], v[3]);
    }

    #[inline(never)]
    fn push_vec4_raw(&mut self, u: u32, x: f32, y: f32, z: f32, w: f32) {
        self.push_small(5, 5, u, x.to_bits(), y.to_bits(), z.to_bits(), w.to_bits());
    }

    /// Appends a zeroed `[0.0; 4]` [`Command::SetUniformVec4`] directly.
    #[inline(never)]
    pub(crate) fn push_vec4_zero(&mut self, u: Uniform) {
        self.push_vec4_raw(u as u32, 0.0, 0.0, 0.0, 0.0);
    }

    /// Appends a slice of `(slot, vec4)` pairs directly.
    #[inline(never)]
    pub(crate) fn push_vec4s(&mut self, slots: &[Uniform], vals: &[[f32; 4]]) {
        let n = slots.len().min(vals.len());
        for i in 0..n {
            let v = vals[i];
            self.push_vec4_raw(slots[i] as u32, v[0], v[1], v[2], v[3]);
        }
    }

    /// Appends a [`Command::SetUniformF32`] directly without building `Command`.
    #[inline(never)]
    pub(crate) fn push_f32(&mut self, u: Uniform, f: f32) {
        self.push_op2(6, u as u32, f.to_bits());
    }

    /// Appends a [`Command::SetUniformMat4`] directly without building `Command`.
    #[inline(never)]
    pub(crate) fn push_mat4(&mut self, u: Uniform, m: &[f32; 16]) {
        self.push_cmd_f32(4, &[u as u32], m);
    }

    /// Appends a [`Command::SetUniformMat4`] directly from an `f64` matrix
    /// without staging a `Command` enum on the stack.
    #[inline(never)]
    pub(crate) fn push_mat4_f64(&mut self, u: Uniform, m: &[f64; 16]) {
        let mut f = [0.0f32; 16];
        for (dst, &src) in f.iter_mut().zip(m) {
            *dst = src as f32;
        }
        self.push_mat4(u, &f);
    }

    /// Appends a 0-word-payload command `(op)` directly without building `Command`.
    #[inline(never)]
    pub(crate) fn push_op0(&mut self, op: u32) {
        self.words.push(op);
    }

    /// Appends a 1-word-payload command `(op, a)` directly without building `Command`.
    #[inline(never)]
    pub(crate) fn push_op1(&mut self, op: u32, a: u32) {
        self.push_small(op, 1, a, 0, 0, 0, 0);
    }

    /// Appends a [`Command::BeginSegment`] command directly.
    pub fn push_begin_segment(&mut self, id: u32, hash: u64) {
        self.push_op3(43, id, hash as u32, (hash >> 32) as u32);
    }

    /// Appends a [`Command::EndSegment`] command directly.
    pub fn push_end_segment(&mut self) {
        self.push_op0(44);
    }

    /// Appends a [`Command::ReplaySegment`] command directly.
    pub fn push_replay_segment(&mut self, id: u32, hash: u64) {
        self.push_op3(45, id, hash as u32, (hash >> 32) as u32);
    }

    /// Appends a [`Command::CullSegment`] command directly.
    pub fn push_cull_segment(&mut self, id: u32, planes: &[[f32; 4]; 6]) {
        self.push_cmd_f32(46, &[id], planes.as_flattened());
    }

    /// Appends a [`Command::DrawBounds`] command directly.
    #[inline(never)]
    pub fn push_draw_bounds(&mut self, min: [f32; 3], max: [f32; 3]) {
        self.push_cmd_f32(47, &[], &[min[0], min[1], min[2], max[0], max[1], max[2]]);
    }

    /// Appends a [`Command::BuildCausticMap`] command directly.
    #[cfg(feature = "caustics")]
    #[inline(never)]
    pub fn push_build_caustic_map(
        &mut self,
        target: u32,
        resolution: u32,
        photons_per_texel: u32,
        seed: u32,
        revision: u64,
        frame_mat: &[f32; 16],
    ) {
        self.push_cmd_f32(
            48,
            &[
                target,
                resolution,
                photons_per_texel,
                seed,
                revision as u32,
                (revision >> 32) as u32,
            ],
            frame_mat,
        );
    }

    /// Appends a [`Command::BindCausticMap`] command directly.
    #[cfg(feature = "caustics")]
    #[inline(never)]
    pub fn push_bind_caustic_map(&mut self, target: u32, slot: u32) {
        self.push_op2(49, target, slot);
    }

    /// Appends pre-encoded command words (excluding any header) directly.
    #[cfg(feature = "gpu-driven")]
    #[inline(never)]
    pub(crate) fn extend_from_words(&mut self, slice: &[u32]) {
        self.words.extend_from_slice(slice);
    }

    /// Appends a 2-word-payload command `(op, a, b)` directly without building `Command`.
    #[inline(never)]
    pub(crate) fn push_op2(&mut self, op: u32, a: u32, b: u32) {
        self.push_small(op, 2, a, b, 0, 0, 0);
    }

    /// Appends a 3-word-payload command `(op, a, b, c)` directly without building `Command`.
    #[inline(never)]
    pub(crate) fn push_op3(&mut self, op: u32, a: u32, b: u32, c: u32) {
        self.push_small(op, 3, a, b, c, 0, 0);
    }

    /// Appends a 4-word-payload command `(op, a, b, c, d)` directly without building `Command`.
    #[inline(never)]
    pub(crate) fn push_op4(&mut self, op: u32, a: u32, b: u32, c: u32, d: u32) {
        self.push_small(op, 4, a, b, c, d, 0);
    }

    /// Appends `SetDepth(test, write)` followed by `SetBlend(blend)`.
    #[inline(never)]
    pub(crate) fn set_pass_state(&mut self, depth_test: u32, depth_write: u32, blend: Blend) {
        self.push_op2(11, depth_test, depth_write);
        self.push_op1(10, blend as u32);
    }

    /// Appends `BindMesh(mesh)` followed by `DrawIndexed { count, first: 0 }`.
    #[inline(never)]
    pub(crate) fn bind_and_draw(&mut self, mesh: u32, count: u32) {
        self.push_op1(7, mesh);
        self.push_op2(8, count, 0);
    }

    fn push_upload_2d_f32(&mut self, op: u32, width: u32, height: u32, texels: &[f32]) {
        self.push_cmd_f32(op, &[width, height], texels);
    }

    fn push_upload_2d_u32(&mut self, op: u32, width: u32, height: u32, texels: &[u32]) {
        self.push_cmd_u32(op, &[width, height], texels);
    }

    /// Appends a [`Command::UploadReflectionProbes`] command directly from a
    /// float slice without intermediate allocation.
    pub fn push_upload_reflection_probes(&mut self, width: u32, height: u32, texels: &[f32]) {
        self.push_upload_2d_f32(40, width, height, texels);
    }

    /// Appends a [`Command::UploadTexture`] command directly from an RGBA8 byte
    /// slice without cloning into a `Vec`.
    #[inline(never)]
    pub fn push_upload_texture(
        &mut self,
        id: u32,
        width: u32,
        height: u32,
        srgb: bool,
        pixels: &[u8],
    ) {
        let w = &mut self.words;
        let header = w.len();
        w.push(0);
        write_upload_texture_payload(w, id, width, height, srgb, pixels);
        let payload = (w.len() - header - 1) as u32;
        w[header] = 41 | (payload << 8);
    }

    /// Appends a [`Command::SetBonePalette`] command (opcode `42`) directly
    /// from a slice of column-major `4×4` matrices without intermediate allocation.
    #[inline(never)]
    pub fn push_bone_palette(&mut self, matrices: &[[f32; 16]]) {
        if !matrices.is_empty() {
            self.push_cmd_f32(42, &[], matrices.as_flattened());
        }
    }

    /// Appends an `UploadBakedAtlas` command directly from a texel slice.
    pub fn push_upload_baked_atlas(
        &mut self,
        width: u32,
        height: u32,
        layers: u32,
        texels: &[f32],
    ) {
        self.push_cmd_f32(38, &[width, height, layers], texels);
    }

    /// Appends an UploadProbes command straight from a texel slice, without
    /// building a `Vec` first.
    pub fn push_upload_probes(&mut self, width: u32, height: u32, texels: &[f32]) {
        self.push_upload_2d_f32(24, width, height, texels);
    }

    /// Appends a DrawInstanced command directly.
    pub fn push_draw_instanced(&mut self, count: u32, offsets: &[[f32; 3]]) {
        self.push_cmd_f32(9, &[count], offsets.as_flattened());
    }

    /// Appends a [`Command::DrawInstancedTransforms`] command directly from a
    /// slice without intermediate allocation.
    pub fn push_draw_instanced_transforms(
        &mut self,
        count: u32,
        transforms: &[[f32; INSTANCE_TRANSFORM_STRIDE]],
    ) {
        self.push_cmd_f32(30, &[count], transforms.as_flattened());
    }

    /// Appends a [`Command::UploadTerrain`] command directly from packed RGBA8
    /// words without cloning into a `Vec`.
    pub fn push_upload_terrain(&mut self, width: u32, height: u32, texels: &[u32]) {
        self.push_upload_2d_u32(31, width, height, texels);
    }

    /// Appends a [`Command::UploadGrass`] command directly from packed RGBA8
    /// words without cloning into a `Vec`.
    pub fn push_upload_grass(&mut self, width: u32, height: u32, texels: &[u32]) {
        self.push_upload_2d_u32(32, width, height, texels);
    }

    /// Appends a [`Command::UploadSkyIbl`] command directly from a float slice.
    pub fn push_upload_sky_ibl(&mut self, width: u32, height: u32, texels: &[f32]) {
        self.push_upload_2d_f32(33, width, height, texels);
    }

    /// Appends a [`Command::UploadLightLut`] command directly from a float slice.
    pub fn push_upload_light_lut(&mut self, width: u32, height: u32, texels: &[f32]) {
        self.push_upload_2d_f32(34, width, height, texels);
    }

    fn push_upload_volume_3d(&mut self, op: u32, size: u32, texels: &[u32]) {
        self.push_cmd_u32(op, &[size], texels);
    }

    /// Appends a [`Command::UploadGradingLut`] command directly from packed
    /// RGBA8 words without cloning into a `Vec`.
    pub fn push_upload_grading_lut(&mut self, size: u32, texels: &[u32]) {
        self.push_upload_volume_3d(35, size, texels);
    }

    /// Appends a [`Command::UploadCloudDetail`] command directly from packed
    /// RGBA8 words without cloning into a `Vec`.
    pub fn push_upload_cloud_detail(&mut self, size: u32, texels: &[u32]) {
        self.push_upload_volume_3d(39, size, texels);
    }

    /// Appends a SetLights command directly from an iterator of packed
    /// lights, without building a `Vec` first (no per-frame allocation).
    pub fn push_lights(&mut self, lights: impl Iterator<Item = [f32; LIGHT_STRIDE]>) {
        let w = &mut self.words;
        let header = w.len();
        w.push(0);
        for l in lights {
            push_f32_bits(w, &l);
        }
        let payload = (w.len() - header - 1) as u32;
        w[header] = 13 | (payload << 8);
    }

    /// Appends a SetLights command directly from a packed slice without
    /// iterator monomorphization.
    pub(crate) fn push_lights_slice(&mut self, lights: &[[f32; LIGHT_STRIDE]]) {
        self.push_cmd_f32(13, &[], lights.as_flattened());
    }

    /// Appends a [`Command::SetLightSpectra`] command directly from a packed
    /// 8-band-per-light slice.
    #[cfg(feature = "spectral-shading")]
    pub(crate) fn push_light_spectra_slice(&mut self, spectra: &[[f32; LIGHT_SPECTRAL_STRIDE]]) {
        self.push_cmd_f32(51, &[], spectra.as_flattened());
    }

    /// Appends an UpdateMesh command straight from a vertex slice, without
    /// copying it into a `Vec` first.
    pub fn push_update_mesh(&mut self, mesh: u32, vertices: &[f32]) {
        self.push_cmd_f32(21, &[mesh], vertices);
    }

    /// Appends a [`Command::ReplaceMesh`] command straight from vertex and
    /// index slices, without copying them into intermediate `Vec`s first.
    pub fn push_replace_mesh(&mut self, mesh: u32, vertices: &[f32], indices: &[u32]) {
        self.push_cmd(50, &[mesh, vertices.len() as u32], vertices, indices);
    }

    /// Appends `SetUniformMat4(Uniform::Model, …)`, `BindMesh(mesh)`, and
    /// `DrawIndexed { count, first: 0 }` directly for hot shadow-caster loops.
    #[inline(never)]
    pub(crate) fn push_depth_draw(&mut self, model: &[f64; 16], mesh: u32, count: u32) {
        self.push_mat4_f64(Uniform::Model, model);
        self.bind_and_draw(mesh, count);
    }

    /// The capacity of the underlying buffer.
    pub fn capacity(&self) -> usize {
        self.words.capacity()
    }
}

#[inline(never)]
fn push_f32_bits(w: &mut Vec<u32>, vals: &[f32]) {
    w.extend(vals.iter().map(|f| f.to_bits()));
}

fn write_upload_texture_payload(
    w: &mut Vec<u32>,
    id: u32,
    width: u32,
    height: u32,
    srgb: bool,
    pixels: &[u8],
) {
    w.extend([id, width, height, u32::from(srgb)]);
    for rgba in pixels.chunks_exact(4) {
        w.push(u32::from_le_bytes([rgba[0], rgba[1], rgba[2], rgba[3]]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each header packs the opcode in the low byte and the payload word count above it.
    #[test]
    fn headers_pack_opcode_and_length() {
        let mut b = CommandBuffer::new();
        b.push(&Command::Viewport(3, 4));
        b.push(&Command::SetDepth {
            test: true,
            write: false,
        });
        assert_eq!(&b.words()[2..], &[2 | (2 << 8), 3, 4, 11 | (2 << 8), 1, 0]);
    }

    /// The screen is not a target with an id: binding it writes the
    /// reserved word `0xFFFF_FFFF`, and that decodes back to `None`.
    #[test]
    fn binding_the_screen_uses_the_reserved_word() {
        let mut b = CommandBuffer::new();
        b.push(&Command::BindTarget(None));
        b.push(&Command::BindTarget(Some(3)));
        assert_eq!(&b.words()[2..], &[16 | (1 << 8), SCREEN, 16 | (1 << 8), 3]);
        assert_eq!(
            CommandBuffer::decode(b.words()),
            Ok(alloc::vec![
                Command::BindTarget(None),
                Command::BindTarget(Some(3))
            ])
        );
    }

    /// Only the post-process programs are full-screen passes; the
    /// mesh programs are not.
    #[test]
    fn fullscreen_programs_are_the_post_passes() {
        assert!(Program::Tonemap.is_fullscreen());
        assert!(Program::BloomDown.is_fullscreen() && Program::BloomUp.is_fullscreen());
        assert!(
            Program::Clouds.is_fullscreen()
                && Program::CloudApply.is_fullscreen()
                && Program::CloudShadow.is_fullscreen()
                && Program::Dof.is_fullscreen()
                && Program::MotionBlur.is_fullscreen()
        );
        assert!(
            !Program::Pbr.is_fullscreen()
                && !Program::Lit.is_fullscreen()
                && !Program::Grass.is_fullscreen()
                && !Program::Velocity.is_fullscreen()
        );
    }

    /// f32 payloads are stored as their bit patterns.
    #[test]
    fn floats_are_stored_as_bits() {
        let mut b = CommandBuffer::new();
        b.push(&Command::SetUniformF32(Uniform::Emissive, 1.5));
        assert_eq!(&b.words()[2..], &[6 | (2 << 8), 6, 1.5f32.to_bits()]);
    }

    /// clear drops every command but keeps the header, and Default equals
    /// new. Uniform::COUNT is one past the last slot (`u_spectralHi`, 129).
    #[test]
    fn clear_keeps_only_the_header() {
        let mut b = CommandBuffer::default();
        b.push(&Command::BindMesh(1));
        b.clear();
        assert_eq!(b, CommandBuffer::new());
        assert_eq!(Uniform::COUNT, Uniform::SpectralHi as u32 + 1);
        assert_eq!(Uniform::SpectralHi as u32, Uniform::SpectralLo as u32 + 1);
        assert_eq!(Uniform::SpectralLo as u32, Uniform::WearTint as u32 + 1);
        assert_eq!(Uniform::WearTint as u32, Uniform::WearBare as u32 + 1);
        assert_eq!(Uniform::WearBare as u32, Uniform::CausticMap as u32 + 1);
        assert_eq!(Uniform::CausticMap as u32, Uniform::AirTemporal as u32 + 1);
        assert_eq!(Uniform::AirTemporal as u32, Uniform::AirFroxel as u32 + 1);
        assert_eq!(Uniform::AirFroxel as u32, Uniform::CameraGlare as u32 + 1);
        assert_eq!(Uniform::CameraGlare as u32, Uniform::LodFade as u32 + 1);
        assert_eq!(Uniform::LodFade as u32, Uniform::Foliage as u32 + 1);
        assert_eq!(Uniform::Foliage as u32, Uniform::GlassRain as u32 + 1);
        assert_eq!(
            Uniform::WeatherSurface as u32,
            Uniform::ReflProbeMax3 as u32 + 1
        );
        assert_eq!(
            Uniform::SurfaceDetail as u32,
            Uniform::CloudCoverage as u32 + 1
        );
        assert_eq!(
            Uniform::ReflProbeParams as u32,
            Uniform::SurfaceDetail as u32 + 1
        );
        assert_eq!(
            Uniform::ShadowCascadeDir as u32,
            Uniform::ShadowCascadeTexels as u32 + 1
        );
        assert_eq!(
            Uniform::ShadowCascadeTexels as u32,
            Uniform::ShadowCascadeSplits as u32 + 1
        );
        assert_eq!(
            Uniform::ShadowCascadeSplits as u32,
            Uniform::ShadowCascadeMat2 as u32 + 1
        );
        assert_eq!(
            Uniform::ShadowCascadeMat2 as u32,
            Uniform::ShadowCascadeMat1 as u32 + 1
        );
        assert_eq!(
            Uniform::ShadowCascadeMat1 as u32,
            Uniform::ShadowFrame as u32 + 1
        );
        assert_eq!(Uniform::ShadowFrame as u32, Uniform::Triplanar as u32 + 1);
        assert_eq!(Uniform::Triplanar as u32, Uniform::CameraGrade as u32 + 1);
        assert_eq!(Uniform::CameraGrade as u32, Uniform::CameraLens as u32 + 1);
        assert_eq!(Uniform::CameraLens as u32, Uniform::CameraMotion as u32 + 1);
        assert_eq!(Uniform::CameraMotion as u32, Uniform::CameraDof as u32 + 1);
        assert_eq!(Uniform::CameraDof as u32, Uniform::ContactShadow as u32 + 1);
        assert_eq!(
            Uniform::ContactShadow as u32,
            Uniform::LightLutParams as u32 + 1
        );
        assert_eq!(
            Uniform::LightLutParams as u32,
            Uniform::SkyIblParams as u32 + 1
        );
        assert_eq!(Uniform::SkyIblParams as u32, Uniform::SkySh6 as u32 + 1);
        assert_eq!(Uniform::SkySh0 as u32, Uniform::OceanWater as u32 + 1);
        assert_eq!(Uniform::OceanWater as u32, Uniform::OceanScale as u32 + 1);
        assert_eq!(Uniform::OceanScale as u32, Uniform::OceanCascade as u32 + 1);
        assert_eq!(Uniform::OceanCascade as u32, Uniform::Snow as u32 + 1);
        assert_eq!(Uniform::Snow as u32, Uniform::GrassParams as u32 + 1);
        assert_eq!(Uniform::GrassParams as u32, Uniform::GrassBounds as u32 + 1);
        assert_eq!(
            Uniform::GrassBounds as u32,
            Uniform::TransmissionDiffuse as u32 + 1
        );
        assert_eq!(
            Uniform::TransmissionDiffuse as u32,
            Uniform::Impostor as u32 + 1
        );
        assert_eq!(Uniform::TerrainRing as u32, Uniform::CloudShadow as u32 + 1);
        assert_eq!(Uniform::CloudShadow as u32, Uniform::CloudSky as u32 + 1);
        assert_eq!(Uniform::CloudLayer as u32, Uniform::Parallax as u32 + 1);
        assert_eq!(Uniform::Parallax as u32, Uniform::Subsurface as u32 + 1);
        assert_eq!(Uniform::Subsurface as u32, Uniform::Film as u32 + 1);
        assert_eq!(Uniform::Film as u32, Uniform::Sheen as u32 + 1);
        assert_eq!(Uniform::Volume as u32, Uniform::Gi as u32 + 1);
        assert_eq!(Uniform::Coat as u32, Uniform::Volume as u32 + 1);
        assert_eq!(Uniform::Sheen as u32, Uniform::Coat as u32 + 1);
        assert_eq!(Uniform::ProbeOrigin as u32, Uniform::Vision as u32 + 1);
        assert_eq!(Uniform::Vision as u32, Uniform::AirVolume1Max as u32 + 1);
        assert_eq!(Uniform::Reproject as u32, Uniform::ShadowLight as u32 + 1);
        assert_eq!(Uniform::InvViewProj as u32, Uniform::Reproject as u32 + 1);
    }

    /// Shadow slot `s` has its own matrix and parameter uniforms, numbered
    /// in a row so the shader can index them as arrays; slots past the last
    /// clamp to it rather than naming a uniform that does not exist.
    #[test]
    fn shadow_uniforms_are_numbered_by_slot() {
        assert_eq!(Uniform::shadow_mat(0) as u32, 14);
        assert_eq!(Uniform::shadow_mat(3) as u32, 17);
        assert_eq!(Uniform::shadow_params(0) as u32, 18);
        assert_eq!(Uniform::shadow_params(3) as u32, 21);
        assert_eq!(Uniform::shadow_mat(9), Uniform::ShadowMat3);
        assert_eq!(Uniform::shadow_params(9), Uniform::ShadowParams3);
    }

    /// Both forms of DrawInstanced encode identically.
    #[test]
    fn push_draw_instanced_matches_enum() {
        let offsets = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]];
        let mut b1 = CommandBuffer::new();
        b1.push_draw_instanced(12, &offsets);

        let mut b2 = CommandBuffer::new();
        b2.push(&Command::DrawInstanced {
            count: 12,
            offsets: offsets.to_vec(),
        });

        assert_eq!(b1.words(), b2.words());
    }

    /// `push_lights` streams lights straight into the buffer so a frame
    /// allocates nothing, but the words it writes must be exactly those of
    /// an ordinary `SetLights` command, including for zero lights.
    #[test]
    fn push_lights_matches_set_lights() {
        let lights = [[1.0; LIGHT_STRIDE], [2.0; LIGHT_STRIDE]];
        for n in 0..=lights.len() {
            let mut streamed = CommandBuffer::new();
            streamed.push_lights(lights[..n].iter().copied());
            let mut built = CommandBuffer::new();
            built.push(&Command::SetLights(lights[..n].to_vec()));
            assert_eq!(streamed.words(), built.words(), "{n} lights");
        }
    }

    /// `push_upload_probes` sends the probe atlas straight from the probes'
    /// own texel slice, but writes exactly the words of an `UploadProbes`
    /// command: opcode 24, the size, then every float as its bits.
    #[test]
    fn push_upload_probes_matches_enum() {
        let texels = [0.5, 1.0, 2.0, 1.0, 0.25, 0.0, 0.0, 1.0];
        let mut streamed = CommandBuffer::new();
        streamed.push_upload_probes(2, 1, &texels);
        let mut built = CommandBuffer::new();
        built.push(&Command::UploadProbes {
            width: 2,
            height: 1,
            texels: texels.to_vec(),
        });
        assert_eq!(streamed.words(), built.words());
        assert_eq!(streamed.words()[2], 24 | (10 << 8));
    }

    /// `push_upload_terrain` streams the packed RGBA8 terrain clipmap atlas
    /// without cloning, writing the exact words of `Command::UploadTerrain`
    /// (opcode 31).
    #[test]
    fn push_upload_terrain_matches_enum() {
        let texels = [0x80_80_12_34u32, 0x7f_81_56_78u32, 0x80_80_ab_cdu32];
        let mut streamed = CommandBuffer::new();
        streamed.push_upload_terrain(3, 1, &texels);
        let mut built = CommandBuffer::new();
        built.push(&Command::UploadTerrain {
            width: 3,
            height: 1,
            texels: texels.to_vec(),
        });
        assert_eq!(streamed.words(), built.words());
        assert_eq!(streamed.words()[2], 31 | (5 << 8));
    }

    /// `push_upload_grass` streams the packed RGBA8 grass bend field without
    /// cloning, writing the exact words of `Command::UploadGrass` (opcode 32).
    #[test]
    fn push_upload_grass_matches_enum() {
        let texels = [0xff_00_80_80u32, 0xff_40_90_80u32, 0xff_80_a0_70u32];
        let mut streamed = CommandBuffer::new();
        streamed.push_upload_grass(3, 1, &texels);
        let mut built = CommandBuffer::new();
        built.push(&Command::UploadGrass {
            width: 3,
            height: 1,
            texels: texels.to_vec(),
        });
        assert_eq!(streamed.words(), built.words());
        assert_eq!(streamed.words()[2], 32 | (5 << 8));
    }

    /// `push_upload_sky_ibl` and `push_upload_light_lut` stream float slices
    /// without cloning, writing the exact words of `Command::UploadSkyIbl`
    /// (opcode 33) and `Command::UploadLightLut` (opcode 34).
    #[test]
    fn push_upload_sky_ibl_and_light_lut_match_enum() {
        let texels = [0.25f32, 0.5, 1.0, 1.0, 0.1, 0.2, 0.3, 1.0];
        let mut s_ibl = CommandBuffer::new();
        s_ibl.push_upload_sky_ibl(2, 1, &texels);
        let mut b_ibl = CommandBuffer::new();
        b_ibl.push(&Command::UploadSkyIbl {
            width: 2,
            height: 1,
            texels: texels.to_vec(),
        });
        assert_eq!(s_ibl.words(), b_ibl.words());
        assert_eq!(s_ibl.words()[2], 33 | (10 << 8));

        let mut s_lut = CommandBuffer::new();
        s_lut.push_upload_light_lut(2, 1, &texels);
        let mut b_lut = CommandBuffer::new();
        b_lut.push(&Command::UploadLightLut {
            width: 2,
            height: 1,
            texels: texels.to_vec(),
        });
        assert_eq!(s_lut.words(), b_lut.words());
        assert_eq!(s_lut.words()[2], 34 | (10 << 8));
    }

    /// `push_upload_grading_lut` streams the packed RGBA8 3D colour-grading LUT
    /// without cloning, writing the exact words of `Command::UploadGradingLut`
    /// (opcode 35).
    #[test]
    fn push_upload_grading_lut_matches_enum() {
        let texels = [1u32, 2, 3, 4, 5, 6, 7, 8];
        let mut streamed = CommandBuffer::new();
        streamed.push_upload_grading_lut(2, &texels);
        let mut built = CommandBuffer::new();
        built.push(&Command::UploadGradingLut {
            size: 2,
            texels: texels.to_vec(),
        });
        assert_eq!(streamed.words(), built.words());
        assert_eq!(streamed.words()[2], 35 | (9 << 8));
    }

    /// `push_upload_cloud_detail` streams the packed RGBA8 3D cloud detail +
    /// curl volume without cloning, writing the exact words of
    /// `Command::UploadCloudDetail` (opcode 39).
    #[test]
    fn push_upload_cloud_detail_matches_enum() {
        let texels = [0x8080_8011u32, 2, 3, 4, 5, 6, 7, 8];
        let mut streamed = CommandBuffer::new();
        streamed.push_upload_cloud_detail(2, &texels);
        let mut built = CommandBuffer::new();
        built.push(&Command::UploadCloudDetail {
            size: 2,
            texels: texels.to_vec(),
        });
        assert_eq!(streamed.words(), built.words());
        assert_eq!(streamed.words()[2], 39 | (9 << 8));
    }

    /// `push_depth_draw` writes the exact words of `SetUniformMat4(Model)`,
    /// `BindMesh`, and `DrawIndexed { count, first: 0 }`.
    #[test]
    fn push_depth_draw_matches_enum_sequence() {
        let model = [
            1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0,
        ];
        let mut fast = CommandBuffer::new();
        fast.push_depth_draw(&model, 5, 36);
        let mut slow = CommandBuffer::new();
        slow.push(&Command::SetUniformMat4(
            Uniform::Model,
            model.map(|v| v as f32),
        ));
        slow.push(&Command::BindMesh(5));
        slow.push(&Command::DrawIndexed {
            count: 36,
            first: 0,
        });
        assert_eq!(fast.words(), slow.words());
    }

    /// Ambient occlusion and reflections are drawn over the whole screen,
    /// like the bloom and tone-map passes.
    #[test]
    fn gi_programs_are_fullscreen() {
        assert!(Program::Gtao.is_fullscreen() && Program::Ssr.is_fullscreen());
    }

    /// `push_upload_reflection_probes` streams float slices without cloning,
    /// matching `Command::UploadReflectionProbes` (opcode 40) and round-tripping
    /// alongside all `Uniform::ReflProbe*` slots (`103..=115`).
    #[test]
    fn push_upload_reflection_probes_and_uniforms_round_trip() {
        let texels = [1.0f32, 2.0, 3.0, 1.0, 4.0, 5.0, 6.0, 1.0];
        let mut streamed = CommandBuffer::new();
        streamed.push_upload_reflection_probes(2, 1, &texels);
        let mut built = CommandBuffer::new();
        built.push(&Command::UploadReflectionProbes {
            width: 2,
            height: 1,
            texels: texels.to_vec(),
        });
        assert_eq!(streamed.words(), built.words());
        assert_eq!(streamed.words()[2], 40 | (10 << 8));

        let mut ubuf = CommandBuffer::new();
        ubuf.push(&Command::SetUniformVec4(
            Uniform::ReflProbeParams,
            [2.0, 5.0, 64.0, 68.0],
        ));
        for (i, slot) in Uniform::REFL_PROBE_POS.iter().enumerate() {
            ubuf.push(&Command::SetUniformVec4(*slot, [i as f32, 1.0, 0.0, 0.6]));
        }
        for (i, slot) in Uniform::REFL_PROBE_MIN.iter().enumerate() {
            ubuf.push(&Command::SetUniformVec4(
                *slot,
                [-2.0, 0.0, -(i as f32), 1.0],
            ));
        }
        for (i, slot) in Uniform::REFL_PROBE_MAX.iter().enumerate() {
            ubuf.push(&Command::SetUniformVec4(*slot, [2.0, 3.0, i as f32, 0.0]));
        }
        ubuf.push_upload_reflection_probes(2, 1, &texels);
        let decoded = CommandBuffer::decode(ubuf.words()).expect("decode reflection probe stream");
        assert_eq!(decoded.len(), 14);
        assert!(matches!(
            decoded.last(),
            Some(Command::UploadReflectionProbes {
                width: 2,
                height: 1,
                ..
            })
        ));
    }

    /// `push_upload_texture` matches `Command::UploadTexture` (opcode 41) word
    /// for word using little-endian RGBA8 word packing via
    /// `write_upload_texture_payload`, for both sRGB and linear textures.
    #[test]
    fn push_upload_texture_matches_enum_and_packs_le_words() {
        let pixels = [0x11u8, 0x22, 0x33, 0x44, 0xaa, 0xbb, 0xcc, 0xdd];
        for (id, srgb, srgb_word) in [(0u32, true, 1u32), (7u32, false, 0u32)] {
            let mut streamed = CommandBuffer::new();
            streamed.push_upload_texture(id, 2, 1, srgb, &pixels);
            let mut built = CommandBuffer::new();
            built.push(&Command::UploadTexture {
                id,
                width: 2,
                height: 1,
                srgb,
                pixels: pixels.to_vec(),
            });
            assert_eq!(streamed.words(), built.words());
            assert_eq!(
                &streamed.words()[2..],
                &[41 | (6 << 8), id, 2, 1, srgb_word, 0x4433_2211, 0xddcc_bbaa,]
            );
        }

        let mut raw = Vec::new();
        write_upload_texture_payload(&mut raw, 3, 1, 1, true, &[1, 2, 3, 4]);
        assert_eq!(raw, alloc::vec![3, 1, 1, 1, 0x0403_0201]);
    }

    /// `UploadTexture` (opcode 41) and `BindTextures` (opcode 14) round-trip
    /// together in a single command stream for albedo, roughness, and normal
    /// slots.
    #[test]
    fn upload_texture_and_bind_textures_round_trip() {
        let mut buf = CommandBuffer::new();
        buf.push_upload_texture(0, 1, 1, true, &[200, 150, 100, 255]);
        buf.push_upload_texture(1, 1, 1, false, &[0, 192, 0, 255]);
        buf.push_upload_texture(2, 1, 1, false, &[128, 128, 255, 255]);
        buf.push(&Command::BindTextures([0, 1, 2]));

        let decoded = CommandBuffer::decode(buf.words()).expect("decode texture command stream");
        assert_eq!(
            decoded,
            alloc::vec![
                Command::UploadTexture {
                    id: 0,
                    width: 1,
                    height: 1,
                    srgb: true,
                    pixels: alloc::vec![200, 150, 100, 255],
                },
                Command::UploadTexture {
                    id: 1,
                    width: 1,
                    height: 1,
                    srgb: false,
                    pixels: alloc::vec![0, 192, 0, 255],
                },
                Command::UploadTexture {
                    id: 2,
                    width: 1,
                    height: 1,
                    srgb: false,
                    pixels: alloc::vec![128, 128, 255, 255],
                },
                Command::BindTextures([0, 1, 2]),
            ]
        );
    }
}
