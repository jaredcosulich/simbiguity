//! Unit tests for live local reflection probes: time-sliced 1-face/frame
//! capture, box influence blending, parallax correction, solid-obstacle
//! nudging, automatic room/level placement, and GPU command encoding.

use simbiguity_geometry::Aabb;
use simbiguity_math::{Mat4, Vec3};

use super::*;
use crate::commands::{Command, CommandBuffer};
use crate::mesh::Mesh;
use crate::portals::Level;
use crate::probes::GiScene;
use crate::scene::{LightSource, Material, Scene};

/// `box_influence_weight` returns 1.0 anywhere inside the probe box, fades
/// smoothly via Hermite smoothstep outside the box over `blend_distance`, and
/// reaches 0.0 beyond `blend_distance`.
#[test]
fn box_influence_weight_full_inside_and_smooth_outside() {
    let bmin = Vec3::new(-2.0, 0.0, -2.0);
    let bmax = Vec3::new(2.0, 3.0, 2.0);
    assert_eq!(
        box_influence_weight(Vec3::new(0.0, 1.0, 0.0), bmin, bmax, 1.0),
        1.0
    );
    assert_eq!(
        box_influence_weight(Vec3::new(2.0, 0.0, -2.0), bmin, bmax, 1.0),
        1.0
    );
    let half = box_influence_weight(Vec3::new(2.5, 1.0, 0.0), bmin, bmax, 1.0);
    assert!(
        (half - 0.5).abs() < 1e-6,
        "half-blend should be 0.5, got {half}"
    );
    let far = box_influence_weight(Vec3::new(3.5, 1.0, 0.0), bmin, bmax, 1.0);
    assert_eq!(far, 0.0);
}

/// Time-sliced `capture_one_face` captures strictly one cube face per call,
/// stays unready for faces 0..5, becomes ready and prefilters on face 5, and
/// bumps `version` on every subsequent single-face update.
#[test]
fn time_sliced_capture_updates_one_face_per_frame_and_readies_after_six() {
    let spec = ReflectionProbeSpec::from_bounds(&Aabb {
        min: Vec3::new(-2.0, 0.0, -2.0),
        max: Vec3::new(2.0, 3.0, 2.0),
    });
    let mut rp = ReflectionProbes::from_specs_sized(&[spec], 8, 16);
    assert_eq!(rp.len(), 1);
    assert!(!rp.is_empty());
    assert_eq!(rp.version(), 0);
    assert!(!rp.probes()[0].is_ready());
    assert_eq!(rp.uniforms().params[0], 0.0);

    for step in 0..5 {
        assert_eq!(rp.probes()[0].next_face(), step);
        assert!(!rp.capture_one_face(|_, _| [10.0, 20.0, 30.0]));
        assert!(!rp.probes()[0].is_ready());
        assert_eq!(rp.version(), 0);
    }
    assert_eq!(rp.probes()[0].next_face(), 5);
    assert!(rp.capture_one_face(|_, _| [10.0, 20.0, 30.0]));
    assert!(rp.probes()[0].is_ready());
    assert_eq!(rp.probes()[0].next_face(), 0);
    assert_eq!(rp.version(), 1);
    assert_eq!(rp.uniforms().params[0], 1.0);
    assert_eq!(rp.uniforms().box_min[0][3], 1.0);

    let (col, cov) = rp.sample(Vec3::new(0.0, 1.0, 0.0), Vec3::Y, 0.0);
    assert_eq!(cov, 1.0);
    assert!((col[0] - 10.0).abs() < 0.2 && (col[2] - 30.0).abs() < 0.5);

    // Subsequent time-sliced refresh bumps version on each face once ready.
    assert!(rp.capture_one_face(|_, _| [10.0, 20.0, 30.0]));
    assert_eq!(rp.version(), 2);
}

