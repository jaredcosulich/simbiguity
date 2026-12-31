//! Scene assembly and per-frame visual synchronization for the 3D Earth
//! Dipole Magnetic Bottle preset.

use std::vec::Vec;

use simbiguity_aurora::DipoleField;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{Instances, Maps, Material, MeshId, Scene, TextureId};

use crate::dipole_mesh::{
    bake_earth_oval_texture, build_dipole_field_lines_mesh, build_particle_trails_mesh,
    build_uv_sphere, rebuild_particle_trails_mesh_into,
};
use crate::dipole_scene::{geomag_re_to_world, DipoleBottleState, RE_SCALE, TRAIL_LEN};
use crate::fjord::build_starfield_positions;
use crate::presets::apply_dipole_lighting;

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
) -> DipoleHandles {
    // 1. Starfield backdrop.
    let star_mesh = scene.add_mesh(build_uv_sphere(1.0, 6, 4));
    let mut all_stars = build_starfield_positions(0xD190_1E01, 280, 95.0);
    let mut neg_stars = build_starfield_positions(0xD190_1E02, 160, 95.0);
    for p in &mut neg_stars {
        p.y = -p.y;
    }
    all_stars.extend(neg_stars);
    let mut star_mat = Material::glow([0.86, 0.92, 1.0], 2.5);
    star_mat.emissive = 2.5;
    scene.instances.push(Instances {
        mesh: star_mesh,
        material: star_mat,
        scale: 0.14,
        offsets: all_stars,
    });

    // 2. Earth globe with glowing polar auroral ovals.
    let earth_tex = scene.add_texture(bake_earth_oval_texture(kp_index));
    let earth_mesh = scene.add_mesh(build_uv_sphere(RE_SCALE, 40, 24));
    let mut earth_mat = Material::textured(
        Maps {
            albedo: Some(earth_tex),
            ..Maps::NONE
        },
        0.55,
        0.0,
    );
    earth_mat.emissive = 0.55;
    scene.add_node(earth_mesh, Mat4::IDENTITY, earth_mat);

    // 3. Translucent 3D dipole magnetic field lines (L = 3.5, 4.8, 6.2).
    let field_mesh = scene.add_mesh(build_dipole_field_lines_mesh(&DipoleField::earth()));
    let mut field_mat = Material::glow([0.24, 0.72, 1.0], 2.2);
    field_mat.alpha = 0.34;
    scene.add_node(field_mesh, Mat4::IDENTITY, field_mat);

    // 4. Dynamic helical Boris trajectory trails (emerald trapped + magenta loss-cone).
    let trapped_mesh = scene.add_mesh(build_particle_trails_mesh(dipole_state, false));
    scene.dynamic_meshes.push(trapped_mesh);
    let trapped_mat = Material::glow([0.18, 1.0, 0.58], 4.2);
    scene.add_node(trapped_mesh, Mat4::IDENTITY, trapped_mat);

    let loss_mesh = scene.add_mesh(build_particle_trails_mesh(dipole_state, true));
    scene.dynamic_meshes.push(loss_mesh);
    let loss_mat = Material::glow([1.0, 0.28, 0.85], 5.2);
    scene.add_node(loss_mesh, Mat4::IDENTITY, loss_mat);

    // 5. Glowing instanced particle heads (trapped emerald + precipitating magenta).
    let head_mesh = scene.add_mesh(build_uv_sphere(1.0, 10, 8));
    let mut trapped_head_mat = Material::glow([0.35, 1.0, 0.75], 10.0);
    trapped_head_mat.emissive = 10.0;
    let trapped_inst_idx = scene.instances.len();
    scene.instances.push(Instances {
        mesh: head_mesh,
        material: trapped_head_mat,
        scale: 0.19,
        offsets: Vec::with_capacity(dipole_state.particles.len()),
    });

    let mut loss_head_mat = Material::glow([1.0, 0.40, 0.92], 12.0);
    loss_head_mat.emissive = 12.0;
    let loss_inst_idx = scene.instances.len();
    scene.instances.push(Instances {
        mesh: head_mesh,
        material: loss_head_mat,
        scale: 0.21,
        offsets: Vec::with_capacity(dipole_state.particles.len()),
    });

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
    if let Some(mesh_id) = handles.trapped_trail_mesh {
        if let Some(slot) = scene.meshes.get_mut(mesh_id.0 as usize) {
            rebuild_particle_trails_mesh_into(slot, dipole_state, false, &mut handles.pts_scratch);
        }
    }
    if let Some(mesh_id) = handles.loss_trail_mesh {
        if let Some(slot) = scene.meshes.get_mut(mesh_id.0 as usize) {
            rebuild_particle_trails_mesh_into(slot, dipole_state, true, &mut handles.pts_scratch);
        }
    }
    if let Some(idx) = handles.trapped_inst_idx {
        if let Some(inst) = scene.instances.get_mut(idx) {
            inst.offsets.clear();
        }
    }
    if let Some(idx) = handles.loss_inst_idx {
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
        if let Some(idx) = target_idx {
            if let Some(inst) = scene.instances.get_mut(idx) {
                inst.offsets.push(w);
            }
        }
    }
}
