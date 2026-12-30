//! Triangle-mesh scene representation and spherical area lights for the
//! reference path tracer.
//!
//! [`TraceScene::from_scene`] builds world-space triangles, a shared
//! [`simbiguity_geometry::Bvh`], per-triangle materials, and lights directly
//! from the [`crate::scene::Scene`] the live WebGL2 renderer draws.

#[cfg(not(target_arch = "wasm32"))]
use alloc::boxed::Box;
use alloc::vec::Vec;

#[cfg(not(target_arch = "wasm32"))]
use simbiguity_colour::Spectrum;
use simbiguity_geometry::{Aabb, Bvh};
use simbiguity_math::Vec3;

use crate::photometry::IesProfile;
use crate::scene::{LightSource, Scene, Texture, TextureId};
use crate::trace::bsdf::Bsdf;
#[cfg(feature = "trace-outdoor")]
pub(super) use crate::trace::build::append_node_triangles;
use crate::trace::sphere_light::collect_scene_lights;
pub use crate::trace::sphere_light::SphereLight;

/// Per-included-node flat `u32` record stride packed inside [`TraceScene::refit_data`]:
/// `[scene_node_idx, mesh_id, tri_start, tri_count, mesh_vertex_len, mesh_index_len,
///   transform_hash_lo, transform_hash_hi, mesh_hash_lo, mesh_hash_hi, is_dynamic]`.
pub(super) const NODE_RANGE_STRIDE: usize = 11;

/// One world-space triangle in a [`TraceScene`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TraceTriangle {
    /// World-space vertex positions.
    pub p: [Vec3; 3],
    /// World-space vertex shading normals (unit length).
    pub n: [Vec3; 3],
    /// Flat geometric normal from counter-clockwise winding (unit length).
    pub face_normal: Vec3,
    /// Index into [`TraceScene::materials`].
    pub material: usize,
}

/// Spectral transport mode for a [`TraceScene`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpectralMode {
    /// Legacy linear-sRGB three-channel path tracing (bit-identical to pre-spectral renders).
    #[default]
    Rgb,
    /// Hero-wavelength spectral path tracing (Wilkie et al. 2014): each path
    /// carries three wavelengths `[λ₀, λ₁, λ₂]` across 380–780 nm and converts
    /// through the CIE 1931 2° standard observer before linear sRGB accumulation.
    Hero,
}

/// Surface BSDF and self-emission stored in a [`TraceScene`].
#[derive(Debug, Clone, PartialEq)]
pub struct TraceMaterial {
    /// Scattering model.
    pub bsdf: Bsdf,
    /// Self-emitted radiance per RGB channel, nits (`cd/m²`).
    pub emission: [f64; 3],
    /// Optional measured reflectance (or pure-emitter radiance) spectrum on the
    /// 81-sample 380–780 nm grid. Sampled directly in [`SpectralMode::Hero`]
    /// instead of uplifting RGB values.
    #[cfg(not(target_arch = "wasm32"))]
    pub measured: Option<Box<Spectrum>>,
}

/// Where a ray hits a triangle in a [`TraceScene`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TraceHit {
    /// Distance along the ray, metres.
    pub distance: f64,
    /// World-space hit point.
    pub point: Vec3,
    /// Interpolated shading normal (unit length, flipped to face the ray).
    pub normal: Vec3,
    /// Flat geometric normal (unit length, flipped to face the ray).
    pub geo_normal: Vec3,
    /// `true` when the ray struck the outside (counter-clockwise front) of the
    /// triangle, `false` when exiting from inside a closed solid.
    pub front_face: bool,
    /// Orthonormal world-space tangent at the hit point (for anisotropy).
    pub tangent: Vec3,
    /// Orthonormal world-space bitangent at the hit point (for anisotropy).
    pub bitangent: Vec3,
    /// Hit triangle index.
    pub triangle: usize,
    /// Material index in [`TraceScene::materials`].
    pub material: usize,
}

