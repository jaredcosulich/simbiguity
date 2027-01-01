//! 3D solar system showcase composing `simbiguity-orbits`, `simbiguity-sky`
//! (bright-star background), `simbiguity-texture`, and `simbiguity-render`.

use std::string::String;
use std::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_orbits::{
    areal_velocity, lagrange_points, period, BodyId, Integrator, System, TestParticleId, DAY,
    GM_SUN, JPL_J2000_PLANETS,
};
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, LightSource, Mesh, MeshId, NodeId, OrbitCamera, Scene,
};

use crate::presets::{body_visual_radius, ecliptic_m_to_scene, PresetKind, ScaleMode};
use crate::scene_geometry::{build_orbit_tube_mesh, build_wedge_fan, set_node_sphere};
use crate::textures::PlanetTextures;

/// Orbit trail sample count per planet.
const ORBIT_RING_SAMPLES: usize = 96;

/// Running 3D solar-system showcase scene.
pub struct OrbitsView {
    /// Active preset.
    pub preset: PresetKind,
    /// Active scale mode (`Orrery` or `TrueScale`).
    pub scale_mode: ScaleMode,
    /// Configured simulation rate (simulated days per real second).
    pub days_per_sec: f64,
    /// Primary n-body system.
    pub system: System,
    /// Mapping from `system.bodies()[i]` (for `i >= 1`) to planet index `0..9` (Mercury..Pluto).
    pub(crate) planet_indices: Vec<usize>,
    /// Initial total energy `E₀` for relative drift tracking.
    pub(crate) initial_energy: f64,
    /// Initial angular momentum magnitude `|L₀|`.
    pub(crate) initial_ang_mom: f64,
    /// Parallel systems for the `Showdown` preset (`Yoshida4`, `Leapfrog`, `Rk4`).
    pub(crate) showdown_leapfrog: Option<(System, f64)>,
    pub(crate) showdown_rk4: Option<(System, f64)>,
    pub(crate) showdown_series: Vec<(f64, f64, f64, f64)>,
    /// Resonance preset sampled history `(year, phi_deg)` and minimum Neptune–Pluto separation.
    pub(crate) resonance_series: Vec<(f64, f64)>,
    pub(crate) neptune_pluto_min_au: f64,
    /// Active Hohmann transfer metadata & spacecraft trail points (in ecliptic metres).
    pub(crate) hohmann_target_planet: usize,
    pub(crate) hohmann_launch_day: f64,
    pub(crate) hohmann_arrived: bool,
    pub(crate) hohmann_trail_m: Vec<Vec3>,
    /// Trojan preset particle group counts: first `trojan_l4_count` at L4, next `trojan_l5_count` at L5, rest at L1.
    pub(crate) trojan_l4_count: usize,
    pub(crate) trojan_l5_count: usize,
    pub(crate) trojan_l1_count: usize,
    /// Mercury equal-area wedge spread measured from the 12 wedges.
    pub(crate) equal_area_spread: f64,
    /// Kozai preset initial inclination (deg), initial conserved constant, peak `e`, and chart samples.
    pub(crate) kozai_init_incl_deg: f64,
    pub(crate) kozai_initial_constant: f64,
    pub(crate) kozai_observed_e_max: f64,
    pub(crate) kozai_series: Vec<(f64, f64, f64)>,
    /// 3D scene and camera.
    pub scene: Scene,
    /// Orbit camera.
    pub camera: OrbitCamera,
    /// Cached scene node / mesh handles.
    pub(crate) sun_node: NodeId,
    pub(crate) corona_node: NodeId,
    pub(crate) planet_nodes: Vec<NodeId>,
    pub(crate) saturn_ring_node: Option<NodeId>,
    pub(crate) orbit_trail_meshes: Vec<MeshId>,
    pub(crate) hohmann_trail_mesh: Option<MeshId>,
    pub(crate) hohmann_craft_node: Option<NodeId>,
    pub(crate) wedge_even_mesh: Option<MeshId>,
    pub(crate) wedge_odd_mesh: Option<MeshId>,
    pub(crate) lagrange_nodes: Vec<NodeId>,
    pub(crate) you_are_here_node: Option<NodeId>,
    /// Index in `scene.instances` for L4, L5, L1 Trojan particle swarms (when active).
    pub(crate) trojan_inst_indices: Option<(usize, usize, usize)>,
    /// Kozai preset companion star, planet, and orbit-trail handles.
    pub(crate) kozai_companion_node: Option<NodeId>,
    pub(crate) kozai_companion_trail_mesh: Option<MeshId>,
    pub(crate) kozai_planet_node: Option<NodeId>,
    pub(crate) kozai_planet_trail_mesh: Option<MeshId>,
    /// Planet procedural textures.
    #[allow(dead_code)]
    pub(crate) textures: PlanetTextures,
    pub(crate) mesh_version: u32,
    pub(crate) seed: u64,
    pub(crate) buf: FrameBuf,
    pub(crate) out: CommandBuffer,
    pub(crate) text: String,
}

