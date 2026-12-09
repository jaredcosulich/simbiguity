//! Preset world builders, geometry helpers and scenery for [`super::GranularDemo`].

use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_math::float::{cos, sin, sqrt};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_physics::character::{CharacterController, CharacterSettings};
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::granular::{GrainContainer, GrainSet, OrificeFlowMeter};
use simbiguity_physics::ground_field::GroundField;
use simbiguity_physics::rigid::RigidBody;
use simbiguity_physics::World;
use simbiguity_render::{Mesh, MeshId, OrbitCamera, Scene};

use super::{
    granular_catalog_material, write_ground_field_mesh, GranularMaterialKind, GranularPreset,
};

/// Result of constructing one preset world and its initial camera/walker state.
pub(crate) struct BuiltPreset {
    pub world: World,
    pub camera: OrbitCamera,
    pub walker: Option<CharacterController>,
    pub initial_field_volume: f64,
}

/// Fixed steps to fast-forward on initial preset load for the showcase frame.
pub(crate) fn showcase_steps(preset: GranularPreset) -> usize {
    match preset {
        GranularPreset::Hourglass => 24,
        GranularPreset::SandPile => 180,
        GranularPreset::DampSand => 105,
        GranularPreset::BeachWalk => 145,
        GranularPreset::BallCrater => 70,
    }
}

/// Builds the physics [`World`], camera, and optional walker for `preset`.
pub(crate) fn build_world(
    preset: GranularPreset,
    material: GranularMaterialKind,
    moisture: f64,
) -> Result<BuiltPreset, PhysicsError> {
    let mut world = World::new();
    let mut camera = OrbitCamera {
        fov_y: 0.72,
        ..OrbitCamera::default()
    };
    let mut walker = None;
    let mut initial_field_volume = 0.0;

    match preset {
        GranularPreset::Hourglass => {
            let mut gs = GrainSet::made_of(material.id())?;
            gs.set_moisture(moisture)?;
            gs.substeps = 3;
            gs.iterations = 4;
            let neck_y = 0.26;
            let neck_r = 0.032;
            let bulb_r = 0.105;
            let half_h = 0.22;
            let cone_h = 0.145;
            let grain_r = 0.0052;
            gs.grain_diameter = grain_r * 2.0;
            gs.containers.push(GrainContainer::Hourglass {
                center_x: 0.0,
                center_z: 0.0,
                neck_y,
                neck_radius: neck_r,
                bulb_radius: bulb_r,
                half_height: half_h,
                cone_height: cone_h,
                friction: 0.04,
            });
            gs.flow_meter = Some(OrificeFlowMeter::new(neck_y, 0.0, 0.0, neck_r * 2.0));
            fill_hourglass_upper(&mut gs, neck_y, neck_r, bulb_r, half_h, cone_h, grain_r)?;
            world.add_grain_set(gs);
            camera.target = Vec3::new(0.0, 0.26, 0.0);
            camera.distance = 0.86;
            camera.yaw = 0.42;
            camera.pitch = 0.22;
        }
        GranularPreset::SandPile => {
            let mut gs = GrainSet::made_of(material.id())?;
            gs.set_moisture(moisture)?;
            gs.substeps = 4;
            gs.iterations = 5;
            let grain_r = if material == GranularMaterialKind::Gravel {
                0.0092
            } else {
                0.0068
            };
            gs.grain_diameter = grain_r * 2.0;
            gs.containers.push(GrainContainer::Floor {
                y: 0.0,
                friction: 0.85,
            });
            // Low-drop pouring funnel (ASTM C1444 style) builds a tall crisp cone.
            gs.containers.push(GrainContainer::Funnel {
                center_x: 0.0,
                center_z: 0.0,
                top_y: 0.36,
                bottom_y: 0.145,
                top_radius: 0.125,
                bottom_radius: 0.044,
                friction: 0.18,
            });
            fill_funnel(&mut gs, 0.0, 0.0, 0.155, 0.34, 0.044, 0.115, grain_r, 760)?;
            world.add_grain_set(gs);
            camera.target = Vec3::new(0.0, 0.12, 0.0);
            camera.distance = 0.78;
            camera.yaw = 0.55;
            camera.pitch = 0.30;
        }
        GranularPreset::DampSand => {
            let mut dry = GrainSet::made_of("dry-sand")?;
            dry.set_moisture(0.0)?;
            dry.substeps = 4;
            dry.iterations = 5;
            dry.containers.push(GrainContainer::Floor {
                y: 0.0,
                friction: 0.75,
            });
            fill_cylinder_mold(&mut dry, -0.21, 0.0, 0.008, 0.082, 0.16, 480)?;
            world.add_grain_set(dry);

            let mut damp = GrainSet::made_of("wet-sand")?;
            damp.set_moisture(moisture)?;
            damp.substeps = 4;
            damp.iterations = 5;
            damp.containers.push(GrainContainer::Floor {
                y: 0.0,
                friction: 0.85,
            });
            fill_cylinder_mold(&mut damp, 0.21, 0.0, 0.008, 0.082, 0.16, 480)?;
            world.add_grain_set(damp);

            camera.target = Vec3::new(0.0, 0.09, 0.0);
            camera.distance = 0.96;
            camera.yaw = 0.22;
            camera.pitch = 0.34;
        }
        GranularPreset::BeachWalk => {
            let mut field =
                GroundField::made_of(material.id(), 64, 64, 0.06, -1.92, -1.92, 0.08, 0.0)?;
            field.moisture = moisture;
            initial_field_volume = field.total_volume();
            world.add_ground_field(field);

            let settings = CharacterSettings {
                walk_speed: 1.05,
                ..CharacterSettings::default()
            };
            walker = Some(CharacterController::new(
                Vec3::new(-1.15, 0.12, 0.85),
                settings,
            )?);

            camera.target = Vec3::new(0.0, 0.28, 0.0);
            camera.distance = 4.1;
            camera.yaw = 0.58;
            camera.pitch = 0.56;
        }
        GranularPreset::BallCrater => {
            let mut gs = GrainSet::made_of(material.id())?;
            gs.set_moisture(moisture)?;
            gs.substeps = 4;
            gs.iterations = 4;
            let grain_r = 0.0086;
            gs.grain_diameter = grain_r * 2.0;
            gs.containers.push(GrainContainer::Box {
                min: Vec3::new(-0.22, 0.0, -0.22),
                max: Vec3::new(0.22, 0.80, 0.22),
                friction: 0.72,
                open_top: true,
            });
            fill_sand_bed(&mut gs, -0.205, 0.205, -0.205, 0.205, grain_r, 5)?;
            world.add_grain_set(gs);

            let mut ball = RigidBody::new_sphere(3.6, 0.048, Vec3::new(0.0, 0.34, 0.0))?;
            ball.restitution = 0.05;
            ball.friction = 0.55;
            world.bodies.push(ball);
            world.ground = Some(simbiguity_physics::constraints::Ground {
                y: 0.0,
                restitution: 0.05,
                friction: 0.7,
            });

            camera.target = Vec3::new(0.0, 0.08, 0.0);
            camera.distance = 0.82;
            camera.yaw = 0.65;
            camera.pitch = 0.48;
        }
    }

    Ok(BuiltPreset {
        world,
        camera,
        walker,
        initial_field_volume,
    })
}

