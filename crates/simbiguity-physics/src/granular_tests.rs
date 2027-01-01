//! Acceptance and unit tests for granular materials ([`crate::granular`]) and
//! deformable height-field ground ([`crate::ground_field`]).

use core::f64::consts::PI;

use simbiguity_math::float::{cos, sin};
use simbiguity_math::{Quat, Vec3};

use crate::character::{CharacterController, CharacterInput, CharacterSettings};
use crate::constraints::Ground;
use crate::granular::{GrainContainer, GrainSet, OrificeFlowMeter};
use crate::ground_field::{GroundField, Pose};
use crate::rigid::{RigidBody, Shape};
use crate::world::World;

const G: f64 = 9.80665;
const GRAVITY: Vec3 = Vec3::new(0.0, -G, 0.0);

fn det_hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

/// Pouring 5 000 dry quartz sand grains (`μ = 0.67`) from a rising nozzle onto
/// a rough flat floor builds a cone whose static angle of repose is `34° ± 3°`.
#[test]
fn poured_dry_sand_angle_of_repose() {
    let mut gs = GrainSet::made_of("dry-sand").unwrap();
    assert!((gs.friction - 0.67).abs() < 1e-9);
    gs.substeps = 3;
    gs.iterations = 8;
    gs.containers.push(GrainContainer::Floor {
        y: 0.0,
        friction: 0.90,
    });

    let r = 0.005;
    let total_grains = 5_000usize;
    let dt = 1.0 / 60.0;

    // Pour continuously from just above the growing apex (ASTM C1444 method)
    // using a compact 37-grain flat hex disk per burst so grains settle gently
    // onto the growing cone without runaway nozzle height or overlaps.
    let mut ring_offsets: alloc::vec::Vec<(f64, f64)> = alloc::vec::Vec::with_capacity(37);
    for q in -3_i32..=3 {
        for r_ax in -3_i32..=3 {
            if (q + r_ax).abs() <= 3 {
                let ox = (q as f64) + 0.5 * (r_ax as f64);
                let oz = (r_ax as f64) * 0.866_025_4;
                ring_offsets.push((ox, oz));
            }
        }
    }
    assert_eq!(ring_offsets.len(), 37);

    let mut spawned = 0usize;
    let mut step = 0u32;
    let batch = ring_offsets.len();
    while spawned < total_grains {
        // Keep nozzle just above the highest grain in the spout column.
        let spout_top_y = gs
            .positions
            .iter()
            .filter(|p| p.x * p.x + p.z * p.z < (7.5 * r) * (7.5 * r))
            .map(|p| p.y)
            .fold(0.0_f64, f64::max);
        let nozzle_y = spout_top_y + 2.05 * r;
        let to_add = batch.min(total_grains - spawned);
        let rot = (step as f64) * 0.73;
        let cr = cos(rot);
        let sr = sin(rot);
        let spacing = 2.06 * r;
        for (k, &(ox, oz)) in ring_offsets.iter().enumerate().take(to_add) {
            let rx = (ox * cr - oz * sr) * spacing;
            let rz = (ox * sr + oz * cr) * spacing;
            let h = det_hash((spawned + k) as u32);
            let jx = (((h & 0xff) as f64) / 255.0 - 0.5) * 0.04 * r;
            let jz = ((((h >> 8) & 0xff) as f64) / 255.0 - 0.5) * 0.04 * r;
            let pos = Vec3::new(rx + jx, nozzle_y, rz + jz);
            gs.add_grain(pos, Vec3::new(0.0, -0.02, 0.0), r).unwrap();
        }
        spawned += to_add;
        for _ in 0..3 {
            gs.step(dt, GRAVITY).unwrap();
            step += 1;
        }
    }

    // Settle for 1.5 s after pouring stops.
    for _ in 0..90 {
        gs.step(dt, GRAVITY).unwrap();
        step += 1;
    }
    assert_eq!(gs.len(), total_grains);
    assert!(step >= 100);

    let apex_y = gs.positions.iter().map(|p| p.y).fold(0.0_f64, f64::max);
    let mut rs: alloc::vec::Vec<f64> = gs
        .positions
        .iter()
        .map(|p| (p.x * p.x + p.z * p.z).sqrt())
        .collect();
    rs.sort_by(f64::total_cmp);
    let r95 = rs[rs.len() * 95 / 100];
    let angle_deg = gs.measure_angle_of_repose(0.0, 0.0) * 180.0 / PI;
    assert!(
        (angle_deg - 34.0).abs() <= 3.0,
        "poured dry sand angle of repose = {angle_deg:.2} deg (apex={apex_y:.4}, r95={r95:.4}, expected 34 +/- 3 deg)"
    );
}

