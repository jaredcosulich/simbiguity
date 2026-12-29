//! Shared night-sky dome builder: three magnitude tiers of instanced star
//! points and a phase-shaded Moon disc with a real terminator oriented toward
//! the Sun.
//!
//! Because `simbiguity-render` sits in the presentation layer and never imports
//! an engine crate, every function here takes plain numbers (unit directions,
//! apparent visual magnitudes, illuminated fraction, angular radius, RGB
//! colours). Bridges such as `simbiguity-render-wasm` (the Sun demo) and
//! `simbiguity-fireflies-wasm` (the firefly meadow) translate `simbiguity-sky`
//! ephemerides into these plain inputs and share one renderer implementation.

use alloc::vec::Vec;

use simbiguity_math::{Mat4, Vec3};

use crate::scene::{Instances, Material, MeshId, NodeId, Scene};
pub use crate::sky_dome_mesh::{
    bright_limb_tangent, build_disc_mesh, build_moon_phase_mesh, build_star_orb_mesh,
    horizontal_to_dir, limiting_magnitude_for_ev100, moon_basis, moon_transform,
    write_moon_phase_vertices, MAX_STAR_MAGNITUDE,
};

/// Default number of latitude segments along the Moon's bright limb and
/// terminator.
pub const DEFAULT_MOON_SEGMENTS: usize = 24;

/// One star to place on the sky dome, in plain numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StarPoint {
    /// Unit direction toward the star in the scene's world coordinates.
    pub direction: Vec3,
    /// Apparent visual magnitude (lower is brighter, e.g. Sirius ≈ −1.46).
    pub magnitude: f64,
    /// Linear RGB star colour.
    pub color: [f32; 3],
}

/// Visual styling for one star magnitude tier on a [`SkyDome`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StarTier {
    /// Maximum visual magnitude routed into this tier (exclusive for tiers 0
    /// and 1; inclusive ceiling for the faintest tier).
    pub max_magnitude: f64,
    /// Linear RGB base colour of the star points in this tier.
    pub color: [f32; 3],
    /// Post-exposure additive emissive strength for `Program::Instanced`.
    pub emissive: f32,
    /// World-space radius of each star orb on the dome, metres.
    pub radius: f64,
}

/// Plain-number description of the Moon on the sky dome.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoonDisc {
    /// Unit direction toward the Moon's centre in world coordinates.
    pub direction: Vec3,
    /// Tangent direction on the sky sphere pointing from the Moon's centre
    /// toward the bright limb (toward the Sun).
    pub bright_limb_dir: Vec3,
    /// Illuminated fraction of the lunar disc, `0.0..=1.0`.
    pub illuminated_fraction: f64,
    /// Apparent angular radius of the lunar disc, radians.
    pub angular_radius: f64,
    /// Linear RGB colour of the lit lunar surface.
    pub color: [f32; 3],
    /// Emissive strength (nits for `Shading::Pbr` under filmic exposure) of
    /// the lit lunar lune.
    pub emissive: f32,
    /// Linear RGB colour of the unlit (earthshine) lunar disc backing.
    pub dark_color: [f32; 3],
    /// Tiny positive emissive strength for the dark lunar disc backing (kept
    /// `> 0` so the disc never casts shadows).
    pub dark_emissive: f32,
}

/// Configuration for installing a [`SkyDome`] into a [`Scene`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkyDomeConfig {
    /// World-space centre of the sky dome (typically the room or meadow origin).
    pub origin: Vec3,
    /// Radius of the star dome, metres.
    pub radius: f64,
    /// Radial distance of the Moon disc from [`Self::origin`], metres
    /// (typically slightly inside [`Self::radius`] so the Moon occludes stars
    /// behind it cleanly).
    pub moon_radius: f64,
    /// Styling for the three star magnitude tiers, brightest first.
    pub star_tiers: [StarTier; 3],
    /// Number of segments along the Moon's bright limb and terminator.
    pub moon_segments: usize,
}