/// Populates static scenery nodes and preset-specific meshes (glass hourglass,
/// brass funnel, or dynamic beach height-field mesh). Returns `(glass, funnel, ground_field)`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn add_preset_scenery(
    scene: &mut Scene,
    world: &World,
    preset: GranularPreset,
    material: GranularMaterialKind,
    moisture: f64,
    cuboid_mesh: MeshId,
    cylinder_mesh: MeshId,
) -> (Option<MeshId>, Option<MeshId>, Option<MeshId>) {
    let mut glass_mesh = None;
    let mut funnel_mesh = None;
    let mut ground_field_mesh = None;

    use simbiguity_render::{catalog_material, Finish};
    match preset {
        GranularPreset::Hourglass => {
            scene.add_node(
                cuboid_mesh,
                Mat4::translation(Vec3::new(0.0, -0.02, 0.0))
                    * Mat4::scale(Vec3::new(2.0, 0.04, 2.0)),
                catalog_material("walnut", Finish::Raw, 0.0, 1).with_roughness(0.62),
            );
            let wood = catalog_material("oak", Finish::Varnished, 0.0, 2).with_roughness(0.48);
            let brass = catalog_material("brass", Finish::Polished, 0.0, 3).with_roughness(0.28);
            scene.add_node(
                cylinder_mesh,
                Mat4::translation(Vec3::new(0.0, 0.022, 0.0))
                    * Mat4::scale(Vec3::new(0.155, 0.036, 0.155)),
                wood,
            );
            scene.add_node(
                cylinder_mesh,
                Mat4::translation(Vec3::new(0.0, 0.498, 0.0))
                    * Mat4::scale(Vec3::new(0.155, 0.036, 0.155)),
                wood,
            );
            for k in 0..3 {
                let ang = (k as f64) * 2.0 * PI / 3.0 + 0.45;
                let x = 0.138 * cos(ang);
                let z = 0.138 * sin(ang);
                scene.add_node(
                    cylinder_mesh,
                    Mat4::translation(Vec3::new(x, 0.26, z))
                        * Mat4::scale(Vec3::new(0.008, 0.455, 0.008)),
                    brass,
                );
            }
            let profile = [
                (0.04, 0.108),
                (0.115, 0.108),
                (0.252, 0.034),
                (0.268, 0.034),
                (0.405, 0.108),
                (0.48, 0.108),
            ];
            let glass_id = scene.add_mesh(lathe_mesh(&profile, 28));
            glass_mesh = Some(glass_id);
            let glass = catalog_material("glass", Finish::Raw, 0.0, 4)
                .with_transmission(0.0)
                .with_roughness(0.12)
                .with_alpha(0.22);
            scene.add_node(glass_id, Mat4::IDENTITY, glass);
        }
        GranularPreset::SandPile => {
            scene.add_node(
                cuboid_mesh,
                Mat4::translation(Vec3::new(0.0, -0.02, 0.0))
                    * Mat4::scale(Vec3::new(2.2, 0.04, 2.2)),
                catalog_material("slate", Finish::Raw, 0.0, 5).with_roughness(0.58),
            );
            let profile = [(0.145, 0.046), (0.36, 0.127)];
            let funnel_id = scene.add_mesh(lathe_mesh(&profile, 28));
            funnel_mesh = Some(funnel_id);
            scene.add_node(
                funnel_id,
                Mat4::IDENTITY,
                catalog_material("brass", Finish::Raw, 0.0, 6).with_roughness(0.34),
            );
        }
        GranularPreset::DampSand => {
            scene.add_node(
                cuboid_mesh,
                Mat4::translation(Vec3::new(0.0, -0.02, 0.0))
                    * Mat4::scale(Vec3::new(2.4, 0.04, 1.8)),
                catalog_material("slate", Finish::Raw, 0.0, 7).with_roughness(0.55),
            );
            scene.add_node(
                cuboid_mesh,
                Mat4::translation(Vec3::new(0.0, 0.002, 0.0))
                    * Mat4::scale(Vec3::new(0.008, 0.004, 0.45)),
                catalog_material("concrete", Finish::Raw, 0.0, 8).with_roughness(0.4),
            );
        }
        GranularPreset::BeachWalk => {
            scene.add_node(
                cuboid_mesh,
                Mat4::translation(Vec3::new(0.0, 0.02, -2.95))
                    * Mat4::scale(Vec3::new(6.0, 0.04, 2.2)),
                catalog_material("water", Finish::Raw, 0.0, 9)
                    .with_transmission(0.0)
                    .with_tint([0.14, 0.48, 0.64])
                    .with_roughness(0.14),
            );
            let mut m = Mesh::default();
            if let Some(gf) = world.ground_fields.first() {
                write_ground_field_mesh(gf, &mut m);
            }
            let gf_id = scene.add_mesh(m);
            scene.dynamic_meshes.push(gf_id);
            ground_field_mesh = Some(gf_id);
            let beach_mat =
                granular_catalog_material(Some(material.id()), moisture, 1).with_roughness(0.90);
            scene.add_node(gf_id, Mat4::IDENTITY, beach_mat);
        }
        GranularPreset::BallCrater => {
            scene.add_node(
                cuboid_mesh,
                Mat4::translation(Vec3::new(0.0, -0.02, 0.0))
                    * Mat4::scale(Vec3::new(2.2, 0.04, 2.2)),
                catalog_material("slate", Finish::Raw, 0.0, 10).with_roughness(0.58),
            );
            let oak = catalog_material("oak", Finish::Raw, 0.0, 11).with_roughness(0.55);
            let wall_h = 0.09;
            let wall_t = 0.018;
            let span = 0.476;
            for &z in &[-0.229, 0.229] {
                scene.add_node(
                    cuboid_mesh,
                    Mat4::translation(Vec3::new(0.0, wall_h * 0.5, z))
                        * Mat4::scale(Vec3::new(span, wall_h, wall_t)),
                    oak,
                );
            }
            for &x in &[-0.229, 0.229] {
                scene.add_node(
                    cuboid_mesh,
                    Mat4::translation(Vec3::new(x, wall_h * 0.5, 0.0))
                        * Mat4::scale(Vec3::new(wall_t, wall_h, span)),
                    oak,
                );
            }
        }
    }

    (glass_mesh, funnel_mesh, ground_field_mesh)
}