impl OrbitsView {
    /// Rebuilds the 12 equal-time Mercury wedges (Kepler's 2nd law) using
    /// KDK leapfrog integration over one Mercury orbit.
    pub(crate) fn rebuild_mercury_wedges(&mut self) {
        let (Some(m_even), Some(m_odd)) = (self.wedge_even_mesh, self.wedge_odd_mesh) else {
            return;
        };
        let rec = &JPL_J2000_PLANETS[0];
        let el = rec.elements_j2000();
        let Ok(t_orb) = period(el.a, GM_SUN) else {
            return;
        };
        let Ok((r0, v0)) = simbiguity_orbits::elements_to_state(&el, GM_SUN) else {
            return;
        };
        let mut two_body = System::new(Integrator::Leapfrog);
        let _ = two_body.add_body(GM_SUN, Vec3::ZERO, Vec3::ZERO);
        let _ = two_body.add_body(1e-6, r0, v0); // negligible mass for pure central force

        let n_wedges = 12usize;
        let substeps_per_wedge = 24usize;
        let dt = t_orb / ((n_wedges * substeps_per_wedge) as f64);

        let mut even_mesh = Mesh::default();
        let mut odd_mesh = Mesh::default();
        let mut areas = Vec::with_capacity(n_wedges);

        for w in 0..n_wedges {
            let mut arc_pts = Vec::with_capacity(substeps_per_wedge + 1);
            let mut area_w = 0.0;
            let p_start = two_body.bodies()[1].pos - two_body.bodies()[0].pos;
            arc_pts.push(ecliptic_m_to_scene(p_start, self.scale_mode));

            for _ in 0..substeps_per_wedge {
                let r_before = two_body.bodies()[1].pos - two_body.bodies()[0].pos;
                let v_before = two_body.bodies()[1].vel - two_body.bodies()[0].vel;
                area_w += areal_velocity(r_before, v_before) * dt;
                two_body.step(Seconds(dt));
                let r_after = two_body.bodies()[1].pos - two_body.bodies()[0].pos;
                arc_pts.push(ecliptic_m_to_scene(r_after, self.scale_mode));
            }
            areas.push(area_w);

            let fan = build_wedge_fan(&arc_pts);
            if w % 2 == 0 {
                even_mesh.append(&fan);
            } else {
                odd_mesh.append(&fan);
            }
        }

        let min_a = areas.iter().copied().fold(f64::INFINITY, f64::min);
        let max_a = areas.iter().copied().fold(0.0_f64, f64::max);
        self.equal_area_spread = if max_a > 0.0 {
            (max_a - min_a) / max_a
        } else {
            0.0
        };

        if let Some(slot) = self.scene.meshes.get_mut(m_even.0 as usize) {
            *slot = even_mesh;
        }
        if let Some(slot) = self.scene.meshes.get_mut(m_odd.0 as usize) {
            *slot = odd_mesh;
        }
        self.bump_mesh_version();
    }

    pub(crate) fn rebuild_static_trails(&mut self) {
        let tube_r = match self.scale_mode {
            ScaleMode::Orrery => 0.015,
            ScaleMode::TrueScale => 0.035,
        };
        for (i, &p_idx) in self.planet_indices.iter().enumerate() {
            let body_id = BodyId(i + 1);
            let el = self
                .system
                .osculating_elements(body_id)
                .unwrap_or_else(|_| JPL_J2000_PLANETS[p_idx].elements_j2000());
            let mesh =
                build_orbit_tube_mesh(&el, GM_SUN, self.scale_mode, tube_r, ORBIT_RING_SAMPLES);
            if let Some(slot) = self
                .scene
                .meshes
                .get_mut(self.orbit_trail_meshes[i].0 as usize)
            {
                *slot = mesh;
            }
        }
        if self.preset == PresetKind::Kozai {
            if let Some(comp_mesh) = self.kozai_companion_trail_mesh {
                if let Ok(el) = self.system.osculating_elements(BodyId(1)) {
                    let mesh = build_orbit_tube_mesh(
                        &el,
                        2.0 * GM_SUN,
                        self.scale_mode,
                        tube_r * 1.15,
                        ORBIT_RING_SAMPLES,
                    );
                    if let Some(slot) = self.scene.meshes.get_mut(comp_mesh.0 as usize) {
                        *slot = mesh;
                    }
                }
            }
            self.rebuild_kozai_planet_trail();
        }
        self.bump_mesh_version();
    }