impl SkyDomeConfig {
    /// Default three-tier star styling for a dome of radius `radius` metres.
    pub fn default_star_tiers(radius: f64) -> [StarTier; 3] {
        let scale = radius / 95.0;
        [
            StarTier {
                max_magnitude: 1.5,
                color: [0.92, 0.96, 1.0],
                emissive: 2.4,
                radius: 0.34 * scale,
            },
            StarTier {
                max_magnitude: 2.8,
                color: [0.82, 0.88, 1.0],
                emissive: 1.15,
                radius: 0.24 * scale,
            },
            StarTier {
                max_magnitude: MAX_STAR_MAGNITUDE,
                color: [0.74, 0.82, 0.96],
                emissive: 0.55,
                radius: 0.17 * scale,
            },
        ]
    }
}

/// Scene handles for a shared night-sky dome installed via [`SkyDome::install`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkyDome {
    /// Indices into `scene.instances` for the three star magnitude tiers.
    pub star_bin_indices: [usize; 3],
    /// Node for the unlit/earthshine lunar disc backing.
    pub moon_dark_node: NodeId,
    /// Node for the phase-shaded lit lunar lune.
    pub moon_lit_node: NodeId,
    /// Dynamic mesh id of the lit lunar lune (updated in-place when phase changes).
    pub moon_lit_mesh: MeshId,
    /// Number of segments along the Moon's bright limb and terminator.
    pub moon_segments: usize,
    /// Dome centre in world space.
    pub origin: Vec3,
    /// Star dome radius, metres.
    pub radius: f64,
    /// Moon dome radius, metres.
    pub moon_radius: f64,
    /// Upper magnitude boundaries for tiers 0 and 1.
    pub tier_cutoffs: [f64; 2],
}

impl SkyDome {
    /// Installs three star-tier instance buckets and two Moon disc nodes (dark
    /// earthshine backing + dynamic lit phase lune) into `scene`.
    ///
    /// Both Moon nodes start hidden with `emissive == 0.0` so an unapplied
    /// scene contains no glowing sky-dome nodes.
    #[inline(never)]
    pub fn install(scene: &mut Scene, cfg: SkyDomeConfig) -> SkyDome {
        let orb_mesh = scene.add_mesh(build_star_orb_mesh(5, 8));
        let mut star_bin_indices = [0usize; 3];
        for (slot, tier) in star_bin_indices.iter_mut().zip(&cfg.star_tiers) {
            let mut mat = Material::unlit(tier.color);
            mat.emissive = tier.emissive.max(0.0);
            let idx = scene.instances.len();
            scene.instances.push(Instances {
                mesh: orb_mesh,
                material: mat,
                scale: tier.radius,
                offsets: Vec::new(),
            });
            *slot = idx;
        }

        let moon_segments = cfg.moon_segments.max(8);
        let dark_mesh = scene.add_mesh(build_moon_phase_mesh(1.0, moon_segments));
        let lit_mesh = scene.add_mesh(build_moon_phase_mesh(1.0, moon_segments));
        scene.dynamic_meshes.push(lit_mesh);

        // Start hidden with zero emissive so scenes inspected before `update`
        // (such as unlit room checks) see no unexpected glowing nodes.
        let hidden_mat = Material::pbr([0.0; 3], 1.0, 0.0);
        let moon_dark_node = scene.add_node(dark_mesh, Mat4::IDENTITY, hidden_mat);
        let moon_lit_node = scene.add_node(lit_mesh, Mat4::IDENTITY, hidden_mat);

        let dome = SkyDome {
            star_bin_indices,
            moon_dark_node,
            moon_lit_node,
            moon_lit_mesh: lit_mesh,
            moon_segments,
            origin: cfg.origin,
            radius: cfg.radius,
            moon_radius: cfg.moon_radius,
            tier_cutoffs: [
                cfg.star_tiers[0].max_magnitude,
                cfg.star_tiers[1].max_magnitude,
            ],
        };
        dome.hide_moon(scene);
        dome
    }