/// Multi-probe `sample` blends overlapping probes smoothly by inner priority
/// and outer fade weight, while empty or degenerate queries return zero cleanly.
#[test]
fn multi_probe_blending_and_empty_probe_guards() {
    let mut empty = ReflectionProbes::from_specs(&[]);
    assert!(empty.is_empty());
    assert!(!empty.capture_one_face(|_, _| [1.0; 3]));
    assert_eq!(empty.sample(Vec3::ZERO, Vec3::Y, 0.0), ([0.0; 3], 0.0));
    empty.prefilter_probe(99);

    let left = ReflectionProbeSpec {
        position: Vec3::new(-2.0, 1.5, 0.0),
        box_min: Vec3::new(-4.0, 0.0, -2.0),
        box_max: Vec3::new(0.5, 3.0, 2.0),
        blend_distance: 1.0,
    };
    let right = ReflectionProbeSpec {
        position: Vec3::new(2.0, 1.5, 0.0),
        box_min: Vec3::new(-0.5, 0.0, -2.0),
        box_max: Vec3::new(4.0, 3.0, 2.0),
        blend_distance: 1.0,
    };
    let mut rp = ReflectionProbes::from_specs_sized(&[left, right], 8, 16);
    rp.capture_all(|origin, _| {
        if origin.x < 0.0 {
            [100.0, 0.0, 0.0]
        } else {
            [0.0, 0.0, 100.0]
        }
    });
    assert_eq!(rp.atlas_size(), (28, 56));
    assert!(!rp.texels().is_empty());

    let (c_left, w_left) = rp.sample(Vec3::new(-2.0, 1.5, 0.0), Vec3::Y, 0.2);
    let (c_mid, w_mid) = rp.sample(Vec3::new(0.0, 1.5, 0.0), Vec3::Y, 0.2);
    let (c_right, w_right) = rp.sample(Vec3::new(2.0, 1.5, 0.0), Vec3::Y, 0.2);
    assert_eq!(w_left, 1.0);
    assert_eq!(w_mid, 1.0);
    assert_eq!(w_right, 1.0);
    assert!(c_left[0] > 90.0 && c_left[2] < 1.0);
    assert!(c_right[2] > 90.0 && c_right[0] < 1.0);
    assert!(c_mid[0] > 30.0 && c_mid[2] > 30.0);
    assert_eq!(rp.sample(Vec3::ZERO, Vec3::ZERO, 0.0), ([0.0; 3], 0.0));
    assert_eq!(
        rp.sample(Vec3::new(20.0, 1.5, 0.0), Vec3::Y, 0.0),
        ([0.0; 3], 0.0)
    );
}

