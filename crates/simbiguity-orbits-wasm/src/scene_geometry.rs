//! Static geometry builders, starfield projection, and preset n-body system
//! construction for [`crate::scene::OrbitsView`].

use std::vec;
use std::vec::Vec;

use core::f64::consts::{PI, TAU};

use simbiguity_math::{float::sin_cos, Mat4, Vec3};
use simbiguity_orbits::{
    elements_to_state, Body, Elements, Integrator, OrbitsError, System, GM_SUN, JPL_J2000_PLANETS,
};
use simbiguity_render::{Instances, Material, Mesh, MeshId, NodeId, Scene};
use simbiguity_sky::bright_stars;

use crate::presets::{ecliptic_m_to_scene, PresetKind, ScaleMode};

/// Obliquity of the ecliptic at J2000.0 (radians, 23.4392911°).
const OBLIQUITY_J2000: f64 = 23.439_291_1 * PI / 180.0;

pub(crate) fn build_preset_system(
    preset: PresetKind,
    seed: u64,
) -> Result<(System, Vec<usize>), OrbitsError> {
    match preset {
        PresetKind::Resonance => {
            let mut sys = System::outer_solar_system_with_pluto_j2000();
            sys.set_integrator(Integrator::WisdomHolman);
            Ok((sys, vec![4, 5, 6, 7, 8]))
        }
        PresetKind::Trojans => {
            let mut sys = System::with_seed(Integrator::Yoshida4, seed);
            sys.add_body(GM_SUN, Vec3::ZERO, Vec3::ZERO)?;
            let indices = vec![0, 1, 2, 3, 4, 5];
            for &idx in &indices {
                let rec = &JPL_J2000_PLANETS[idx];
                let el = rec.elements_j2000();
                let (pos, vel) = simbiguity_orbits::elements_to_state(&el, GM_SUN + rec.gm)?;
                sys.add_body(rec.gm, pos, vel)?;
            }
            sys.shift_to_barycentre();
            Ok((sys, indices))
        }
        PresetKind::Kozai => {
            let sys =
                System::planet_in_binary_kozai(65.0_f64.to_radians(), Integrator::WisdomHolman)?;
            Ok((sys, Vec::new()))
        }
        PresetKind::Inner | PresetKind::Hohmann | PresetKind::Showdown => {
            let mut sys = System::with_seed(Integrator::Yoshida4, seed);
            let base = System::solar_system_j2000();
            for &Body { gm, pos, vel } in base.bodies() {
                sys.add_body(gm, pos, vel)?;
            }
            Ok((sys, vec![0, 1, 2, 3, 4, 5, 6, 7]))
        }
    }
}

pub(crate) fn set_node_sphere(scene: &mut Scene, node: NodeId, pos: Vec3, radius: f64) {
    if let Some(n) = scene.nodes.get_mut(node.0) {
        n.transform = Mat4::translation(pos) * Mat4::scale(Vec3::new(radius, radius, radius));
    }
}

pub(crate) fn orbit_trail_color(planet_idx: usize) -> [f32; 3] {
    match planet_idx {
        0 => [0.76, 0.72, 0.68], // Mercury
        1 => [0.92, 0.78, 0.45], // Venus
        2 => [0.28, 0.66, 0.98], // Earth
        3 => [0.92, 0.42, 0.26], // Mars
        4 => [0.92, 0.68, 0.42], // Jupiter
        5 => [0.92, 0.84, 0.56], // Saturn
        6 => [0.46, 0.84, 0.90], // Uranus
        7 => [0.28, 0.52, 0.98], // Neptune
        _ => [0.88, 0.62, 0.96], // Pluto
    }
}