    fn hide_moon(&self, scene: &mut Scene) {
        for id in [self.moon_dark_node, self.moon_lit_node] {
            if let Some(n) = scene.nodes.get_mut(id.0) {
                n.visible = false;
                n.material.emissive = 0.0;
            }
        }
    }

    /// Clears all three star magnitude bins while leaving the Moon untouched.
    #[inline(never)]
    pub fn clear_stars(&self, scene: &mut Scene) {
        for idx in self.star_bin_indices {
            if let Some(inst) = scene.instances.get_mut(idx) {
                inst.offsets.clear();
            }
        }
    }

    /// Appends one star at `direction` with visual `magnitude` into its
    /// magnitude tier if `magnitude <= max_magnitude`.
    #[inline(never)]
    pub fn push_star(
        &self,
        scene: &mut Scene,
        direction: Vec3,
        magnitude: f64,
        max_magnitude: f64,
    ) {
        if !magnitude.is_finite() || magnitude > max_magnitude {
            return;
        }
        let Some(dir) = direction.normalize() else {
            return;
        };
        let idx = if magnitude < self.tier_cutoffs[0] {
            self.star_bin_indices[0]
        } else if magnitude < self.tier_cutoffs[1] {
            self.star_bin_indices[1]
        } else {
            self.star_bin_indices[2]
        };
        if let Some(inst) = scene.instances.get_mut(idx) {
            inst.offsets.push(self.origin + dir * self.radius);
        }
    }

    /// Updates or hides the phase-shaded Moon disc nodes on `scene`.
    #[inline(never)]
    pub fn update_moon(&self, scene: &mut Scene, moon: Option<&MoonDisc>) {
        let Some(m) = moon else {
            self.hide_moon(scene);
            return;
        };
        let Some(dir) = m.direction.normalize() else {
            return;
        };
        let ang_r = if m.angular_radius.is_finite() && m.angular_radius > 0.0 {
            m.angular_radius
        } else {
            0.01
        };
        let dark_dist = self.moon_radius;
        let lit_dist = self.moon_radius * 0.995;
        let (sa, ca) = simbiguity_math::float::sin_cos(ang_r);
        let tan_a = sa / ca.max(1e-6);
        let dark_r = dark_dist * tan_a;
        let lit_r = lit_dist * tan_a;

        if let Some(mesh) = scene.meshes.get_mut(self.moon_lit_mesh.0 as usize) {
            write_moon_phase_vertices(
                m.illuminated_fraction,
                self.moon_segments,
                &mut mesh.vertices,
            );
            #[cfg(feature = "shadow-cache")]
            scene.bump_mesh_version(self.moon_lit_mesh);
        }

        let (u, v, w) = moon_basis(dir, m.bright_limb_dir);
        let lit_visible = m.illuminated_fraction > 1e-4 && m.emissive > 0.0;
        let dark_em = m.dark_emissive.max(1e-7);
        let lit_em = if lit_visible { m.emissive } else { 0.0 };
        for (id, dist, radius, color, em, vis) in [
            (
                self.moon_dark_node,
                dark_dist,
                dark_r,
                m.dark_color,
                dark_em,
                true,
            ),
            (
                self.moon_lit_node,
                lit_dist,
                lit_r,
                m.color,
                lit_em,
                lit_visible,
            ),
        ] {
            if let Some(n) = scene.nodes.get_mut(id.0) {
                n.transform = crate::sky_dome_mesh::basis_transform(
                    u,
                    v,
                    w,
                    self.origin + dir * dist,
                    radius,
                );
                n.material.color = color;
                n.material.emissive = em;
                n.visible = vis;
            }
        }
    }

    /// Clears every star instance and hides the Moon (for daylight frames).
    #[inline(never)]
    pub fn clear(&self, scene: &mut Scene) {
        self.clear_stars(scene);
        self.hide_moon(scene);
    }

    /// Populates the star tiers (dropping stars dimmer than `max_magnitude`)
    /// and updates the phase-shaded Moon disc when `moon` is `Some`.
    #[inline(never)]
    pub fn update(
        &self,
        scene: &mut Scene,
        stars: &[StarPoint],
        max_magnitude: f64,
        moon: Option<&MoonDisc>,
    ) {
        self.clear_stars(scene);
        for s in stars {
            self.push_star(scene, s.direction, s.magnitude, max_magnitude);
        }
        self.update_moon(scene, moon);
    }

