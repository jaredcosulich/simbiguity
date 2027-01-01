//! Scene assembly and per-frame visual synchronization for the 3D Earth
//! Dipole Magnetic Bottle preset.

use std::vec::Vec;

use simbiguity_aurora::DipoleField;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{Material, MeshId, Scene, TextureId};

use crate::dipole_mesh::{
    bake_earth_oval_texture, build_dipole_field_lines_mesh, build_uv_sphere,
    empty_particle_trails_mesh, rebuild_particle_trails_mesh_into,
};
use crate::dipole_scene::{geomag_re_to_world, DipoleBottleState, RE_SCALE, TRAIL_LEN};
use crate::fjord::build_starfield_positions;
use crate::fjord_view::{add_glow_instances, albedo_material};
use crate::presets::apply_dipole_lighting;
use crate::spectral::SpectralPrimaries;

/// Dynamic scene handles owned by the 3D dipole magnetic bottle preset.
#[derive(Default)]
pub(crate) struct DipoleHandles {
    pub earth_tex: Option<TextureId>,
    pub trapped_trail_mesh: Option<MeshId>,
    pub loss_trail_mesh: Option<MeshId>,
    pub trapped_inst_idx: Option<usize>,
    pub loss_inst_idx: Option<usize>,
    pub pts_scratch: Vec<Vec3>,
    pub last_earth_kp_bits: Option<u64>,
}

/// Populates `scene` with full-sphere stars, polar Earth globe with glowing
/// auroral ovals, L-shell dipole field lines, and live Boris particle helices.
pub(crate) fn build_dipole_scene(
    scene: &mut Scene,
    kp_index: f64,
    dipole_state: &DipoleBottleState,
    primaries: &SpectralPrimaries,
) -> DipoleHandles {
    // 1. Starfield backdrop.
    let star_mesh = scene.add_mesh(build_uv_sphere(1.0, 6, 4));
    let mut all_stars = build_starfield_positions(0xD190_1E01, 280, 95.0);
    let mut neg_stars = build_starfield_positions(0xD190_1E02, 160, 95.0);
    for p in &mut neg_stars {
        p.y = -p.y;
    }
    all_stars.extend(neg_stars);
    add_glow_instances(scene, star_mesh, [0.86, 0.92, 1.0], 2.5, 0.14, all_stars);

    // 2. Earth globe with glowing polar auroral ovals.
    let earth_tex = scene.add_texture(bake_earth_oval_texture(kp_index, primaries));
    let earth_mesh = scene.add_mesh(build_uv_sphere(RE_SCALE, 40, 24));
    let mut earth_mat = albedo_material(earth_tex, 0.55);
    earth_mat.emissive = 0.55;
    scene.add_node(earth_mesh, Mat4::IDENTITY, earth_mat);

    // 3. Translucent 3D dipole magnetic field lines (L = 3.5, 4.8, 6.2).
    let field_mesh = scene.add_mesh(build_dipole_field_lines_mesh(&DipoleField::earth()));
    let mut field_mat = Material::glow([0.24, 0.72, 1.0], 2.2);
    field_mat.alpha = 0.34;
    scene.add_node(field_mesh, Mat4::IDENTITY, field_mat);

    // 4. Dynamic helical Boris trajectory trails (emerald trapped + magenta loss-cone).
    let mut add_trail = |loss_cone: bool, rgb: [f32; 3], emissive: f32| {
        let mesh = scene.add_mesh(empty_particle_trails_mesh(dipole_state, loss_cone));
        scene.dynamic_meshes.push(mesh);
        scene.add_node(mesh, Mat4::IDENTITY, Material::glow(rgb, emissive));
        mesh
    };
    let trapped_mesh = add_trail(false, [0.18, 1.0, 0.58], 4.2);
    let loss_mesh = add_trail(true, [1.0, 0.28, 0.85], 5.2);

    // 5. Glowing instanced particle heads (trapped emerald + precipitating magenta).
    let head_mesh = scene.add_mesh(build_uv_sphere(1.0, 10, 8));
    let cap = dipole_state.particles.len();
    let trapped_inst_idx = add_glow_instances(
        scene,
        head_mesh,
        [0.35, 1.0, 0.75],
        10.0,
        0.19,
        Vec::with_capacity(cap),
    );
    let loss_inst_idx = add_glow_instances(
        scene,
        head_mesh,
        [1.0, 0.40, 0.92],
        12.0,
        0.21,
        Vec::with_capacity(cap),
    );

    apply_dipole_lighting(scene);
    DipoleHandles {
        earth_tex: Some(earth_tex),
        trapped_trail_mesh: Some(trapped_mesh),
        loss_trail_mesh: Some(loss_mesh),
        trapped_inst_idx: Some(trapped_inst_idx),
        loss_inst_idx: Some(loss_inst_idx),
        pts_scratch: Vec::with_capacity(TRAIL_LEN),
        last_earth_kp_bits: Some(kp_index.to_bits()),
    }
}

/// Updates helical Boris particle trail meshes and instanced head positions in
/// place without heap allocations.
pub(crate) fn refresh_dipole_visuals(
    scene: &mut Scene,
    handles: &mut DipoleHandles,
    dipole_state: &DipoleBottleState,
) {
    for (mesh_opt, loss_cone) in [
        (handles.trapped_trail_mesh, false),
        (handles.loss_trail_mesh, true),
    ] {
        if let Some(slot) = mesh_opt.and_then(|id| scene.meshes.get_mut(id.0 as usize)) {
            rebuild_particle_trails_mesh_into(
                slot,
                dipole_state,
                loss_cone,
                &mut handles.pts_scratch,
            );
        }
    }
    for idx in [handles.trapped_inst_idx, handles.loss_inst_idx]
        .into_iter()
        .flatten()
    {
        if let Some(inst) = scene.instances.get_mut(idx) {
            inst.offsets.clear();
        }
    }
    let inv_re = 1.0 / dipole_state.dipole.radius_m;
    for bp in &dipole_state.particles {
        let w = geomag_re_to_world(bp.particle.pos_m * inv_re);
        let target_idx = if bp.is_loss_cone {
            handles.loss_inst_idx
        } else {
            handles.trapped_inst_idx
        };
        if let Some(inst) = target_idx.and_then(|idx| scene.instances.get_mut(idx)) {
            inst.offsets.push(w);
        }
    }
}
