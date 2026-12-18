//! Sunlit white-plaster sofa studio scene for demonstrating live WebGPU ReSTIR
//! GI: sunlight through an east window bouncing warm light onto the ceiling, a
//! crimson-red sofa bleeding colour onto the white plaster wall, a glossy
//! walnut floor reflecting the room, and a movable pendant lamp.

use std::vec::Vec;

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    catalog_material, Finish, LightSource, Look, Material, Mesh, MeshId, NodeId, ProbeGrid,
    ProbeSettings, Probes, Scene, Shadow,
};

use crate::indirect_scene::{Foyer, BULB_LIT, FOYER, PROBE_RAYS, WALL};

fn add_slab(s: &mut Scene, cube: MeshId, min: Vec3, max: Vec3, material: Material) -> NodeId {
    let t = Mat4::translation((min + max) * 0.5) * Mat4::scale(max - min);
    s.add_node(cube, t, material)
}

fn lamp_glass(color: [f32; 3]) -> Material {
    Material::unlit(color).with_emissive(1.0)
}

/// Builds the glossy walnut floor, matte white ceiling, solid south/west/north
/// plaster walls, and an east wall pierced by a wide sunlit window opening.
fn build_sofa_room_shell(s: &mut Scene, cube: MeshId) {
    let white_wall = catalog_material("paper", Finish::Raw, 0.0, 0)
        .with_tint([0.98, 0.97, 0.96])
        .with_roughness(0.90);
    let floor = catalog_material("walnut", Finish::Raw, 0.0, 0)
        .with_roughness(0.10)
        .with_clearcoat(0.25, 0.06);
    let (x0, x1) = (FOYER.min.x, FOYER.max.x);
    let (z0, z1) = (FOYER.min.z, FOYER.max.z);
    let h = FOYER.max.y;
    let w = WALL;

    add_slab(
        s,
        cube,
        Vec3::new(x0, -0.1, z0),
        Vec3::new(x1, 0.0, z1),
        floor,
    );
    add_slab(
        s,
        cube,
        Vec3::new(x0, h, z0),
        Vec3::new(x1, h + 0.1, z1),
        white_wall,
    );
    add_slab(
        s,
        cube,
        Vec3::new(x0 - w, 0.0, z1),
        Vec3::new(x1 + w, h, z1 + w),
        white_wall,
    );
    add_slab(
        s,
        cube,
        Vec3::new(x0 - w, 0.0, z0 - w),
        Vec3::new(x0, h, z1),
        white_wall,
    );
    add_slab(
        s,
        cube,
        Vec3::new(x0 - w, 0.0, z0 - w),
        Vec3::new(x1 + w, h, z0),
        white_wall,
    );

    let (wz0, wz1, sill, head) = (-4.4, -1.6, 0.75, 2.65);
    add_slab(
        s,
        cube,
        Vec3::new(x1, 0.0, z0 - w),
        Vec3::new(x1 + w, h, wz0),
        white_wall,
    );
    add_slab(
        s,
        cube,
        Vec3::new(x1, 0.0, wz1),
        Vec3::new(x1 + w, h, z1),
        white_wall,
    );
    add_slab(
        s,
        cube,
        Vec3::new(x1, 0.0, wz0),
        Vec3::new(x1 + w, sill, wz1),
        white_wall,
    );
    add_slab(
        s,
        cube,
        Vec3::new(x1, head, wz0),
        Vec3::new(x1 + w, h, wz1),
        white_wall,
    );
}

/// Places the crimson sofa against the west white wall, terracotta sunlit rug,
/// walnut side table, and polished brass reflection orb.
fn build_sofa_furnishings(s: &mut Scene, cube: MeshId) {
    let red_sofa = catalog_material("paper", Finish::Raw, 0.0, 0)
        .with_tint([0.92, 0.07, 0.06])
        .with_roughness(0.86)
        .with_sheen([0.85, 0.20, 0.18], 0.5);
    let sofa_wood = catalog_material("walnut", Finish::Raw, 0.0, 0).with_roughness(0.35);
    let brass = catalog_material("brass", Finish::Raw, 0.0, 0).with_roughness(0.22);

    for (lx, lz) in [(0.24, -4.18), (1.02, -4.18), (0.24, -1.82), (1.02, -1.82)] {
        add_slab(
            s,
            cube,
            Vec3::new(lx - 0.03, 0.0, lz - 0.03),
            Vec3::new(lx + 0.03, 0.16, lz + 0.03),
            sofa_wood,
        );
    }
    add_slab(
        s,
        cube,
        Vec3::new(0.16, 0.16, -4.30),
        Vec3::new(1.10, 0.44, -1.70),
        red_sofa,
    );
    add_slab(
        s,
        cube,
        Vec3::new(0.16, 0.44, -4.26),
        Vec3::new(0.42, 0.96, -1.74),
        red_sofa,
    );
    add_slab(
        s,
        cube,
        Vec3::new(0.16, 0.44, -4.32),
        Vec3::new(1.10, 0.68, -4.12),
        red_sofa,
    );
    add_slab(
        s,
        cube,
        Vec3::new(0.16, 0.44, -1.88),
        Vec3::new(1.10, 0.68, -1.68),
        red_sofa,
    );

    let rug = catalog_material("paper", Finish::Raw, 0.0, 0)
        .with_tint([0.94, 0.35, 0.12])
        .with_roughness(0.92);
    add_slab(
        s,
        cube,
        Vec3::new(2.0, 0.0, -4.1),
        Vec3::new(4.3, 0.018, -1.9),
        rug,
    );
    add_slab(
        s,
        cube,
        Vec3::new(0.28, 0.0, -5.20),
        Vec3::new(0.88, 0.56, -4.60),
        sofa_wood,
    );

    let orb = s.add_mesh(Mesh::sphere(0.14, 16, 24));
    s.add_node(orb, Mat4::translation(Vec3::new(0.58, 0.70, -4.90)), brass);
}

