//! Scene construction and preset initialization helpers for [`OrbitsView`].

use std::string::String;
use std::vec::Vec;

use simbiguity_math::{Mat4, Vec3};
use simbiguity_orbits::{kozai_constant, Integrator, OrbitsError, System};
use simbiguity_render::{
    CommandBuffer, FrameBuf, Instances, LightSource, Look, LookFlags, Maps, Material, Mesh, MeshId,
    NodeId, Scene,
};

use crate::presets::{preset_camera, PresetKind, ScaleMode};
use crate::scene::OrbitsView;
use crate::scene_geometry::{
    add_bright_star_background, build_annulus_mesh, build_preset_system, orbit_trail_color,
};
use crate::textures::{bake_planet_textures, PlanetTextures};

struct OverlayHandles {
    wedge_even_mesh: Option<MeshId>,
    wedge_odd_mesh: Option<MeshId>,
    hohmann_trail_mesh: Option<MeshId>,
    hohmann_craft_node: Option<NodeId>,
    lagrange_nodes: Vec<NodeId>,
    trojan_inst_indices: Option<(usize, usize, usize)>,
    kozai_companion_node: Option<NodeId>,
    kozai_companion_trail_mesh: Option<MeshId>,
    kozai_planet_node: Option<NodeId>,
    kozai_planet_trail_mesh: Option<MeshId>,
}

fn configure_scene_look_and_sun(scene: &mut Scene) {
    scene.clear = [0.005, 0.008, 0.018, 1.0];
    scene.ambient_lux = 1.2;
    scene.ev100 = 4.2;

    let look = Look::teaching(
        LookFlags::ALL
            .without_probes()
            .without_shadows()
            .without_ao()
            .without_reflections()
            .without_contact_shadows()
            .without_taa()
            .without_auto_exposure()
            .without_dynamic_resolution()
            .without_camera_effects(),
    );
    look.apply_to_scene(scene);
    scene.post.bloom = 0.28;
    scene.post.glow = 0.55;

    scene.lights.push(LightSource::Point {
        position: Vec3::ZERO,
        lumens: 14_000.0,
        range: 0.0,
        color: [1.0, 0.97, 0.90],
    });
}

fn build_planet_nodes(
    scene: &mut Scene,
    planet_indices: &[usize],
    textures: &PlanetTextures,
    sphere_mesh: MeshId,
    ring_mesh: MeshId,
) -> (Vec<NodeId>, Option<NodeId>, Vec<MeshId>) {
    let mut planet_nodes = Vec::with_capacity(planet_indices.len());
    let mut saturn_ring_node = None;
    let mut orbit_trail_meshes = Vec::with_capacity(planet_indices.len());

    for &p_idx in planet_indices {
        let maps = Maps {
            albedo: Some(textures.planets[p_idx]),
            ..Maps::NONE
        };
        let roughness = if p_idx == 2 { 0.58 } else { 0.82 };
        let mat = Material::textured(maps, roughness, 0.0);
        planet_nodes.push(scene.add_node(sphere_mesh, Mat4::IDENTITY, mat));

        if p_idx == 5 {
            let ring_maps = Maps {
                albedo: Some(textures.saturn_ring),
                ..Maps::NONE
            };
            let ring_mat = Material::textured(ring_maps, 0.72, 0.0).with_alpha(0.76);
            saturn_ring_node = Some(scene.add_node(ring_mesh, Mat4::IDENTITY, ring_mat));
        }

        let trail_m = scene.add_mesh(Mesh::default());
        scene.dynamic_meshes.push(trail_m);
        let trail_mat = Material::emissive(orbit_trail_color(p_idx), 0.5, 0.55);
        scene.add_node(trail_m, Mat4::IDENTITY, trail_mat);
        orbit_trail_meshes.push(trail_m);
    }

    (planet_nodes, saturn_ring_node, orbit_trail_meshes)
}

fn build_inner_overlays(scene: &mut Scene) -> (MeshId, MeshId) {
    let m_even = scene.add_mesh(Mesh::default());
    let m_odd = scene.add_mesh(Mesh::default());
    scene.dynamic_meshes.push(m_even);
    scene.dynamic_meshes.push(m_odd);
    let mat_even = Material::emissive([0.98, 0.72, 0.22], 0.6, 0.55).with_alpha(0.36);
    let mat_odd = Material::emissive([0.22, 0.78, 0.92], 0.6, 0.48).with_alpha(0.32);
    scene.add_node(m_even, Mat4::IDENTITY, mat_even);
    scene.add_node(m_odd, Mat4::IDENTITY, mat_odd);
    (m_even, m_odd)
}

fn build_hohmann_overlays(scene: &mut Scene, marker_mesh: MeshId) -> (MeshId, NodeId) {
    let tm = scene.add_mesh(Mesh::default());
    scene.dynamic_meshes.push(tm);
    let tmat = Material::emissive([0.32, 0.96, 1.0], 0.3, 2.2);
    scene.add_node(tm, Mat4::IDENTITY, tmat);
    let cmat = Material::emissive([0.92, 0.98, 1.0], 0.2, 4.0);
    let cn = scene.add_node(marker_mesh, Mat4::IDENTITY, cmat);
    (tm, cn)
}