    /// Total star instances currently populated across all three magnitude tiers.
    pub fn star_instance_count(&self, scene: &Scene) -> usize {
        self.star_bin_indices
            .iter()
            .filter_map(|&i| scene.instances.get(i))
            .map(|inst| inst.offsets.len())
            .sum()
    }

    /// `true` when the Moon disc is currently visible on the dome.
    pub fn moon_visible(&self, scene: &Scene) -> bool {
        scene
            .nodes
            .get(self.moon_dark_node.0)
            .is_some_and(|n| n.visible)
    }

    /// World-space centre of the drawn Moon disc when visible.
    pub fn moon_world_center(&self, scene: &Scene) -> Option<Vec3> {
        let node = scene.nodes.get(self.moon_lit_node.0)?;
        if !node.visible {
            return None;
        }
        Some(node.transform.transform_point(Vec3::ZERO))
    }

    /// Unit world-space direction of the drawn Moon disc's bright limb (`+X`
    /// column of its transform) when visible.
    pub fn moon_bright_limb_world_dir(&self, scene: &Scene) -> Option<Vec3> {
        let node = scene.nodes.get(self.moon_lit_node.0)?;
        if !node.visible {
            return None;
        }
        let m = node.transform.m;
        Vec3::new(m[0], m[1], m[2]).normalize()
    }