/// Builds a surface-of-revolution mesh from `(y, radius)` profile rings.
pub(crate) fn lathe_mesh(profile: &[(f64, f64)], segments: usize) -> Mesh {
    let rings = profile.len();
    if rings < 2 || segments < 3 {
        return Mesh::default();
    }
    let mut vertices = Vec::with_capacity(rings * segments * 6);
    let mut indices = Vec::with_capacity((rings - 1) * segments * 6);

    for (ri, &(y, rad)) in profile.iter().enumerate() {
        let (y_prev, r_prev) = profile[ri.saturating_sub(1)];
        let (y_next, r_next) = profile[(ri + 1).min(rings - 1)];
        let dy = y_next - y_prev;
        let dr = r_next - r_prev;
        let len = sqrt(dy * dy + dr * dr).max(1e-9);
        let nr = dy / len;
        let ny = -dr / len;

        for s in 0..segments {
            let a = (s as f64) * 2.0 * PI / (segments as f64);
            let ca = cos(a);
            let sa = sin(a);
            vertices.extend_from_slice(&[
                (rad * ca) as f32,
                y as f32,
                (rad * sa) as f32,
                (nr * ca) as f32,
                ny as f32,
                (nr * sa) as f32,
            ]);
        }
    }

    for ri in 0..(rings - 1) {
        let r0 = (ri * segments) as u32;
        let r1 = ((ri + 1) * segments) as u32;
        for s in 0..segments {
            let s0 = s as u32;
            let s1 = ((s + 1) % segments) as u32;
            let a = r0 + s0;
            let b = r0 + s1;
            let c = r1 + s0;
            let d = r1 + s1;
            indices.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }

    Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    }
}

