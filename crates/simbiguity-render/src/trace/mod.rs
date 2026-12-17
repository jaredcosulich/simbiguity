//! Reference mesh path tracer, pluggable BSDF seam, MIS integrator, and
//! progressive photo renderer.
//!
//! Built alongside [`crate::pathtrace`]'s box-only [`crate::probes::GiScene`]
//! tracer so every physically based material (Lambert, Cook-Torrance GGX, and
//! later layered/metal/glass/subsurface lobes) can be verified numerically
//! against the same [`crate::Scene`] the live WebGL2 renderer draws.

pub mod bsdf;
pub mod gpu_pack;
mod gpu_pack_shading;
pub mod integrator;
#[cfg(feature = "trace-outdoor")]
mod outdoor;
#[cfg(feature = "trace-outdoor")]
mod outdoor_surfaces;
pub mod photo;
pub mod scene;
pub mod sphere_light;
pub(crate) mod subsurface;
pub(crate) mod vndf;

pub use bsdf::{
    ggx_vndf_aniso_pdf, ggx_vndf_pdf, sample_dielectric, sample_ggx_vndf, sample_ggx_vndf_aniso,
    smith_g1, smith_g1_aniso, Bsdf, BsdfSample,
};
pub use gpu_pack::{
    pack_camera_uniform_f32, pack_scene_camera_f32, pack_trace_scene, pack_trace_scene_only,
    FRESNEL_LUT_SAMPLES, GPU_CAMERA_UNIFORM_FLOATS, IES_SAMPLES, WGPT_HEADER_BYTES, WGPT_MAGIC,
    WGPT_VERSION,
};
pub use integrator::{
    balance_heuristic, power_heuristic, trace_radiance, trace_radiance_with, wavelength_rgb,
    DirectStrategy,
};
pub use photo::{pixel_seed, PhotoRenderer, PHOTO_MAX_BOUNCES, PHOTO_TILE_SIZE};
pub use scene::{SphereLight, TraceHit, TraceMaterial, TraceScene, TraceTriangle};

#[cfg(test)]
mod tests;