/// Suspends the movable brass pendant lamp at `lamp_at` and returns its bulb
/// node plus the fixture `(NodeId, Mat4)` pairs moved together on lamp drag.
fn build_sofa_pendant_lamp(
    s: &mut Scene,
    cube: MeshId,
    bulb: MeshId,
    lamp_at: Vec3,
) -> (NodeId, Vec<(NodeId, Mat4)>) {
    let brass = catalog_material("brass", Finish::Raw, 0.0, 0).with_roughness(0.22);
    let h = FOYER.max.y;
    let mut lamp_nodes = Vec::new();
    let rod = add_slab(
        s,
        cube,
        Vec3::new(lamp_at.x - 0.012, lamp_at.y + 0.08, lamp_at.z - 0.012),
        Vec3::new(lamp_at.x + 0.012, h, lamp_at.z + 0.012),
        brass,
    );
    lamp_nodes.push((rod, s.nodes[rod.0].transform));
    let shade = add_slab(
        s,
        cube,
        Vec3::new(lamp_at.x - 0.18, lamp_at.y + 0.06, lamp_at.z - 0.18),
        Vec3::new(lamp_at.x + 0.18, lamp_at.y + 0.14, lamp_at.z + 0.18),
        brass,
    );
    lamp_nodes.push((shade, s.nodes[shade.0].transform));
    let bulb_xf = Mat4::translation(lamp_at);
    let bulb_node = s.add_node(bulb, bulb_xf, lamp_glass(BULB_LIT));
    lamp_nodes.push((bulb_node, bulb_xf));
    (bulb_node, lamp_nodes)
}

/// Builds a sunlit white-plaster studio room with a vivid crimson-red sofa
/// against the west wall, a glossy polished floor reflecting the room, an east
/// window letting sunlight bounce coloured light onto the white ceiling, and a
/// movable pendant lamp (`light 0`) so ReSTIR GI bounce light follows live.
pub fn sofa_studio() -> Foyer {
    let mut s = Scene::new();
    s.ev100 = 8.5;
    s.ambient_lux = 12.0;
    s.clear = [0.45, 0.62, 0.88, 1.0];
    let cube = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let bulb = s.add_mesh(Mesh::sphere(0.06, 10, 14));

    build_sofa_room_shell(&mut s, cube);
    build_sofa_furnishings(&mut s, cube);
    let lamp_at = Vec3::new(3.0, 2.25, -3.0);
    let (bulb_node, lamp_nodes) = build_sofa_pendant_lamp(&mut s, cube, bulb, lamp_at);

    s.ev100 = 9.8;
    let lamp_lumens = 6_000.0;
    s.lights.push(LightSource::Point {
        position: lamp_at,
        lumens: lamp_lumens,
        range: 0.0,
        color: [1.0, 0.92, 0.80],
    });
    s.lights.push(LightSource::Sun {
        direction: Vec3::new(0.93, 0.36, 0.04).normalize().unwrap_or(Vec3::Y),
        lux: 36_000.0,
        color: [1.0, 0.98, 0.95],
    });
    for (light, size) in [(0, 0.06), (1, 0.009)] {
        s.shadows.push(Shadow { light, size });
    }
    let grid = ProbeGrid::in_cell(&FOYER, 1.25);
    let settings = ProbeSettings {
        rays_per_probe: PROBE_RAYS,
        rays_per_frame: PROBE_RAYS * grid.len(),
        hysteresis: 0.8,
        max_distance: 14.0,
        normal_bias: 0.2,
        ..ProbeSettings::default()
    };
    s.probes = Some(Probes::new(grid, settings));
    Look::realistic().apply_to_scene(&mut s);
    Foyer {
        scene: s,
        bulbs: std::vec![bulb_node],
        lamp_nodes,
        lamp_base: lamp_at,
        lamp_lumens,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies sofa_studio contains the crimson sofa, glossy floor, movable
    /// pendant lamp, sunlit east window sun light, and an interior probe grid.
    #[test]
    fn sofa_studio_builds_crimson_sofa_glossy_floor_and_movable_lamp() {
        let studio = sofa_studio();
        assert_eq!(studio.bulbs.len(), 1);
        assert_eq!(studio.lamp_nodes.len(), 3);
        assert_eq!(studio.lamp_base, Vec3::new(3.0, 2.25, -3.0));
        assert_eq!(studio.scene.lights.len(), 2);
        assert!(matches!(
            studio.scene.lights[0],
            LightSource::Point { lumens, .. } if (lumens - 6_000.0).abs() < 1e-6
        ));
        assert!(matches!(
            studio.scene.lights[1],
            LightSource::Sun { lux, .. } if (lux - 36_000.0).abs() < 1e-6
        ));
        let has_red_sofa = studio
            .scene
            .nodes
            .iter()
            .any(|n| n.material.color[0] > 0.7 && n.material.color[1] < 0.1);
        let has_glossy_floor = studio
            .scene
            .nodes
            .iter()
            .any(|n| n.material.roughness <= 0.12 && n.material.clearcoat > 0.1);
        assert!(has_red_sofa, "sofa_studio must include a crimson sofa");
        assert!(has_glossy_floor, "sofa_studio must include a glossy floor");
        assert!(studio.scene.probes.is_some());
    }
}