/// Packs grains deterministically into the upper bulb of an hourglass.
fn fill_hourglass_upper(
    gs: &mut GrainSet,
    neck_y: f64,
    neck_r: f64,
    bulb_r: f64,
    half_h: f64,
    cone_h: f64,
    grain_r: f64,
) -> Result<(), PhysicsError> {
    let step = grain_r * 2.02;
    let mut y = neck_y + grain_r * 2.2;
    let y_max = neck_y + half_h - grain_r * 2.0;
    let mut layer = 0u32;
    let mut count = 0usize;
    while y <= y_max && count < 780 {
        let dy = y - neck_y;
        let wall_r = if dy >= cone_h {
            bulb_r
        } else {
            neck_r + (bulb_r - neck_r) * (dy / cone_h)
        };
        let fill_r = (wall_r - grain_r * 1.8).max(0.0);
        let rings = (fill_r / step) as i32;
        let shift = if layer % 2 == 0 { 0.0 } else { 0.5 * step };
        for iz in -rings..=rings {
            for ix in -rings..=rings {
                if count >= 780 {
                    break;
                }
                let x = (ix as f64) * step + shift;
                let z = (iz as f64) * step + shift;
                if x * x + z * z <= fill_r * fill_r {
                    let h = hash_u32(count as u32);
                    let jx = (((h & 0xff) as f64) / 255.0 - 0.5) * grain_r * 0.25;
                    let jz = ((((h >> 8) & 0xff) as f64) / 255.0 - 0.5) * grain_r * 0.25;
                    gs.add_grain(Vec3::new(x + jx, y, z + jz), Vec3::ZERO, grain_r)?;
                    count += 1;
                }
            }
        }
        y += step * 0.88;
        layer += 1;
    }
    Ok(())
}