/// Triangle-mesh scene accelerated by a shared [`Bvh`] for path tracing.
#[derive(Debug, Clone)]
pub struct TraceScene {
    /// World-space triangles.
    pub triangles: Vec<TraceTriangle>,
    /// Per-triangle vertex tangents and bitangent signs (`empty` if none).
    pub(super) tangents: Vec<([Vec3; 3], f64)>,
    /// Per-triangle packed barycentric alpha mask (`0` = opaque).
    pub(super) alpha_masks: Vec<u32>,
    pub(super) bvh: Bvh,
    /// Surface materials indexed by [`TraceTriangle::material`].
    pub materials: Vec<TraceMaterial>,
    /// Per-material shadow-casting flag (mirrors `shadow_pass::casts_shadow`:
    /// emissive luminaire housings such as glowing bulbs and translucent drum
    /// shades do not occlude direct shadow rays).
    pub(super) casts_shadow: Vec<bool>,
    /// Per-material alpha cutout threshold (`0.0` = opaque; `> 0.0` = alpha-tested
    /// foliage or octahedral impostor silhouette).
    pub(super) alpha_cutoffs: Vec<f32>,
    /// Per-material thin-surface diffuse transmission fraction (`0..=1`).
    pub(super) transmission_diffuse: Vec<f32>,
    /// Analytic lights evaluated by next-event estimation.
    pub lights: Vec<LightSource>,
    /// Photometric IES profiles referenced by [`LightSource::Area::ies`].
    pub ies_profiles: Vec<IesProfile>,
    /// Cached average candela (`total_lumens() / 4π`) per `ies_profiles` entry.
    pub(crate) ies_avg_cd: Vec<f64>,
    /// Originating [`TextureId`] raw indices parallel to [`Self::projector_textures`].
    pub(crate) projector_texture_ids: Vec<u32>,
    /// Projected-image textures referenced by [`LightSource::Projector::image`],
    /// parallel to [`Self::projector_texture_ids`]. Empty when no projector is active.
    pub(crate) projector_textures: Vec<Texture>,
    /// Spherical area lights evaluated by MIS (light + BSDF sampling).
    pub area_lights: Vec<SphereLight>,
    /// Uniform sky radiance (nits) returned when a ray misses everything.
    pub sky: [f64; 3],
    /// Directional outdoor sky IBL sampled on sky misses when present.
    #[cfg(feature = "trace-outdoor")]
    pub(crate) sky_ibl: Option<crate::ibl::SkyIbl>,
    /// Camera exposure value EV₁₀₀.
    pub ev100: f64,
    /// Cached 32×32 GGX directional-albedo LUT when any material uses
    /// multiple-scattering energy compensation.
    pub ess_lut: Option<Texture>,
    /// Optional light-space sun caustic transmittance-ratio map used by
    /// next-event estimation (`direct_analytic_inner`) for directional suns.
    pub caustic_map: Option<crate::trace::caustic_map::CausticMap>,
    /// Per-triangle world AABBs (original triangle order) for partial BVH refit.
    pub(super) boxes: Vec<Aabb>,
    /// Single packed buffer storing all static-topology refit tables:
    /// `[bvh_parents (N), node_stamps (N), tri_to_leaf (T), tri_to_slot (T), node_ranges (R * 11)]`.
    pub(super) refit_data: Vec<u32>,
    /// Start index of `node_ranges` inside `refit_data` (`2 * N + 2 * T`).
    pub(super) refit_ranges_off: usize,
    /// Monotonic stamp counter for `node_stamps` inside `refit_data`.
    pub(super) stamp_gen: u32,
    /// BVH node indices modified during the most recent incremental refit.
    pub(super) last_dirty_bvh_nodes: Vec<u32>,
    /// GPU leaf-ordered triangle slots modified during the most recent refit.
    pub(super) last_dirty_tri_slots: Vec<u32>,
    /// Spectral transport mode (`Rgb` by default; photo-mode packs use `Hero`).
    pub spectral: SpectralMode,
    /// Optional fixed wavelength in nanometres (for monochrome teaching probes
    /// and Snell's law tests: every channel traces at this λ with no hero draw).
    pub fixed_wavelength_nm: Option<f64>,
    /// Optional per-light measured radiance spectra (parallel to [`Self::lights`],
    /// sampled directly in [`SpectralMode::Hero`] when present).
    #[cfg(not(target_arch = "wasm32"))]
    pub light_spectra: Vec<Option<Spectrum>>,
    /// Maps wear-derived material indices `(derived_idx, base_idx)` back to
    /// their originating base node material index.
    #[cfg(feature = "trace-wear")]
    pub(super) worn_material_base: Vec<(usize, usize)>,
}