/// Projects the 518 bright stars from `simbiguity_sky::bright_stars()` onto a
/// distant celestial sphere grouped by spectral B−V colour class.
pub(crate) fn add_bright_star_background(scene: &mut Scene, star_mesh: MeshId) {
    let Ok(stars) = bright_stars() else {
        return;
    };
    let (se, ce) = sin_cos(OBLIQUITY_J2000);
    let r_sky = 180.0;

    let mut blue_white = Vec::new();
    let mut solar_white = Vec::new();
    let mut warm_orange = Vec::new();

    for star in stars {
        let ra = star.j2000.right_ascension.to_radians();
        let dec = star.j2000.declination.to_radians();
        let (sra, cra) = sin_cos(ra);
        let (sdec, cdec) = sin_cos(dec);
        let x_eq = cdec * cra;
        let y_eq = cdec * sra;
        let z_eq = sdec;
        let x_ecl = x_eq;
        let y_ecl = y_eq * ce + z_eq * se;
        let z_ecl = -y_eq * se + z_eq * ce;
        let pos = Vec3::new(x_ecl * r_sky, z_ecl * r_sky, -y_ecl * r_sky);

        let bv = star.b_minus_v.unwrap_or(0.4);
        if bv < 0.15 {
            blue_white.push(pos);
        } else if bv < 0.85 {
            solar_white.push(pos);
        } else {
            warm_orange.push(pos);
        }
    }

    for (offsets, color, scale) in [
        (blue_white, [0.76, 0.88, 1.0], 0.36),
        (solar_white, [1.0, 0.98, 0.92], 0.30),
        (warm_orange, [1.0, 0.78, 0.56], 0.34),
    ] {
        if !offsets.is_empty() {
            scene.instances.push(Instances {
                mesh: star_mesh,
                material: Material::emissive(color, 0.5, 2.2),
                scale,
                offsets,
            });
        }
    }
}

/// Builds a flat double-sided annulus in the XZ plane for Saturn's rings and
/// the true-scale "You are here" beacon.
pub(crate) fn build_annulus_mesh(r_inner: f64, r_outer: f64, segments: u32) -> Mesh {
    let segs = segments.max(12) as usize;
    let mut vertices = Vec::with_capacity((segs + 1) * 4 * 6);
    let mut indices = Vec::with_capacity(segs * 12);

    for side in [1.0_f32, -1.0_f32] {
        let base = (vertices.len() / 6) as u32;
        for i in 0..=segs {
            let a = (i as f64 / segs as f64) * TAU;
            let (sa, ca) = sin_cos(a);
            let xi = (r_inner * ca) as f32;
            let zi = (r_inner * sa) as f32;
            let xo = (r_outer * ca) as f32;
            let zo = (r_outer * sa) as f32;
            vertices.extend_from_slice(&[xi, 0.0, zi, 0.0, side, 0.0]);
            vertices.extend_from_slice(&[xo, 0.0, zo, 0.0, side, 0.0]);
        }
        for i in 0..segs {
            let k = base + (i as u32) * 2;
            if side > 0.0 {
                indices.extend_from_slice(&[k, k + 2, k + 1, k + 1, k + 2, k + 3]);
            } else {
                indices.extend_from_slice(&[k, k + 1, k + 2, k + 1, k + 3, k + 2]);
            }
        }
    }

    Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    }
}

/// Samples a closed Keplerian orbit into a 3D tube mesh in scene coordinates.
pub(crate) fn build_orbit_tube_mesh(
    el: &Elements,
    gm: f64,
    scale_mode: ScaleMode,
    tube_radius: f64,
    samples: usize,
) -> Mesh {
    let n = samples.max(12);
    let mut pts = Vec::with_capacity(n + 1);
    for k in 0..=n {
        let mut e_k = *el;
        e_k.mean_anomaly = (k as f64 / n as f64) * TAU;
        if let Ok((pos_m, _)) = elements_to_state(&e_k, gm) {
            pts.push(ecliptic_m_to_scene(pos_m, scale_mode));
        }
    }
    Mesh::tube(&pts, tube_radius, 6)
}

/// Builds a double-sided translucent triangle fan from the Sun (`0, 0, 0`) to
/// a sampled orbital arc (for Mercury's equal-area Kepler 2nd-law wedges).
pub(crate) fn build_wedge_fan(arc: &[Vec3]) -> Mesh {
    if arc.len() < 2 {
        return Mesh::default();
    }
    let mut vertices = Vec::with_capacity((arc.len() + 1) * 2 * 6);
    let mut indices = Vec::with_capacity((arc.len() - 1) * 6);

    for side in [1.0_f32, -1.0_f32] {
        let base = (vertices.len() / 6) as u32;
        vertices.extend_from_slice(&[0.0, 0.0, 0.0, 0.0, side, 0.0]);
        for p in arc {
            vertices.extend_from_slice(&[p.x as f32, p.y as f32, p.z as f32, 0.0, side, 0.0]);
        }
        for i in 0..(arc.len() - 1) {
            let a = base;
            let b = base + 1 + i as u32;
            let c = base + 2 + i as u32;
            if side > 0.0 {
                indices.extend_from_slice(&[a, b, c]);
            } else {
                indices.extend_from_slice(&[a, c, b]);
            }
        }
    }

    Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    }
}
