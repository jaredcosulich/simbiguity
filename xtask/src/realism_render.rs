//! Native live renderer and deterministic hash-cached reference path tracer
//! re-exported from [`simbiguity_reference`].

#[cfg(test)]
pub use simbiguity_reference::scene_cache_hash;
pub use simbiguity_reference::{render_live, render_reference_cached, render_reference_with_seed};