/// Packs grains deterministically inside a conical pouring funnel.
#[allow(clippy::too_many_arguments)]
fn fill_funnel(
    gs: &mut GrainSet,
    cx: f64,
    cz: f64,
    y_bot: f64,
    y_top: f64,
    r_bot: f64,
    r_top: f64,
    grain_r: f64,
    max_grains: usize,
) -> Result<(), PhysicsError> {
    let step = grain_r * 2.02;
    let mut y = y_bot;
    let mut layer = 0u32;
    let mut count = 0usize;
    while y <= y_top && count < max_grains {
        let t = ((y - y_bot) / (y_top - y_bot).max(1e-6)).clamp(0.0, 1.0);
        let fill_r = (r_bot + (r_top - r_bot) * t - grain_r * 1.6).max(0.0);
        let rings = (fill_r / step) as i32;
        let shift = if layer % 2 == 0 { 0.0 } else { 0.5 * step };
        for iz in -rings..=rings {
            for ix in -rings..=rings {
                if count >= max_grains {
                    break;
                }
                let x = (ix as f64) * step + shift;
                let z = (iz as f64) * step + shift;
                if x * x + z * z <= fill_r * fill_r {
                    let h = hash_u32(count as u32);
                    let jx = (((h & 0xff) as f64) / 255.0 - 0.5) * grain_r * 0.22;
                    let jz = ((((h >> 8) & 0xff) as f64) / 255.0 - 0.5) * grain_r * 0.22;
                    gs.add_grain(Vec3::new(cx + x + jx, y, cz + z + jz), Vec3::ZERO, grain_r)?;
                    count += 1;
                }
            }
        }
        y += step * 0.88;
        layer += 1;
    }
    Ok(())
}

/// Packs grains into an upright cylinder (like lifting a beach bucket off a sandcastle).
fn fill_cylinder_mold(
    gs: &mut GrainSet,
    cx: f64,
    cz: f64,
    grain_r: f64,
    cyl_r: f64,
    cyl_h: f64,
    max_grains: usize,
) -> Result<(), PhysicsError> {
    let step_x = grain_r * 2.08;
    let step_z = step_x * 0.866_025_4;
    let mut y = grain_r * 1.01;
    let mut layer = 0u32;
    let mut count = 0usize;
    while y <= cyl_h && count < max_grains {
        let nz = (cyl_r / step_z) as i32 + 1;
        let nx = (cyl_r / step_x) as i32 + 1;
        let lx = if layer % 2 == 0 { 0.0 } else { 0.5 * step_x };
        let lz = if layer % 2 == 0 { 0.0 } else { 0.333 * step_z };
        for iz in -nz..=nz {
            let row_x = if iz.rem_euclid(2) == 0 {
                0.0
            } else {
                0.5 * step_x
            };
            for ix in -nx..=nx {
                if count >= max_grains {
                    break;
                }
                let x = (ix as f64) * step_x + row_x + lx;
                let z = (iz as f64) * step_z + lz;
                if x * x + z * z <= cyl_r * cyl_r {
                    let h = hash_u32(count as u32);
                    let jx = (((h & 0xff) as f64) / 255.0 - 0.5) * grain_r * 0.22;
                    let jz = ((((h >> 8) & 0xff) as f64) / 255.0 - 0.5) * grain_r * 0.22;
                    gs.add_grain(Vec3::new(cx + x + jx, y, cz + z + jz), Vec3::ZERO, grain_r)?;
                    count += 1;
                }
            }
        }
        y += grain_r * 1.82;
        layer += 1;
    }
    Ok(())
}

/// Fills a flat sandbox bed of `layers` stacked layers for the Ball Crater preset.
fn fill_sand_bed(
    gs: &mut GrainSet,
    x0: f64,
    x1: f64,
    z0: f64,
    z1: f64,
    grain_r: f64,
    layers: usize,
) -> Result<(), PhysicsError> {
    let step = grain_r * 2.04;
    let mut count = 0u32;
    for l in 0..layers {
        let y = grain_r * 1.05 + (l as f64) * step * 0.88;
        let shift = if l % 2 == 0 { 0.0 } else { 0.5 * step };
        let mut z = z0 + grain_r + shift;
        while z <= z1 - grain_r {
            let mut x = x0 + grain_r + shift;
            while x <= x1 - grain_r {
                if count < 760 {
                    let h = hash_u32(count);
                    let jx = (((h & 0xff) as f64) / 255.0 - 0.5) * grain_r * 0.2;
                    let jz = ((((h >> 8) & 0xff) as f64) / 255.0 - 0.5) * grain_r * 0.2;
                    gs.add_grain(Vec3::new(x + jx, y, z + jz), Vec3::ZERO, grain_r)?;
                    count += 1;
                }
                x += step;
            }
            z += step;
        }
    }
    Ok(())
}

/// Simple deterministic integer hash for grain jitter.
#[inline]
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}