/// Dry quartz sand (`C = 0.58`, `ρ_b = 1500 kg/m³`, `d = 1 mm`, `k = 1.5`)
/// discharging through a circular `D = 10 mm` orifice matches Beverloo's law
/// `W = C · ρ_b · √g · (D − k·d)^(5/2) ≈ 0.0182 kg/s` within `±10%`.
#[test]
fn beverloo_flow_rate() {
    let d_orifice = 0.010; // 10 mm
    let d_grain = 0.001; // 1 mm
    let r = d_grain * 0.5;
    let silo_r = 0.013; // 26 mm inner diameter (2.6 * D, Beverloo wide-silo regime)
    let y_orifice = 0.0;

    let mut gs = GrainSet::made_of("dry-sand").unwrap();
    gs.substeps = 3;
    gs.iterations = 4;
    // Start with the bottom hatch closed so the packed column settles into
    // Janssen static equilibrium before the orifice opens.
    gs.containers.push(GrainContainer::Silo {
        center_x: 0.0,
        center_z: 0.0,
        radius: silo_r,
        y_min: y_orifice,
        y_max: 0.06,
        orifice_radius: 0.0,
        lip_thickness: d_grain * 0.1,
        friction: 0.50,
        open_top: true,
    });
    gs.flow_meter = Some(OrificeFlowMeter::new(y_orifice, 0.0, 0.0, d_orifice));

    // Pack cylindrical column of 1 mm dry sand grains above the orifice in
    // touching staggered hex layers (φ ≈ 0.58, zero vertical air gap).
    let step_x = d_grain * 1.12;
    let step_z = step_x * 0.866_025_4;
    let mut y = y_orifice + r * 1.02;
    let mut layer = 0u32;
    let mut id = 0u32;
    while y <= 0.028 {
        let fill_r = silo_r - r * 1.15;
        let nz = (fill_r / step_z) as i32 + 1;
        let nx = (fill_r / step_x) as i32 + 1;
        let lx = if layer % 2 == 0 { 0.0 } else { 0.5 * step_x };
        let lz = if layer % 2 == 0 { 0.0 } else { 0.333 * step_z };
        for iz in -nz..=nz {
            let row_x = if iz.rem_euclid(2) == 0 {
                0.0
            } else {
                0.5 * step_x
            };
            for ix in -nx..=nx {
                let x = (ix as f64) * step_x + row_x + lx;
                let z = (iz as f64) * step_z + lz;
                if x * x + z * z <= fill_r * fill_r {
                    let h = det_hash(id);
                    let jx = (((h & 0xff) as f64) / 255.0 - 0.5) * r * 0.08;
                    let jz = ((((h >> 8) & 0xff) as f64) / 255.0 - 0.5) * r * 0.08;
                    gs.add_grain(Vec3::new(x + jx, y, z + jz), Vec3::ZERO, r)
                        .unwrap();
                    id += 1;
                }
            }
        }
        y += d_grain * 0.79;
        layer += 1;
    }

    let dt = 1.0 / 180.0;
    // Settle the column gently with hatch closed, then zero residual settling velocity.
    for _ in 0..10 {
        gs.step(dt, GRAVITY).unwrap();
    }
    gs.velocities.fill(Vec3::ZERO);
    if let GrainContainer::Silo {
        ref mut orifice_radius,
        ..
    } = gs.containers[0]
    {
        *orifice_radius = d_orifice * 0.5;
    }
    gs.flow_meter.as_mut().unwrap().reset();

    // Let initial free-fall arch form (0.08 s), then measure over steady discharge window (0.15 s).
    for _ in 0..15 {
        gs.step(dt, GRAVITY).unwrap();
    }
    let m0 = gs.flow_meter.as_ref().unwrap().mass_passed_kg;
    let t0 = gs.flow_meter.as_ref().unwrap().elapsed_s;
    for _ in 0..27 {
        gs.step(dt, GRAVITY).unwrap();
    }
    let m1 = gs.flow_meter.as_ref().unwrap().mass_passed_kg;
    let t1 = gs.flow_meter.as_ref().unwrap().elapsed_s;

    let measured_kg_s = (m1 - m0) / (t1 - t0);
    let expected = 0.0182;
    let rel_err = (measured_kg_s - expected).abs() / expected;
    assert!(
        rel_err <= 0.10,
        "Beverloo flow rate = {measured_kg_s:.5} kg/s (expected {expected:.5} +/- 10%, rel_err = {:.2}%)",
        rel_err * 100.0
    );
}