/// `auto_for_bounds` splits elongated corridors into multiple overlapping
/// probes, `auto_for` nudges a probe trapped inside a central solid obstacle
/// cleanly out into free air, and `auto_for_level` places one probe per cell.
#[test]
fn auto_placement_splits_halls_nudges_out_of_solids_and_supports_levels() {
    let tiny = Aabb {
        min: Vec3::ZERO,
        max: Vec3::new(0.1, 0.1, 0.1),
    };
    assert!(ReflectionProbes::auto_for_bounds(&tiny).is_none());

    let hall = Aabb {
        min: Vec3::new(-10.0, 0.0, -2.0),
        max: Vec3::new(10.0, 3.0, 2.0),
    };
    let hall_rp = ReflectionProbes::auto_for_bounds(&hall).expect("hall probes");
    assert!(hall_rp.len() >= 2 && hall_rp.len() <= MAX_REFL_PROBES);

    // Room with a large solid central obstacle at the room centre so `auto_for`
    // must nudge the probe cleanly above the obstacle.
    let mut s = Scene::new();
    let cube = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let wall = Material::pbr([0.8, 0.75, 0.7], 0.85, 0.0);
    s.add_node(
        cube,
        Mat4::translation(Vec3::new(0.0, -0.05, 0.0)) * Mat4::scale(Vec3::new(6.0, 0.1, 6.0)),
        wall,
    );
    s.add_node(
        cube,
        Mat4::translation(Vec3::new(0.0, 3.05, 0.0)) * Mat4::scale(Vec3::new(6.0, 0.1, 6.0)),
        wall,
    );
    s.add_node(
        cube,
        Mat4::translation(Vec3::new(0.0, 1.5, 0.0)) * Mat4::scale(Vec3::new(1.2, 1.2, 1.2)),
        wall,
    );
    s.lights.push(LightSource::Point {
        position: Vec3::new(1.5, 2.5, 1.5),
        lumens: 1_600.0,
        range: 8.0,
        color: [1.0, 0.95, 0.9],
    });
    let rp = ReflectionProbes::auto_for(&s).expect("auto_for room");
    assert_eq!(rp.len(), 1);
    assert!(
        rp.probes()[0].spec.position.y > 2.1,
        "probe should be nudged above central obstacle (max.y = 2.1), got {:?}",
        rp.probes()[0].spec.position
    );

    // Multi-cell portal level places one probe per cell and captures via GI.
    let mut level = Level::new();
    level.add_cell(Aabb {
        min: Vec3::new(-3.0, 0.0, -3.0),
        max: Vec3::new(0.0, 3.0, 3.0),
    });
    level.add_cell(Aabb {
        min: Vec3::new(0.0, 0.0, -3.0),
        max: Vec3::new(3.0, 3.0, 3.0),
    });
    let mut lvl_rp = ReflectionProbes::auto_for_level(&s, &level).expect("level probes");
    assert_eq!(lvl_rp.len(), 2);
    let gi = GiScene::from_scene(&s);
    assert!(lvl_rp.capture_one_face_gi(&gi, &s));

    // `capture_all_gi` captures all 6 cube faces in one call and populates
    // the prefiltered pyramid with non-zero room lighting.
    let mut full_rp = ReflectionProbes::from_specs_sized(&[rp.probes()[0].spec], 16, 8);
    let v0 = full_rp.version();
    full_rp.capture_all_gi(&gi, &s);
    assert!(full_rp.version() > v0);
    assert_eq!(full_rp.probes()[0].captured_mask, 0b11_1111);
    let (rad, cov) = full_rp.sample(rp.probes()[0].spec.position, Vec3::Y, 0.25);
    assert!(cov > 0.9, "probe centre coverage should be ~1, got {cov}");
    assert!(
        rad[0] > 0.0 && rad[1] > 0.0 && rad[2] > 0.0,
        "capture_all_gi should capture non-zero lit wall radiance, got {rad:?}"
    );
}

/// `encode_face_capture_commands` emits cube target creation, face bind,
/// viewport, clear, `ViewProj`, scene callback, and target unbind.
#[test]
fn encode_face_capture_commands_emits_valid_gpu_face_pass() {
    let spec = ReflectionProbeSpec::from_bounds(&Aabb {
        min: Vec3::new(-2.0, 0.0, -2.0),
        max: Vec3::new(2.0, 3.0, 2.0),
    });
    let rp = ReflectionProbes::from_specs_sized(&[spec], 16, 16);
    let mut buf = CommandBuffer::new();
    let mut drew = 0usize;
    rp.encode_face_capture_commands(0, 3, 77, 50.0, &mut buf, |_| drew += 1);
    assert_eq!(drew, 1);
    let decoded = CommandBuffer::decode(buf.words()).expect("decode face capture");
    assert!(decoded.contains(&Command::BindCubeFace {
        target: 77,
        face: 3,
    }));
    assert!(decoded.contains(&Command::BindTarget(None)));
    // Out-of-bounds probe index is a safe no-op.
    let mut noop = CommandBuffer::new();
    rp.encode_face_capture_commands(9, 0, 77, 50.0, &mut noop, |_| drew += 1);
    assert_eq!(drew, 1);
    assert_eq!(noop.words().len(), 2);
}