    pub(crate) fn rebuild_kozai_planet_trail(&mut self) {
        let Some(pm) = self.kozai_planet_trail_mesh else {
            return;
        };
        let tube_r = match self.scale_mode {
            ScaleMode::Orrery => 0.024,
            ScaleMode::TrueScale => 0.045,
        };
        let mesh = self
            .system
            .particle_osculating_elements(TestParticleId(0))
            .map_or_else(
                |_| Mesh::default(),
                |el| {
                    build_orbit_tube_mesh(&el, GM_SUN, self.scale_mode, tube_r, ORBIT_RING_SAMPLES)
                },
            );
        if let Some(slot) = self.scene.meshes.get_mut(pm.0 as usize) {
            *slot = mesh;
        }
        self.bump_mesh_version();
    }

    pub(crate) fn rebuild_hohmann_trail(&mut self) {
        let Some(tm) = self.hohmann_trail_mesh else {
            return;
        };
        let pts: Vec<Vec3> = self
            .hohmann_trail_m
            .iter()
            .map(|&p| ecliptic_m_to_scene(p, self.scale_mode))
            .collect();
        let mesh = if pts.len() >= 2 {
            let r = if self.scale_mode == ScaleMode::Orrery {
                0.028
            } else {
                0.05
            };
            Mesh::tube(&pts, r, 6)
        } else {
            Mesh::default()
        };
        if let Some(slot) = self.scene.meshes.get_mut(tm.0 as usize) {
            *slot = mesh;
        }
        self.bump_mesh_version();
    }

    pub(crate) fn sync_scene_transforms(&mut self) {
        let sun_pos_m = self.system.bodies()[0].pos;
        let sun_r = body_visual_radius(None, self.scale_mode);

        // Place Sun at display origin (heliocentric display frame keeps the Sun crisp at (0,0,0)).
        set_node_sphere(&mut self.scene, self.sun_node, Vec3::ZERO, sun_r);
        set_node_sphere(&mut self.scene, self.corona_node, Vec3::ZERO, sun_r * 1.95);
        if let Some(LightSource::Point { position, .. }) = self.scene.lights.first_mut() {
            *position = Vec3::ZERO;
        }

        self.sync_planet_transforms(sun_pos_m);

        // Hohmann spacecraft sphere.
        if let Some(cn) = self.hohmann_craft_node {
            if let Some(p) = self.system.particles().first() {
                let pos = ecliptic_m_to_scene(p.pos - sun_pos_m, self.scale_mode);
                let cr = if self.scale_mode == ScaleMode::Orrery {
                    0.075
                } else {
                    0.09
                };
                set_node_sphere(&mut self.scene, cn, pos, cr);
            }
        }

        if self.preset == PresetKind::Kozai {
            self.sync_kozai_transforms(sun_pos_m, sun_r);
        }
        if self.preset == PresetKind::Trojans {
            self.sync_trojan_transforms(sun_pos_m);
        }
    }

    fn sync_planet_transforms(&mut self, sun_pos_m: Vec3) {
        let spin_rad = (self.system.time_s() / DAY) * 0.35;
        for (i, &p_idx) in self.planet_indices.iter().enumerate() {
            let rel_m = self.system.bodies()[i + 1].pos - sun_pos_m;
            let pos = ecliptic_m_to_scene(rel_m, self.scale_mode);
            let r = body_visual_radius(Some(p_idx), self.scale_mode);
            let rot = Mat4::rotation(Quat::from_axis_angle(
                Vec3::Y,
                spin_rad * (0.4 + 0.1 * (i as f64)),
            ));
            let xform = Mat4::translation(pos) * rot * Mat4::scale(Vec3::new(r, r, r));
            if let Some(n) = self.scene.nodes.get_mut(self.planet_nodes[i].0) {
                n.transform = xform;
            }
            if p_idx == 5 {
                if let Some(rn) = self.saturn_ring_node {
                    let tilt =
                        Mat4::rotation(Quat::from_axis_angle(Vec3::X, 26.7_f64.to_radians()));
                    let ring_xf = Mat4::translation(pos) * tilt * Mat4::scale(Vec3::new(r, r, r));
                    if let Some(n) = self.scene.nodes.get_mut(rn.0) {
                        n.transform = ring_xf;
                    }
                }
            }
            if p_idx == 2 {
                if let Some(yah) = self.you_are_here_node {
                    if let Some(n) = self.scene.nodes.get_mut(yah.0) {
                        n.visible = self.scale_mode == ScaleMode::TrueScale;
                        n.transform = Mat4::translation(pos);
                    }
                }
            }
        }
    }