impl TraceScene {
    /// An empty scene with black sky and no lights.
    pub fn empty() -> TraceScene {
        Self::from_parts(Vec::new(), Vec::new(), Vec::new(), Vec::new(), [0.0; 3])
    }

    /// Read-only access to the shared triangle [`Bvh`].
    pub fn bvh(&self) -> &Bvh {
        &self.bvh
    }

    /// Looks up a projected-image texture stored on this trace scene by [`TextureId`].
    pub fn projector_texture(&self, id: TextureId) -> Option<&Texture> {
        let idx = self
            .projector_texture_ids
            .iter()
            .position(|&tid| tid == id.0)?;
        self.projector_textures.get(idx)
    }

    /// Per-material shadow-casting flags (indexed by [`TraceTriangle::material`]).
    pub fn casts_shadow(&self) -> &[bool] {
        &self.casts_shadow
    }

    /// Per-material alpha cutout threshold (`0.0` = opaque; `> 0.0` = alpha-tested
    /// foliage or impostor silhouette), indexed by [`TraceTriangle::material`].
    pub fn alpha_cutoffs(&self) -> &[f32] {
        &self.alpha_cutoffs
    }

    /// Per-material thin-surface diffuse transmission fraction (`0..=1`),
    /// indexed by [`TraceTriangle::material`].
    pub fn transmission_diffuse(&self) -> &[f32] {
        &self.transmission_diffuse
    }

    /// Per-triangle packed barycentric alpha masks (`0` = opaque).
    pub fn alpha_masks(&self) -> &[u32] {
        &self.alpha_masks
    }

    /// Per-triangle vertex tangents and bitangent signs (`empty` if none).
    pub fn tangents(&self) -> &[([Vec3; 3], f64)] {
        &self.tangents
    }

    /// Maps a wear-derived material index back to its originating node's base
    /// material index, or returns `material_idx` unchanged for base materials.
    pub fn base_material_index(&self, material_idx: usize) -> usize {
        #[cfg(feature = "trace-wear")]
        for &(derived, base) in &self.worn_material_base {
            if derived == material_idx {
                return base;
            }
        }
        material_idx
    }

    /// BVH node indices updated by the most recent [`Self::refit_from_scene`]
    /// call (empty when only lights changed or before any refit).
    pub fn last_dirty_bvh_nodes(&self) -> &[u32] {
        &self.last_dirty_bvh_nodes
    }

    /// Leaf-ordered GPU triangle slots (`bvh.order()` indices) updated by the
    /// most recent [`Self::refit_from_scene`] call.
    pub fn last_dirty_tri_slots(&self) -> &[u32] {
        &self.last_dirty_tri_slots
    }

    /// Serializes this scene and its existing [`Bvh`] into the deterministic
    /// 16-byte-aligned `WGPT` binary buffer consumed by the WebGPU path tracer.
    pub fn pack_gpu_scene(&self) -> Vec<u8> {
        crate::trace::gpu_pack::pack_trace_scene_only(self)
    }

    /// Updates world-space lights, spherical area lights, IES profiles, sky
    /// radiance, and camera exposure from `scene` without touching geometry
    /// or BVH topology.
    #[inline(never)]
    pub fn update_lights_from_scene(&mut self, scene: &Scene) {
        let (lights, area_lights, _promoted) = collect_scene_lights(scene);
        self.sync_scene_lighting(scene, lights, area_lights, true);
    }

    /// Fits and traces a CPU light-space sun caustic map for this `TraceScene`
    /// and attaches it to [`Self::caustic_map`]. Returns `true` if a sun light
    /// and at least one dielectric triangle were present.
    #[inline(never)]
    pub fn build_caustic_map(
        &mut self,
        resolution: u32,
        photons_per_texel: u32,
        seed: u64,
    ) -> bool {
        let Some(sun_dir) = crate::trace::caustic_map::find_sun_direction(&self.lights) else {
            self.caustic_map = None;
            return false;
        };
        let Some(frame) =
            crate::trace::caustic_map::CausticFrame::fit_trace(self, sun_dir, resolution)
        else {
            self.caustic_map = None;
            return false;
        };
        self.caustic_map = Some(crate::trace::caustic_map::CausticMap::trace_cpu(
            self,
            &frame,
            photons_per_texel,
            seed,
        ));
        true
    }
}