fn build_trojan_overlays(
    scene: &mut Scene,
    marker_mesh: MeshId,
) -> (Vec<NodeId>, (usize, usize, usize)) {
    let mut lagrange_nodes = Vec::with_capacity(5);
    for idx in 0..5 {
        let col = if idx < 3 {
            [1.0, 0.38, 0.22]
        } else {
            [0.24, 0.96, 0.52]
        };
        lagrange_nodes.push(scene.add_node(
            marker_mesh,
            Mat4::IDENTITY,
            Material::emissive(col, 0.3, 2.4),
        ));
    }
    let i_l4 = scene.instances.len();
    scene.instances.push(Instances {
        mesh: marker_mesh,
        material: Material::emissive([0.28, 0.96, 0.56], 0.4, 2.2),
        scale: 0.068,
        offsets: Vec::new(),
    });
    let i_l5 = scene.instances.len();
    scene.instances.push(Instances {
        mesh: marker_mesh,
        material: Material::emissive([0.22, 0.84, 0.98], 0.4, 2.2),
        scale: 0.068,
        offsets: Vec::new(),
    });
    let i_l1 = scene.instances.len();
    scene.instances.push(Instances {
        mesh: marker_mesh,
        material: Material::emissive([1.0, 0.45, 0.20], 0.4, 2.4),
        scale: 0.072,
        offsets: Vec::new(),
    });
    (lagrange_nodes, (i_l4, i_l5, i_l1))
}

fn build_kozai_overlays(
    scene: &mut Scene,
    sphere_mesh: MeshId,
) -> (NodeId, MeshId, NodeId, MeshId) {
    let comp_node = scene.add_node(
        sphere_mesh,
        Mat4::IDENTITY,
        Material::emissive([1.0, 0.82, 0.48], 0.25, 8.0),
    );
    let comp_trail = scene.add_mesh(Mesh::default());
    scene.dynamic_meshes.push(comp_trail);
    scene.add_node(
        comp_trail,
        Mat4::IDENTITY,
        Material::emissive([0.95, 0.74, 0.34], 0.5, 0.65),
    );
    let planet_node = scene.add_node(
        sphere_mesh,
        Mat4::IDENTITY,
        Material::emissive([0.32, 0.86, 1.0], 0.3, 3.2),
    );
    let planet_trail = scene.add_mesh(Mesh::default());
    scene.dynamic_meshes.push(planet_trail);
    scene.add_node(
        planet_trail,
        Mat4::IDENTITY,
        Material::emissive([0.28, 0.88, 1.0], 0.35, 1.8),
    );
    (comp_node, comp_trail, planet_node, planet_trail)
}

fn build_preset_overlays(
    scene: &mut Scene,
    preset: PresetKind,
    sphere_mesh: MeshId,
    marker_mesh: MeshId,
) -> OverlayHandles {
    let mut handles = OverlayHandles {
        wedge_even_mesh: None,
        wedge_odd_mesh: None,
        hohmann_trail_mesh: None,
        hohmann_craft_node: None,
        lagrange_nodes: Vec::new(),
        trojan_inst_indices: None,
        kozai_companion_node: None,
        kozai_companion_trail_mesh: None,
        kozai_planet_node: None,
        kozai_planet_trail_mesh: None,
    };
    match preset {
        PresetKind::Inner => {
            let (even, odd) = build_inner_overlays(scene);
            handles.wedge_even_mesh = Some(even);
            handles.wedge_odd_mesh = Some(odd);
        }
        PresetKind::Hohmann => {
            let (tm, cn) = build_hohmann_overlays(scene, marker_mesh);
            handles.hohmann_trail_mesh = Some(tm);
            handles.hohmann_craft_node = Some(cn);
        }
        PresetKind::Trojans => {
            let (nodes, indices) = build_trojan_overlays(scene, marker_mesh);
            handles.lagrange_nodes = nodes;
            handles.trojan_inst_indices = Some(indices);
        }
        PresetKind::Kozai => {
            let (cn, ct, pn, pt) = build_kozai_overlays(scene, sphere_mesh);
            handles.kozai_companion_node = Some(cn);
            handles.kozai_companion_trail_mesh = Some(ct);
            handles.kozai_planet_node = Some(pn);
            handles.kozai_planet_trail_mesh = Some(pt);
        }
        PresetKind::Resonance | PresetKind::Showdown => {}
    }
    handles
}

type ShowdownCopy = Option<(System, f64)>;

fn build_showdown_copies(preset: PresetKind, system: &System) -> (ShowdownCopy, ShowdownCopy) {
    if preset != PresetKind::Showdown {
        return (None, None);
    }
    let mut lf = system.clone();
    lf.set_integrator(Integrator::Leapfrog);
    let mut rk = system.clone();
    rk.set_integrator(Integrator::Rk4);
    let e_lf = lf.energy();
    let e_rk = rk.energy();
    (Some((lf, e_lf)), Some((rk, e_rk)))
}

