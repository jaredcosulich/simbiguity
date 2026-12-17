//! Exact `f64` Rust reference emitter for `shader-parity-ref shadow-cascades`
//! (`air.frag` and `motes.frag` 3-cascade sun shadow quadrant selection).

use std::fmt::Write as _;

use simbiguity_math::Vec3;
use simbiguity_render::camera::FirstPersonCamera;
use simbiguity_render::pick::Aabb;
use simbiguity_render::shadow::{
    sun_cascades_sized, Cascade, CascadeView, CASCADE_COUNT, DEFAULT_SHADOW_DISTANCE, FAR,
};

use crate::shader_parity_json::write_f64_slice;

/// Default packed 2×2 cascade atlas side length for `air.frag` / `motes.frag` parity.
pub const DEFAULT_CASCADE_ATLAS_SIZE: u32 = 128;

/// World-space probe point verified against Rust's cascade selection loop.
#[derive(Debug, Clone, PartialEq)]
pub struct CascadeProbe {
    /// World-space probe position `[x, y, z]`.
    pub point: Vec3,
    /// Cascade index (`0..CASCADE_COUNT`) selected by `shadow_cascades`.
    pub expected_cascade: usize,
    /// Receiver distance along the sun direction (`-point.dot(sun_dir)`).
    pub receiver_distance: f64,
}

/// Precomputed 3-cascade sun shadow setup derived directly from
/// `simbiguity_render::shadow_cascades::sun_cascades_sized`.
#[derive(Debug, Clone, PartialEq)]
pub struct ShadowCascadesRef {
    /// Packed 2×2 atlas side length, texels.
    pub atlas_size: u32,
    /// Individual quadrant side length (`atlas_size / 2`), texels.
    pub quadrant_size: u32,
    /// Unit sun direction vector.
    pub sun_dir: Vec3,
    /// Computed sun shadow cascades.
    pub cascades: [Cascade; CASCADE_COUNT],
    /// Verified probe points, one per cascade.
    pub probes: Vec<CascadeProbe>,
}

/// Parses CLI flags for `shader-parity-ref shadow-cascades`.
pub fn parse_shadow_cascades_args(args: &[String]) -> Result<u32, String> {
    let mut atlas_size = DEFAULT_CASCADE_ATLAS_SIZE;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--atlas-size" => {
                i += 1;
                let raw = args.get(i).ok_or("--atlas-size needs an integer >= 32")?;
                atlas_size = raw
                    .parse::<u32>()
                    .ok()
                    .filter(|&n| n >= 32 && n % 2 == 0)
                    .ok_or_else(|| format!("invalid --atlas-size `{raw}`"))?;
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }
    Ok(atlas_size)
}

/// Projected `(u, v)` coordinates of `world` inside `cascade`, in `[0, 1]^2`
/// when covered by that cascade's orthographic box.
pub(crate) fn cascade_uv(cascade: &Cascade, world: Vec3) -> (f64, f64) {
    let p = cascade.view_proj.transform_point(world);
    (p.x * 0.5 + 0.5, p.y * 0.5 + 0.5)
}

/// First cascade index (`0..CASCADE_COUNT`) whose orthographic projection maps
/// `world` into `[0, 1]^2`, matching the loop in `air.frag` and `motes.frag`.
pub fn select_cascade_for_point(cascades: &[Cascade; CASCADE_COUNT], world: Vec3) -> Option<usize> {
    for (ci, c) in cascades.iter().enumerate() {
        let (u, v) = cascade_uv(c, world);
        if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
            return Some(ci);
        }
    }
    None
}

/// Finds a world-space point along the camera forward ray (`-Z`, `y = 2.0`)
/// that selects `target` with maximum UV margin away from cascade borders
/// (both inside `target` and outside every earlier cascade `0..target`).
pub fn find_cascade_probe(cascades: &[Cascade; CASCADE_COUNT], target: usize) -> Vec3 {
    let z_min = cascades[0].split_near;
    let z_max = cascades[CASCADE_COUNT - 1].split_far;
    let steps = 800usize;
    let mut best_point = None;
    let mut best_margin = f64::NEG_INFINITY;
    for s in 0..=steps {
        let frac = s as f64 / steps as f64;
        let z = z_min + (z_max - z_min) * frac;
        let p = Vec3::new(0.0, 2.0, -z);
        if select_cascade_for_point(cascades, p) != Some(target) {
            continue;
        }
        let (u, v) = cascade_uv(&cascades[target], p);
        let inside_margin = u.min(1.0 - u).min(v.min(1.0 - v));
        let mut margin = inside_margin;
        for earlier in &cascades[..target] {
            let (eu, ev) = cascade_uv(earlier, p);
            let outside_u = (-eu).max(eu - 1.0);
            let outside_v = (-ev).max(ev - 1.0);
            margin = margin.min(outside_u.max(outside_v));
        }
        if margin > best_margin {
            best_margin = margin;
            best_point = Some(p);
        }
    }
    best_point
        .unwrap_or_else(|| panic!("no camera-ray probe found exclusively inside cascade {target}"))
}

