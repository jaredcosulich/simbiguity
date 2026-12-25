//! Reference mesh path tracer, pluggable BSDF seam, MIS integrator, and
//! progressive photo renderer.
//!
//! Built alongside [`crate::pathtrace`]'s box-only [`crate::probes::GiScene`]
//! tracer so every physically based material (Lambert, Cook-Torrance GGX, and
//! later layered/metal/glass/subsurface lobes) can be verified numerically
//! against the same [`crate::Scene`] the live WebGL2 renderer draws.

pub mod bsdf;
mod build;
pub mod caustic_frame;
pub mod caustic_map;
pub mod gpu_pack;
mod gpu_pack_refit;
mod gpu_pack_shading;
mod hero;
pub mod integrator;
mod intersect;
pub mod live_gpu;
#[cfg(feature = "trace-outdoor")]
mod outdoor;
#[cfg(feature = "trace-outdoor")]
mod outdoor_ocean;
#[cfg(feature = "trace-outdoor")]
mod outdoor_surfaces;
pub mod photo;
pub mod photo_mode;
mod refit;
pub mod scene;
pub mod sphere_light;
pub(crate) mod subsurface;
pub(crate) mod vndf;
#[cfg(feature = "trace-wear")]
mod wear;

pub use bsdf::{
    ggx_vndf_aniso_pdf, ggx_vndf_pdf, sample_dielectric, sample_ggx_vndf, sample_ggx_vndf_aniso,
    smith_g1, smith_g1_aniso, Bsdf, BsdfSample,
};
pub use caustic_map::{
    caustic_texture_slot, find_sun_direction, format_caustics_hud, CausticConfig, CausticFrame,
    CausticMap, CausticPowerStats, CausticTextureSlot, CAUSTIC_ACCUM_SCALE, CAUSTIC_MAX_INTERFACES,
    DISPERSION_WAVELENGTHS_NM,
};
pub use gpu_pack::{
    pack_camera_uniform_f32, pack_scene_camera_f32, pack_trace_scene, pack_trace_scene_only,
    pack_trace_scene_refit, pack_trace_scene_refit_dirty, FRESNEL_LUT_SAMPLES,
    GPU_CAMERA_UNIFORM_FLOATS, IES_SAMPLES, WGPT_HEADER_BYTES, WGPT_MAGIC, WGPT_REFIT_MAGIC,
    WGPT_VERSION, WGRF_FLAG_SPARSE,
};
pub use integrator::{
    balance_heuristic, power_heuristic, trace_radiance, trace_radiance_with, wavelength_rgb,
    DirectStrategy,
};
pub use live_gpu::LiveGpuScene;
pub use photo::{pixel_seed, PhotoRenderer, PHOTO_MAX_BOUNCES, PHOTO_TILE_SIZE};
pub use photo_mode::{
    doubling_noise_estimate, PhotoModeError, PhotoPhase, PhotoStillGate, PHOTO_LUMA_FLOOR,
    PHOTO_MAX_SPP, PHOTO_NOISE_BLOCK, PHOTO_NOISE_TARGET, PHOTO_SETTLE_FRAMES,
};
pub use scene::{SpectralMode, SphereLight, TraceHit, TraceMaterial, TraceScene, TraceTriangle};

#[cfg(test)]
mod caustic_map_tests;
#[cfg(test)]
mod tests;