/// Flow rate through a silo orifice stays steady (`≤ 5%` relative change) from
/// full column height (`H = 56 mm`) down to quarter-full height (`H = 14 mm`)
/// due to Janssen stress saturation and the Beverloo free-fall arch.
#[test]
fn flow_rate_independent_of_fill_height() {
    let measure_at_fill = |fill_height: f64| -> f64 {
        let d_orifice = 0.010;
        let d_grain = 0.001;
        let r = d_grain * 0.5;
        let silo_r = 0.013; // 26 mm wide-silo regime (2.6 * D)
        let y_orifice = 0.0;

        let mut gs = GrainSet::made_of("dry-sand").unwrap();
        gs.substeps = 3;
        gs.iterations = 4;
        gs.containers.push(GrainContainer::Silo {
            center_x: 0.0,
            center_z: 0.0,
            radius: silo_r,
            y_min: y_orifice,
            y_max: 0.08,
            orifice_radius: 0.0,
            lip_thickness: d_grain * 0.1,
            friction: 0.55,
            open_top: true,
        });
        gs.flow_meter = Some(OrificeFlowMeter::new(y_orifice, 0.0, 0.0, d_orifice));

        let step_x = d_grain * 1.12;
        let step_z = step_x * 0.866_025_4;
        let mut y = y_orifice + r * 1.02;
        let mut layer = 0u32;
        let mut id = 0u32;
        while y <= fill_height {
            let fill_r = silo_r - r * 1.15;
            let nz = (fill_r / step_z) as i32 + 1;
            let nx = (fill_r / step_x) as i32 + 1;
            let lx = if layer % 2 == 0 { 0.0 } else { 0.5 * step_x };
            let lz = if layer % 2 == 0 { 0.0 } else { 0.333 * step_z };
            for iz in -nz..=nz {
                let row_x = if iz.rem_euclid(2) == 0 {
                    0.0
                } else {
                    0.5 * step_x
                };
                for ix in -nx..=nx {
                    let x = (ix as f64) * step_x + row_x + lx;
                    let z = (iz as f64) * step_z + lz;
                    if x * x + z * z <= fill_r * fill_r {
                        let h = det_hash(id);
                        let jx = (((h & 0xff) as f64) / 255.0 - 0.5) * r * 0.08;
                        let jz = ((((h >> 8) & 0xff) as f64) / 255.0 - 0.5) * r * 0.08;
                        gs.add_grain(Vec3::new(x + jx, y, z + jz), Vec3::ZERO, r)
                            .unwrap();
                        id += 1;
                    }
                }
            }
            y += d_grain * 0.79;
            layer += 1;
        }

        let dt = 1.0 / 180.0;
        for _ in 0..10 {
            gs.step(dt, GRAVITY).unwrap();
        }
        gs.velocities.fill(Vec3::ZERO);
        if let GrainContainer::Silo {
            ref mut orifice_radius,
            ..
        } = gs.containers[0]
        {
            *orifice_radius = d_orifice * 0.5;
        }
        gs.flow_meter.as_mut().unwrap().reset();

        // Warm-up (free-fall arch forms), then measure steady discharge rate.
        for _ in 0..14 {
            gs.step(dt, GRAVITY).unwrap();
        }
        let m0 = gs.flow_meter.as_ref().unwrap().mass_passed_kg;
        let t0 = gs.flow_meter.as_ref().unwrap().elapsed_s;
        for _ in 0..20 {
            gs.step(dt, GRAVITY).unwrap();
        }
        let m1 = gs.flow_meter.as_ref().unwrap().mass_passed_kg;
        let t1 = gs.flow_meter.as_ref().unwrap().elapsed_s;
        (m1 - m0) / (t1 - t0)
    };

    let r_full = measure_at_fill(0.064);
    let r_quarter = measure_at_fill(0.016);
    let rel_change = (r_full - r_quarter).abs() / r_full.max(1e-12);
    assert!(
        rel_change <= 0.05,
        "fill-height flow change = {:.2}% (full={r_full:.5} kg/s, quarter={r_quarter:.5} kg/s, limit <= 5%)",
        rel_change * 100.0
    );
}