impl OrbitsView {
    /// Builds a new 3D solar-system showcase for `preset` and `seed`.
    pub fn new(preset: PresetKind, seed: u64) -> Result<Self, OrbitsError> {
        let scale_mode = ScaleMode::Orrery;
        let (system, planet_indices) = build_preset_system(preset, seed)?;
        let initial_energy = system.energy();
        let initial_ang_mom = system.angular_momentum().length();

        let mut scene = Scene::new();
        configure_scene_look_and_sun(&mut scene);

        let textures = bake_planet_textures(&mut scene);
        let sphere_mesh = scene.add_mesh(Mesh::sphere(1.0, 20, 28));
        let marker_mesh = scene.add_mesh(Mesh::sphere(1.0, 10, 14));
        let ring_mesh = scene.add_mesh(build_annulus_mesh(1.32, 2.35, 64));
        let beacon_mesh = scene.add_mesh(build_annulus_mesh(0.28, 0.36, 48));

        add_bright_star_background(&mut scene, marker_mesh);

        let sun_node = scene.add_node(
            sphere_mesh,
            Mat4::IDENTITY,
            Material::emissive([1.0, 0.92, 0.62], 0.2, 10.0),
        );
        let corona_node = scene.add_node(
            sphere_mesh,
            Mat4::IDENTITY,
            Material::glow([1.0, 0.68, 0.24], 1.15),
        );

        let (planet_nodes, saturn_ring_node, orbit_trail_meshes) = build_planet_nodes(
            &mut scene,
            &planet_indices,
            &textures,
            sphere_mesh,
            ring_mesh,
        );

        let yah_node = scene.add_node(
            beacon_mesh,
            Mat4::IDENTITY,
            Material::emissive([0.28, 0.86, 1.0], 0.3, 1.8),
        );
        if let Some(n) = scene.nodes.get_mut(yah_node.0) {
            n.visible = false;
        }

        let overlays = build_preset_overlays(&mut scene, preset, sphere_mesh, marker_mesh);
        let (showdown_leapfrog, showdown_rk4) = build_showdown_copies(preset, &system);

        let mut view = Self {
            preset,
            scale_mode,
            days_per_sec: preset.default_days_per_sec(),
            system,
            planet_indices,
            initial_energy,
            initial_ang_mom,
            showdown_leapfrog,
            showdown_rk4,
            showdown_series: Vec::new(),
            resonance_series: Vec::new(),
            neptune_pluto_min_au: f64::INFINITY,
            hohmann_target_planet: 3,
            hohmann_launch_day: 0.0,
            hohmann_arrived: false,
            hohmann_trail_m: Vec::new(),
            trojan_l4_count: 0,
            trojan_l5_count: 0,
            trojan_l1_count: 0,
            equal_area_spread: 0.0,
            kozai_init_incl_deg: 65.0,
            kozai_initial_constant: kozai_constant(0.01, 65.0_f64.to_radians()),
            kozai_observed_e_max: 0.01,
            kozai_series: Vec::new(),
            scene,
            camera: preset_camera(preset, scale_mode),
            sun_node,
            corona_node,
            planet_nodes,
            saturn_ring_node,
            orbit_trail_meshes,
            hohmann_trail_mesh: overlays.hohmann_trail_mesh,
            hohmann_craft_node: overlays.hohmann_craft_node,
            wedge_even_mesh: overlays.wedge_even_mesh,
            wedge_odd_mesh: overlays.wedge_odd_mesh,
            lagrange_nodes: overlays.lagrange_nodes,
            you_are_here_node: Some(yah_node),
            trojan_inst_indices: overlays.trojan_inst_indices,
            kozai_companion_node: overlays.kozai_companion_node,
            kozai_companion_trail_mesh: overlays.kozai_companion_trail_mesh,
            kozai_planet_node: overlays.kozai_planet_node,
            kozai_planet_trail_mesh: overlays.kozai_planet_trail_mesh,
            textures,
            mesh_version: 1,
            seed,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
        };

        view.initialize_preset_state()?;
        view.rebuild_static_trails();
        view.sync_scene_transforms();
        view.refresh_readouts();
        Ok(view)
    }

    fn initialize_preset_state(&mut self) -> Result<(), OrbitsError> {
        match self.preset {
            PresetKind::Inner => {
                self.rebuild_mercury_wedges();
            }
            PresetKind::Hohmann => {
                self.launch_hohmann(0)?;
                self.step_days(135.0)?;
            }
            PresetKind::Trojans => {
                self.add_trojans(48)?;
                self.step_days(700.0)?;
            }
            PresetKind::Resonance => {
                self.record_resonance_sample();
                self.step_days(20_000.0 * 365.25)?;
            }
            PresetKind::Showdown => {
                self.record_showdown_sample();
                self.step_days(40.0 * 365.25)?;
            }
            PresetKind::Kozai => {
                self.record_kozai_sample();
            }
        }
        Ok(())
    }
}