    fn sync_kozai_transforms(&mut self, sun_pos_m: Vec3, sun_r: f64) {
        if let (Some(comp_node), Some(comp)) =
            (self.kozai_companion_node, self.system.bodies().get(1))
        {
            let pos = ecliptic_m_to_scene(comp.pos - sun_pos_m, self.scale_mode);
            set_node_sphere(&mut self.scene, comp_node, pos, sun_r * 0.85);
        }
        if let (Some(p_node), Some(p)) = (self.kozai_planet_node, self.system.particles().first()) {
            let pos = ecliptic_m_to_scene(p.pos - sun_pos_m, self.scale_mode);
            let pr = if self.scale_mode == ScaleMode::Orrery {
                0.16
            } else {
                0.12
            };
            set_node_sphere(&mut self.scene, p_node, pos, pr);
        }
    }

    fn sync_trojan_transforms(&mut self, sun_pos_m: Vec3) {
        if let Some(jup_idx) = self.planet_indices.iter().position(|&p| p == 4) {
            let jup = self.system.bodies()[jup_idx + 1];
            let r_j = jup.pos - sun_pos_m;
            let v_j = jup.vel - self.system.bodies()[0].vel;
            let mu = jup.gm / (self.system.bodies()[0].gm + jup.gm);
            if let Ok(lp) = lagrange_points(mu) {
                let r_hat = r_j.normalize().unwrap_or(Vec3::X);
                let h_hat = r_j.cross(v_j).normalize().unwrap_or(Vec3::Z);
                let t_hat = h_hat.cross(r_hat);
                let sep = r_j.length();
                let pts = [lp.l1, lp.l2, lp.l3, lp.l4, lp.l5];
                for (k, &pt_rot) in pts.iter().enumerate() {
                    let heliocentric = r_hat * ((pt_rot.x + mu) * sep) + t_hat * (pt_rot.y * sep);
                    let p_scene = ecliptic_m_to_scene(heliocentric, self.scale_mode);
                    if let Some(&nid) = self.lagrange_nodes.get(k) {
                        set_node_sphere(&mut self.scene, nid, p_scene, 0.085);
                    }
                }
            }
        }

        if let Some((i_l4, i_l5, i_l1)) = self.trojan_inst_indices {
            let parts = self.system.particles();
            let n4 = self.trojan_l4_count.min(parts.len());
            let n5 = self.trojan_l5_count.min(parts.len().saturating_sub(n4));
            let slices = [&parts[..n4], &parts[n4..n4 + n5], &parts[n4 + n5..]];
            for (inst_idx, slice) in [i_l4, i_l5, i_l1].into_iter().zip(slices) {
                if let Some(inst) = self.scene.instances.get_mut(inst_idx) {
                    inst.offsets = slice
                        .iter()
                        .map(|p| ecliptic_m_to_scene(p.pos - sun_pos_m, self.scale_mode))
                        .collect();
                }
            }
        }
    }

    fn bump_mesh_version(&mut self) {
        self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
    }

    /// Encodes one WebGL2 command buffer frame using camera-relative `f64 → f32` narrowing.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        // Subtract camera eye in f64 before narrowing to GPU f32.
        self.scene.floating_origin = self.camera.eye();
        encode_frame(
            &self.scene,
            &self.camera,
            width.max(1),
            height.max(1),
            &mut self.buf,
            &mut self.out,
        );
        self.out.words().len()
    }

    /// Pointer to the encoded command buffer words.
    pub fn commands_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }

    /// Pointer to the UTF-8 JSON readout buffer.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    /// Byte length of the UTF-8 JSON readout buffer.
    pub fn text_len(&self) -> usize {
        self.text.len()
    }

    /// Mesh revision counter bumped whenever dynamic meshes change.
    pub fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Bit-exact 64-bit state fingerprint of the underlying n-body system.
    pub fn fingerprint(&self) -> u64 {
        self.system.fingerprint()
    }
}