/// Grain count and total mass are conserved identically (zero drift) over 10 s
/// of active pouring and tumbling.
#[test]
fn granular_mass_conserved() {
    let mut gs = GrainSet::made_of("dry-sand").unwrap();
    gs.substeps = 2;
    gs.iterations = 3;
    gs.containers.push(GrainContainer::Hourglass {
        center_x: 0.0,
        center_z: 0.0,
        neck_y: 0.20,
        neck_radius: 0.025,
        bulb_radius: 0.10,
        half_height: 0.18,
        cone_height: 0.10,
        friction: 0.30,
    });

    let r = 0.008;
    for k in 0..250u32 {
        let layer = k / 25;
        let idx = k % 25;
        let ang = (idx as f64) * 2.0 * PI / 25.0;
        let rad = 0.02 + 0.05 * ((idx % 5) as f64) / 4.0;
        let y = 0.23 + (layer as f64) * (r * 2.1);
        gs.add_grain(Vec3::new(rad * cos(ang), y, rad * sin(ang)), Vec3::ZERO, r)
            .unwrap();
    }

    let initial_count = gs.len();
    let initial_mass = gs.total_mass();
    let dt = 1.0 / 60.0;
    for _ in 0..600 {
        gs.step(dt, GRAVITY).unwrap();
    }

    assert_eq!(gs.len(), initial_count);
    assert_eq!(gs.total_mass(), initial_mass);
    assert!(gs.positions.iter().all(|p| p.is_finite()));
}

/// Pressing footprints with [`GroundField::press`] and slumping rims with
/// [`GroundField::relax`] conserves total granular volume to `≤ 1e-9` relative.
#[test]
fn ground_field_volume_conserved_by_footprint() {
    let mut gf = GroundField::made_of("dry-sand", 64, 64, 0.05, -1.6, -1.6, 0.12, 0.0).unwrap();
    let v0 = gf.total_volume();

    let foot = Shape::Capsule {
        half_height: 0.09,
        r: 0.065,
    };
    let foot_rot = Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2);
    for step in 0..6 {
        let x = -0.8 + (step as f64) * 0.32;
        let z = if step % 2 == 0 { -0.12 } else { 0.12 };
        let displaced = gf.press(
            &foot,
            Pose::new(Vec3::new(x, 0.12 + 0.065 - 0.04, z), foot_rot),
        );
        assert!(displaced > 0.0);
        gf.relax(4);
    }

    let v1 = gf.total_volume();
    let rel_err = (v1 - v0).abs() / v0;
    assert!(
        rel_err <= 1e-9,
        "ground field relative volume error = {rel_err:.3e} (expected <= 1e-9)"
    );
}

/// Two identically initialized granular simulations produce bit-identical state
/// hashes (`xor == 0`); this same scenario is cross-checked against WASM in
/// `simbiguity-physics-wasm` and `site/demos/granular/granular.test.js`.
#[test]
fn granular_deterministic() {
    let run_once = || {
        let mut world = World::new();
        let mut gs = GrainSet::made_of("dry-sand").unwrap();
        gs.substeps = 3;
        gs.iterations = 4;
        gs.containers.push(GrainContainer::Box {
            min: Vec3::new(-0.15, 0.0, -0.15),
            max: Vec3::new(0.15, 0.50, 0.15),
            friction: 0.70,
            open_top: true,
        });
        let r = 0.009;
        for k in 0..120u32 {
            let x = -0.09 + ((k % 10) as f64) * 0.02;
            let z = -0.05 + (((k / 10) % 6) as f64) * 0.02;
            let y = 0.015 + ((k / 60) as f64) * 0.022;
            gs.add_grain(Vec3::new(x, y, z), Vec3::ZERO, r).unwrap();
        }
        world.add_grain_set(gs);
        let ball = RigidBody::new_sphere(1.5, 0.035, Vec3::new(0.0, 0.22, 0.0)).unwrap();
        world.bodies.push(ball);
        world.ground = Some(Ground {
            y: 0.0,
            restitution: 0.05,
            friction: 0.7,
        });
        for _ in 0..45 {
            world.step(1.0 / 60.0).unwrap();
        }
        world.grain_sets[0].state_hash()
    };

    let h1 = run_once();
    let h2 = run_once();
    assert_eq!(h1 ^ h2, 0, "granular simulation must be bit-deterministic");
}