/// Computes a 3-cascade sun shadow setup directly from
/// `simbiguity_render::shadow_cascades::sun_cascades_sized` and probe points
/// landing unambiguously in quadrants 0, 1, and 2.
pub fn compute_shadow_cascades_ref(atlas_size: u32) -> ShadowCascadesRef {
    let quadrant_size = (atlas_size / 2).max(16);
    let cam = FirstPersonCamera {
        position: Vec3::new(0.0, 2.0, 0.0),
        yaw: 0.0,
        pitch: 0.0,
        near: 0.1,
        far: 100.0,
        ..FirstPersonCamera::default()
    };
    let view = CascadeView::from_camera(&cam, 1.0);
    let casters = Aabb {
        min: Vec3::new(-60.0, -2.0, -60.0),
        max: Vec3::new(60.0, 20.0, 60.0),
    };
    let sun_dir = Vec3::new(0.0, 1.0, 0.0);
    let cascades = sun_cascades_sized(
        sun_dir,
        &view,
        &casters,
        DEFAULT_SHADOW_DISTANCE,
        quadrant_size,
    );

    // Pick one probe point along `-Z` with maximum margin inside each cascade
    // and outside all earlier cascades so GPU f32 agrees with Rust f64.
    let probes = (0..CASCADE_COUNT)
        .map(|k| {
            let point = find_cascade_probe(&cascades, k);
            let selected = select_cascade_for_point(&cascades, point)
                .expect("selected cascade probe must project inside its cascade");
            assert_eq!(
                selected, k,
                "probe for cascade {k} unexpectedly selected cascade {selected}"
            );
            CascadeProbe {
                point,
                expected_cascade: selected,
                receiver_distance: -point.dot(sun_dir),
            }
        })
        .collect();

    ShadowCascadesRef {
        atlas_size,
        quadrant_size,
        sun_dir,
        cascades,
        probes,
    }
}

/// Serializes a computed [`ShadowCascadesRef`] payload into compact JSON.
pub fn format_shadow_cascades_json(data: &ShadowCascadesRef) -> String {
    let mut out = String::with_capacity(4096);
    out.push('{');
    let _ = write!(
        out,
        "\"target\":\"shadow-cascades\",\"source\":\"crates/simbiguity-render/src/shadow_cascades.rs\",\"atlasSize\":{},\"quadrantSize\":{},\"far\":{},\"sunDir\":[{},{},{}],\"splits\":[{},{},{}],\"texels\":[{},{},{}],\"matrices\":[",
        data.atlas_size,
        data.quadrant_size,
        f64::from(FAR),
        data.sun_dir.x,
        data.sun_dir.y,
        data.sun_dir.z,
        data.cascades[0].split_far,
        data.cascades[1].split_far,
        data.cascades[2].split_far,
        data.cascades[0].texel,
        data.cascades[1].texel,
        data.cascades[2].texel,
    );
    for (i, c) in data.cascades.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_f64_slice(&mut out, &c.view_proj.m);
    }
    out.push_str("],\"probes\":[");
    for (i, probe) in data.probes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"point\":[{},{},{}],\"expectedCascade\":{},\"dr\":{}}}",
            probe.point.x,
            probe.point.y,
            probe.point.z,
            probe.expected_cascade,
            probe.receiver_distance
        );
    }
    out.push_str("]}");
    out
}

/// Computes a 3-cascade sun shadow setup directly from
/// `simbiguity_render::shadow_cascades::sun_cascades_sized` and probe points
/// landing unambiguously in quadrants 0, 1, and 2, serialized as JSON.
pub fn shadow_cascades_reference_json(atlas_size: u32) -> String {
    format_shadow_cascades_json(&compute_shadow_cascades_ref(atlas_size))
}