    /// World-space centroid of the lit lunar lune's vertices, relative to the
    /// disc centre, normalized. For any partial phase (`0 < k < 1`), this
    /// vector points directly toward the bright limb (the Sun).
    pub fn lit_lune_offset_dir(&self, scene: &Scene) -> Option<Vec3> {
        let node = scene.nodes.get(self.moon_lit_node.0)?;
        if !node.visible {
            return None;
        }
        let mesh = scene.meshes.get(self.moon_lit_mesh.0 as usize)?;
        let n = mesh.vertex_count();
        if n == 0 {
            return None;
        }
        let mut sum = Vec3::ZERO;
        for i in 0..n {
            sum += node.transform.transform_point(mesh.position(i));
        }
        let centroid = sum * (1.0 / (n as f64));
        let center = node.transform.transform_point(Vec3::ZERO);
        (centroid - center).normalize()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dome(scene: &mut Scene) -> SkyDome {
        SkyDome::install(
            scene,
            SkyDomeConfig {
                origin: Vec3::new(0.0, 1.4, 0.0),
                radius: 80.0,
                moon_radius: 78.0,
                star_tiers: SkyDomeConfig::default_star_tiers(80.0),
                moon_segments: DEFAULT_MOON_SEGMENTS,
            },
        )
    }

    /// Installing a `SkyDome` registers three star-tier instance buckets and
    /// two initially hidden zero-emissive Moon nodes with the lit lune tracked
    /// as a dynamic mesh.
    #[test]
    fn install_starts_hidden_with_three_star_bins_and_dynamic_lune() {
        let mut scene = Scene::new();
        let dome = test_dome(&mut scene);
        assert_eq!(dome.star_instance_count(&scene), 0);
        assert!(!dome.moon_visible(&scene));
        assert!(dome.moon_world_center(&scene).is_none());
        assert!(dome.moon_bright_limb_world_dir(&scene).is_none());
        assert!(dome.lit_lune_offset_dir(&scene).is_none());
        assert!(scene.dynamic_meshes.contains(&dome.moon_lit_mesh));
        assert_eq!(scene.nodes[dome.moon_dark_node.0].material.emissive, 0.0);
        assert_eq!(scene.nodes[dome.moon_lit_node.0].material.emissive, 0.0);
    }

    /// `SkyDome::update` routes stars into the three magnitude tiers, drops
    /// dimmer/NaN/zero-vector stars, places the crescent Moon with its actual
    /// lune centroid pointing toward `bright_limb_dir`, and `clear` empties all.
    #[test]
    fn update_bins_stars_orients_crescent_lune_and_clear_resets() {
        let mut scene = Scene::new();
        let dome = test_dome(&mut scene);
        let stars = [
            StarPoint {
                direction: Vec3::new(1.0, 0.2, 0.1),
                magnitude: 0.4,
                color: [1.0, 1.0, 1.0],
            },
            StarPoint {
                direction: Vec3::new(1.0, 0.3, -0.2),
                magnitude: 2.1,
                color: [0.9, 0.9, 1.0],
            },
            StarPoint {
                direction: Vec3::new(1.0, 0.1, 0.3),
                magnitude: 3.5,
                color: [0.8, 0.85, 1.0],
            },
            StarPoint {
                direction: Vec3::new(1.0, 0.5, 0.0),
                magnitude: 4.5,
                color: [0.8, 0.8, 0.8],
            },
            StarPoint {
                direction: Vec3::ZERO,
                magnitude: 0.0,
                color: [1.0, 1.0, 1.0],
            },
            StarPoint {
                direction: Vec3::X,
                magnitude: f64::NAN,
                color: [1.0, 1.0, 1.0],
            },
        ];

        let moon_dir = Vec3::new(0.9, 0.3, -0.2).normalize().unwrap();
        let sun_dir = Vec3::new(0.8, -0.4, 0.3).normalize().unwrap();
        let limb = bright_limb_tangent(moon_dir, sun_dir);
        let disc = MoonDisc {
            direction: moon_dir,
            bright_limb_dir: limb,
            illuminated_fraction: 0.12,
            angular_radius: 1.15f64.to_radians(),
            color: [1.0, 0.93, 0.84],
            emissive: 10.0,
            dark_color: [0.05, 0.06, 0.09],
            dark_emissive: 0.01,
        };

        dome.update(&mut scene, &stars, 3.8, Some(&disc));
        assert_eq!(dome.star_instance_count(&scene), 3);
        assert_eq!(scene.instances[dome.star_bin_indices[0]].offsets.len(), 1);
        assert_eq!(scene.instances[dome.star_bin_indices[1]].offsets.len(), 1);
        assert_eq!(scene.instances[dome.star_bin_indices[2]].offsets.len(), 1);
        assert!(dome.moon_visible(&scene));

        let center = dome.moon_world_center(&scene).unwrap();
        let placed_dir = (center - dome.origin).normalize().unwrap();
        assert!((placed_dir - moon_dir).length() < 1e-9);
        let world_limb = dome.moon_bright_limb_world_dir(&scene).unwrap();
        assert!((world_limb - limb).length() < 1e-9);
        let lune_offset = dome.lit_lune_offset_dir(&scene).unwrap();
        assert!((lune_offset - limb).length() < 1e-5);

        // Magnitude cutoff washes out faint tiers; None hides the Moon.
        dome.update(&mut scene, &stars, 1.6, None);
        assert_eq!(dome.star_instance_count(&scene), 1);
        assert!(!dome.moon_visible(&scene));

        // Clear removes all stars and keeps Moon hidden.
        dome.clear(&mut scene);
        assert_eq!(dome.star_instance_count(&scene), 0);
        assert!(!dome.moon_visible(&scene));

        // Direct incremental helpers (`clear_stars`, `push_star`, `update_moon`).
        dome.push_star(&mut scene, Vec3::new(1.0, 0.2, 0.0), 0.5, 4.0);
        dome.push_star(&mut scene, Vec3::new(1.0, 0.3, 0.1), 2.5, 4.0);
        assert_eq!(dome.star_instance_count(&scene), 2);
        dome.update_moon(&mut scene, Some(&disc));
        assert!(dome.moon_visible(&scene));
        dome.clear_stars(&mut scene);
        assert_eq!(dome.star_instance_count(&scene), 0);
        assert!(dome.moon_visible(&scene));
        dome.update_moon(&mut scene, None);
        assert!(!dome.moon_visible(&scene));
    }
}