/// Damp sand (`moisture > 0`) holds a noticeably steeper pile than identical
/// dry sand (`moisture = 0`), and slumps when dried out.
#[test]
fn damp_sand_holds_steeper_wall_than_dry_sand() {
    let run_cylinder = |moisture: f64| {
        let mut gs = GrainSet::made_of("dry-sand").unwrap();
        gs.set_moisture(moisture).unwrap();
        gs.substeps = 3;
        gs.iterations = 5;
        gs.containers.push(GrainContainer::Floor {
            y: 0.0,
            friction: 0.85,
        });
        let r = 0.008;
        let step = r * 2.02;
        let mut y = r * 1.05;
        let mut layer = 0u32;
        while y <= 0.14 {
            let shift = if layer % 2 == 0 { 0.0 } else { 0.5 * step };
            for iz in -4..=4 {
                for ix in -4..=4 {
                    let x = (ix as f64) * step + shift;
                    let z = (iz as f64) * step + shift;
                    if x * x + z * z <= 0.065 * 0.065 {
                        gs.add_grain(Vec3::new(x, y, z), Vec3::ZERO, r).unwrap();
                    }
                }
            }
            y += step * 0.86;
            layer += 1;
        }
        for _ in 0..75 {
            gs.step(1.0 / 60.0, GRAVITY).unwrap();
        }
        let max_y = gs.positions.iter().map(|p| p.y).fold(0.0_f64, f64::max);
        (gs, max_y)
    };

    let (_, dry_h) = run_cylinder(0.0);
    let (mut damp_gs, damp_h) = run_cylinder(0.45);
    assert!(
        damp_h > dry_h * 1.15,
        "damp sand tower (h={damp_h:.4}) should stand taller than dry sand (h={dry_h:.4})"
    );

    // Drying the damp sandcastle out causes it to slump lower.
    damp_gs.set_moisture(0.0).unwrap();
    for _ in 0..75 {
        damp_gs.step(1.0 / 60.0, GRAVITY).unwrap();
    }
    let dried_h = damp_gs
        .positions
        .iter()
        .map(|p| p.y)
        .fold(0.0_f64, f64::max);
    assert!(
        dried_h < damp_h - 0.005,
        "drying damp sand should make it slump (was {damp_h:.4}, now {dried_h:.4})"
    );
}

/// Two-way coupling with rigid bodies: a dropped steel ball craters the sand
/// bed and grains decelerate the ball compared with free-fall onto bare floor.
#[test]
fn dropped_ball_craters_pile_and_grains_push_ball() {
    let mut world = World::new();
    let mut gs = GrainSet::made_of("dry-sand").unwrap();
    gs.substeps = 4;
    gs.iterations = 4;
    gs.containers.push(GrainContainer::Box {
        min: Vec3::new(-0.18, 0.0, -0.18),
        max: Vec3::new(0.18, 0.60, 0.18),
        friction: 0.72,
        open_top: true,
    });
    let r = 0.009;
    let step = r * 2.04;
    for l in 0..4 {
        let y = r * 1.05 + (l as f64) * step * 0.88;
        let mut z = -0.15;
        while z <= 0.15 {
            let mut x = -0.15;
            while x <= 0.15 {
                gs.add_grain(Vec3::new(x, y, z), Vec3::ZERO, r).unwrap();
                x += step;
            }
            z += step;
        }
    }
    world.add_grain_set(gs);
    let ball = RigidBody::new_sphere(2.5, 0.045, Vec3::new(0.0, 0.28, 0.0)).unwrap();
    world.bodies.push(ball);
    world.ground = Some(Ground {
        y: 0.0,
        restitution: 0.05,
        friction: 0.7,
    });

    // Compare ball impact speed in sand vs bare floor at t = 0.22 s.
    let mut bare = World::new();
    bare.bodies
        .push(RigidBody::new_sphere(2.5, 0.045, Vec3::new(0.0, 0.28, 0.0)).unwrap());
    bare.ground = Some(Ground {
        y: 0.0,
        restitution: 0.05,
        friction: 0.7,
    });

    for _ in 0..14 {
        world.step(1.0 / 60.0).unwrap();
        bare.step(1.0 / 60.0).unwrap();
    }
    // Grains pushed the ball upward (higher y or slower downward velocity than bare fall).
    assert!(
        world.bodies[0].position.y > bare.bodies[0].position.y,
        "grains should slow and support the dropped ball: sand y={:.4} vs bare y={:.4}",
        world.bodies[0].position.y,
        bare.bodies[0].position.y
    );

    // Step to rest and confirm a radial crater formed under the ball.
    for _ in 0..40 {
        world.step(1.0 / 60.0).unwrap();
    }
    let rim_max_y = world.grain_sets[0]
        .positions
        .iter()
        .filter(|p| {
            let d = (p.x * p.x + p.z * p.z).sqrt();
            (0.05..=0.12).contains(&d)
        })
        .map(|p| p.y)
        .fold(0.0_f64, f64::max);
    assert!(
        rim_max_y > 0.055,
        "impact should raise crater rim (got {rim_max_y:.4})"
    );
}

/// Walking a [`CharacterController`] across a [`GroundField`] stamps visible
/// alternating footprints along the path while conserving total volume.
#[test]
fn character_walking_leaves_volume_conserving_footprints() {
    let mut gf = GroundField::made_of("dry-sand", 64, 64, 0.06, -1.92, -1.92, 0.10, 0.0).unwrap();
    let v0 = gf.total_volume();

    let mut walker =
        CharacterController::new(Vec3::new(-1.0, 0.12, 0.0), CharacterSettings::default()).unwrap();
    let input = CharacterInput {
        wish: Vec3::new(1.0, 0.0, 0.0),
    };
    let mut total_displaced = 0.0;
    for _ in 0..120 {
        total_displaced += walker
            .step_on_ground_field(&input, &[], &mut gf, 1.0 / 60.0)
            .unwrap();
    }

    assert!(walker.grounded);
    assert!(walker.position.x > 0.5, "walker should advance along +X");
    assert!(
        total_displaced > 1e-4,
        "walking should displace sand into footprints"
    );
    let min_h = gf.heights().iter().copied().fold(f64::INFINITY, f64::min);
    let max_h = gf
        .heights()
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(
        min_h < 0.08,
        "footprints should depress sand below 0.10 m (min={min_h:.4})"
    );
    assert!(
        max_h > 0.105,
        "footprints should raise rims above 0.10 m (max={max_h:.4})"
    );
    let rel_err = (gf.total_volume() - v0).abs() / v0;
    assert!(rel_err <= 1e-9, "volume error {rel_err:.3e} exceeds 1e-9");
}

/// Public granular and ground-field helper methods (flow-rate windowing,
/// Beverloo reference, surface friction, material lookup, grid queries,
/// rigid-body collision, and World registration) return physically consistent results.
#[test]
fn granular_and_ground_field_public_api_helpers_work() {
    use crate::granular::granular_material_info;

    // GrainSet helpers: surface_friction, beverloo_reference_rate, granular_material_info, recent_mass_flow_rate.
    let mut gs = GrainSet::made_of("dry-sand").unwrap();
    let sf = gs.surface_friction();
    assert_eq!(sf.0, Some("dry-sand"));
    assert!(sf.1 > 0.5);
    let ref_rate = gs.beverloo_reference_rate(0.010, 9.80665);
    assert!((ref_rate - 0.0182).abs() / 0.0182 < 0.05);
    let (repose, moisture, albedo) = granular_material_info("wet-sand").unwrap();
    assert!(repose > 0.7 && moisture > 0.2 && albedo[0] > 0.0);
    assert!(granular_material_info("not-a-material").is_none());

    let fm = OrificeFlowMeter::new(0.0, 0.0, 0.0, 0.010);
    assert_eq!(fm.recent_mass_flow_rate(0.5), 0.0);
    gs.flow_meter = Some(fm);
    gs.add_grain(Vec3::new(0.0, 0.004, 0.0), Vec3::new(0.0, -1.0, 0.0), 0.001)
        .unwrap();
    gs.add_grain(Vec3::new(0.0, 0.045, 0.0), Vec3::new(0.0, -1.0, 0.0), 0.001)
        .unwrap();
    for _ in 0..10 {
        gs.step(1.0 / 60.0, GRAVITY).unwrap();
    }
    let meter = gs.flow_meter.as_ref().unwrap();
    assert!(meter.recent_mass_flow_rate(0.5) > 0.0);

    // GroundField helpers: base_y, height_cell, cell_center, height_at, normal_at, collide_rigid_bodies, World::add_ground_field.
    let mut gf = GroundField::made_of("dry-sand", 16, 16, 0.1, -0.8, -0.8, 0.10, 0.0).unwrap();
    assert_eq!(gf.base_y(), 0.0);
    assert!((gf.height_cell(8, 8).unwrap() - 0.10).abs() < 1e-12);
    assert!(gf.height_cell(99, 99).is_none());
    let (cx, cz) = gf.cell_center(8, 8);
    assert!((gf.height_at(cx, cz).unwrap() - 0.10).abs() < 1e-12);
    assert!(gf.height_at(99.0, 99.0).is_none());
    let n = gf.normal_at(cx, cz);
    assert!(n.y > 0.99);

    let v0 = gf.total_volume();
    let mut ball = RigidBody::new_sphere(2.0, 0.08, Vec3::new(cx, 0.14, cz)).unwrap();
    ball.linear_velocity = Vec3::new(0.0, -1.5, 0.0);
    let mut bodies = [ball];
    let disp = gf.collide_rigid_bodies(&mut bodies);
    assert!(
        disp > 0.0,
        "falling rigid sphere should displace ground field"
    );
    assert!((gf.total_volume() - v0).abs() / v0 <= 1e-9);

    let mut world = World::new();
    let idx = world.add_ground_field(gf);
    assert_eq!(idx, crate::id::GroundFieldId(0));
    world.bodies.push(bodies[0].clone());
    world.step(1.0 / 60.0).unwrap();
    assert_eq!(world.ground_fields.len(), 1);
}

/// `sort_pairs_bottom_up` orders contact pairs by the lower grain's `y`
/// coordinate and breaks equal-height ties deterministically by `(a, b)`,
/// matching shock-propagation requirements across empty, single, and tied sets.
#[test]
fn sort_pairs_bottom_up_orders_by_lower_y_and_tie_breaks_by_indices() {
    use crate::granular::sort_pairs_bottom_up;

    let positions = [
        Vec3::new(0.0, 2.0, 0.0), // 0
        Vec3::new(0.0, 0.5, 0.0), // 1
        Vec3::new(0.0, 0.5, 0.0), // 2
        Vec3::new(0.0, 1.0, 0.0), // 3
        Vec3::new(0.0, 0.0, 0.0), // 4
    ];

    let mut empty: [(u32, u32); 0] = [];
    sort_pairs_bottom_up(&positions, &mut empty);
    assert!(empty.is_empty());

    let mut single = [(0u32, 3u32)];
    sort_pairs_bottom_up(&positions, &mut single);
    assert_eq!(single, [(0, 3)]);

    // Pairs with identical min-y (0.5): (2, 3), (1, 3), (1, 2), (0, 2), (0, 1)
    // Plus lowest min-y 0.0: (3, 4) and highest min-y 1.0: (0, 3).
    let mut pairs = [
        (0u32, 3u32), // min y = 1.0
        (2, 3),       // min y = 0.5
        (1, 3),       // min y = 0.5
        (3, 4),       // min y = 0.0
        (1, 2),       // min y = 0.5
        (0, 2),       // min y = 0.5
        (0, 1),       // min y = 0.5
    ];
    sort_pairs_bottom_up(&positions, &mut pairs);
    assert_eq!(
        pairs,
        [
            (3, 4), // min y = 0.0
            (0, 1), // min y = 0.5
            (0, 2), // min y = 0.5
            (1, 2), // min y = 0.5
            (1, 3), // min y = 0.5
            (2, 3), // min y = 0.5
            (0, 3), // min y = 1.0
        ]
    );
}
