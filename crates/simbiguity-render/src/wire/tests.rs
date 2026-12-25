//! Unit tests for the scene-wire format (`SceneWriter`, `SceneMirror`,
//! `wire_asset_payload_bytes`, delta compression, error handling, and
//! command-buffer bit-identity).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{Mat4, Vec3};

use crate::camera::{FirstPersonCamera, OrbitCamera};
use crate::clipmap::{Clipmap, ClipmapConfig, FlatHeightfield};
use crate::clouds::CloudLayer;
use crate::commands::CommandBuffer;
use crate::frame::{encode_frame, FrameBuf};
use crate::ibl::{Sh9, SkyIbl};
use crate::media::Atmosphere;
use crate::mesh::Mesh;
use crate::ocean::{OceanDetail, OceanLayer};
use crate::scene::{
    GrassLayer, Instances, LightShape, LightSource, Material, MeshId, Scene, TextureId,
};
use crate::shadow::Shadow;
use crate::{
    wire_asset_payload_bytes, Look, SceneMirror, SceneWriter, WireCamera, WireError, WIRE_MAGIC,
    WIRE_VERSION,
};

fn build_rich_test_scene() -> Scene {
    let mut scene = Scene::new();
    Look::realistic().apply_to_scene(&mut scene);

    let box_id = scene.add_mesh(Mesh::cuboid(Vec3::new(1.5, 1.0, 2.0)));
    let sphere_id = scene.add_mesh(Mesh::sphere(0.75, 12, 8));

    let mut pbr = Material::pbr([0.72, 0.35, 0.22], 0.42, 0.15);
    pbr.clearcoat = 0.25;
    pbr.double_sided = true;
    scene.add_node(box_id, Mat4::IDENTITY, pbr);

    let sphere_node_id = scene.add_node(
        sphere_id,
        Mat4::translation(Vec3::new(2.2, 0.8, -1.0)),
        Material::pbr([0.2, 0.65, 0.85], 0.25, 0.8),
    );
    scene.nodes[sphere_node_id.0].pick = Some(42);

    scene.instances.push(Instances {
        mesh: sphere_id,
        material: Material::lit([0.9, 0.85, 0.4]),
        scale: 0.2,
        offsets: vec![Vec3::new(-2.0, 0.5, 1.0), Vec3::new(0.0, 1.5, -2.0)],
    });

    scene.lights = vec![
        LightSource::Sun {
            direction: Vec3::new(0.4, 0.8, 0.4),
            lux: 75_000.0,
            color: [1.0, 0.96, 0.9],
        },
        LightSource::Point {
            position: Vec3::new(-2.0, 3.0, 2.0),
            lumens: 1200.0,
            range: 14.0,
            color: [1.0, 0.85, 0.6],
        },
        LightSource::Area {
            position: Vec3::new(0.0, 4.0, 0.0),
            shape: LightShape::Sphere { radius: 0.3 },
            lumens: 900.0,
            range: 10.0,
            color: [0.9, 0.95, 1.0],
            axis: Vec3::new(0.0, -1.0, 0.0),
            ies: None,
        },
    ];
    scene.shadows.push(Shadow {
        light: 0,
        size: 16.0,
    });
    scene.atmosphere = Some(Atmosphere::rayleigh_only(
        Vec3::new(0.4, 0.8, 0.4),
        [1.0, 0.96, 0.9],
        75_000.0,
    ));
    scene
}

/// Direct `encode_frame` and wire -> `SceneMirror` -> `encode_frame` emit
/// byte-identical command buffers across orbit + first-person cameras,
/// lighting, instances, atmosphere, terrain, and dynamic mesh edits.
#[test]
fn wire_round_trip_encodes_identical_commands() {
    let mut scene = build_rich_test_scene();
    scene.add_terrain(
        ClipmapConfig {
            grid_size: 16,
            levels: 2,
            base_spacing: 0.5,
            min_height: -1.0,
            max_height: 4.0,
        },
        Material::pbr([0.45, 0.5, 0.4], 0.85, 0.0),
    );
    if let Some(t) = scene.terrain.as_mut() {
        t.clipmap.update(0.0, 0.0, &FlatHeightfield { height: 0.0 });
    }

    let mut writer = SceneWriter::new();
    let mut mirror = SceneMirror::new();
    let mut wire = Vec::new();
    let mut direct_buf = FrameBuf::new();
    let mut mirror_buf = FrameBuf::new();
    let mut direct_out = CommandBuffer::new();
    let mut mirror_out = CommandBuffer::new();

    let mut orbit = OrbitCamera {
        target: Vec3::new(0.0, 0.5, 0.0),
        distance: 8.0,
        ..OrbitCamera::default()
    };
    let fp = FirstPersonCamera {
        position: Vec3::new(1.0, 1.6, 4.0),
        ..FirstPersonCamera::default()
    };

    for step in 0..6 {
        let cam: WireCamera = if step < 4 {
            orbit.orbit(0.18, if step % 2 == 0 { 0.05 } else { -0.04 });
            WireCamera::from(orbit)
        } else {
            WireCamera::from(fp)
        };
        if step == 2 {
            for v in scene.meshes[1].vertices.iter_mut().step_by(6) {
                *v += 0.15;
            }
            scene.nodes[1].transform = Mat4::translation(Vec3::new(2.5, 1.1, -0.5));
        }
        writer.write(&scene, &cam, &mut wire).expect("write wire");
        mirror.apply(&wire).expect("apply wire");

        encode_frame(&scene, &cam, 640, 480, &mut direct_buf, &mut direct_out);
        encode_frame(
            mirror.scene(),
            mirror.camera(),
            640,
            480,
            &mut mirror_buf,
            &mut mirror_out,
        );

        let differing = direct_out
            .words()
            .iter()
            .zip(mirror_out.words().iter())
            .filter(|(a, b)| a != b)
            .count()
            + direct_out.words().len().abs_diff(mirror_out.words().len());
        assert_eq!(
            differing, 0,
            "step {step}: wire mirror command buffer differed from direct encode_frame"
        );
    }
}

/// Moving only the camera emits 0 mesh/texture/atlas payload bytes, editing
/// a dynamic mesh resends only that mesh via `hash_f32_slice`, replacing a
/// static mesh resends only that mesh, and `reset` forces a full snapshot.
#[test]
fn wire_resends_only_changed_meshes() {
    let mut scene = build_rich_test_scene();
    scene.dynamic_meshes.push(MeshId(1));
    let mut writer = SceneWriter::new();
    let mut mirror = SceneMirror::new();
    let mut wire = Vec::new();
    let mut cam = OrbitCamera {
        target: Vec3::ZERO,
        distance: 6.0,
        ..OrbitCamera::default()
    };

    // Frame 0: full scene includes both meshes.
    writer
        .write(&scene, &WireCamera::Orbit(cam), &mut wire)
        .expect("frame 0");
    let full_payload = wire_asset_payload_bytes(&wire).expect("count payload");
    let mesh0_bytes = (scene.meshes[0].vertices.len()
        + scene.meshes[0].indices.len()
        + scene.meshes[0].surface.len())
        * 4;
    let mesh1_bytes = (scene.meshes[1].vertices.len()
        + scene.meshes[1].indices.len()
        + scene.meshes[1].surface.len())
        * 4;
    assert_eq!(full_payload, mesh0_bytes + mesh1_bytes);
    mirror.apply(&wire).expect("apply 0");

    // Frame 1: camera-only move transmits 0 bulk asset bytes even with a dynamic mesh.
    cam.orbit(0.25, 0.1);
    writer
        .write(&scene, &WireCamera::Orbit(cam), &mut wire)
        .expect("frame 1");
    assert_eq!(
        wire_asset_payload_bytes(&wire).expect("count camera-only"),
        0
    );
    assert!(wire.len() < 256, "camera-only packet was {} B", wire.len());
    mirror.apply(&wire).expect("apply 1");

    // Frame 2: modify only dynamic mesh 1 in place -> only mesh 1's bytes are sent.
    scene.meshes[1].vertices[0] += 0.25;
    writer
        .write(&scene, &WireCamera::Orbit(cam), &mut wire)
        .expect("frame 2");
    assert_eq!(
        wire_asset_payload_bytes(&wire).expect("count single mesh"),
        mesh1_bytes
    );
    mirror.apply(&wire).expect("apply 2");

    // Frame 3: unchanged again via write_if_scene_unchanged -> 0 bulk payload bytes.
    cam.zoom(0.95);
    writer
        .write_if_scene_unchanged(&scene, &WireCamera::Orbit(cam), true, &mut wire)
        .expect("frame 3");
    assert_eq!(
        wire_asset_payload_bytes(&wire).expect("count post-edit idle"),
        0
    );

    // Frame 4: replace static mesh 0 -> only mesh 0's bytes are sent.
    scene.meshes[0] = Mesh::cuboid(Vec3::new(2.0, 1.0, 2.0));
    writer
        .write(&scene, &WireCamera::Orbit(cam), &mut wire)
        .expect("frame 4");
    assert_eq!(
        wire_asset_payload_bytes(&wire).expect("count static mesh replace"),
        mesh0_bytes
    );
    mirror.apply(&wire).expect("apply 4");

    // Reset forces a full snapshot again.
    writer.reset();
    writer
        .write(&scene, &WireCamera::Orbit(cam), &mut wire)
        .expect("post-reset");
    assert_eq!(
        wire_asset_payload_bytes(&wire).expect("count post-reset"),
        mesh0_bytes + mesh1_bytes
    );
}

/// Unsupported scene layers (`ocean`, `grass`, `clouds`) cause `SceneWriter`
/// to return `WireError::Unsupported` instead of silently dropping visual data.
#[test]
fn wire_refuses_unsupported_layer() {
    let mut scene = Scene::new();
    scene.ocean = Some(OceanLayer {
        clipmap: Clipmap::new(ClipmapConfig {
            grid_size: 8,
            levels: 1,
            base_spacing: 1.0,
            min_height: -2.0,
            max_height: 2.0,
        }),
        center_mesh: MeshId(0),
        ring_mesh: MeshId(1),
        material: Material::lit([0.1, 0.3, 0.5]),
        atlas_texture: TextureId(0),
        cascade_sizes: [100.0, 20.0, 4.0],
        atlas_res: 64,
        max_disp_xz: 2.0,
        max_height: 2.0,
        choppiness: 1.0,
        foam_strength: 0.5,
        water_color: [0.02, 0.08, 0.14],
        depth: 40.0,
        visible: true,
        detail: OceanDetail::default(),
    });
    let mut writer = SceneWriter::new();
    let mut out = Vec::new();
    let err = writer
        .write(&scene, &WireCamera::default(), &mut out)
        .expect_err("ocean must be refused");
    assert_eq!(err, WireError::Unsupported("ocean"));

    let mut grass_scene = Scene::new();
    grass_scene.grass = Some(GrassLayer {
        mesh: MeshId(0),
        material: Material::lit([0.2, 0.5, 0.15]),
        origin_xz: [0.0, 0.0],
        span_xz: [10.0, 10.0],
        max_bend: 0.4,
        thin_start: 28.0,
        grid_width: 1,
        grid_height: 1,
        bend_texels: vec![0],
        transforms: Vec::new(),
    });
    assert_eq!(
        writer.write(&grass_scene, &WireCamera::default(), &mut out),
        Err(WireError::Unsupported("grass"))
    );

    let mut clouds_scene = Scene::new();
    clouds_scene.clouds = Some(CloudLayer::default());
    assert_eq!(
        writer.write(&clouds_scene, &WireCamera::default(), &mut out),
        Err(WireError::Unsupported("clouds"))
    );
}

/// `SceneMirror::apply` rejects truncated buffers, bad magic, unsupported
/// versions, unknown section mask bits, and trailing garbage bytes.
#[test]
fn wire_rejects_corrupt_headers_and_truncation() {
    let mut mirror = SceneMirror::new();
    assert_eq!(mirror.apply(&[]), Err(WireError::Truncated));

    let mut bad_magic = Vec::new();
    bad_magic.extend_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
    bad_magic.extend_from_slice(&WIRE_VERSION.to_le_bytes());
    bad_magic.extend_from_slice(&0u32.to_le_bytes());
    assert_eq!(
        mirror.apply(&bad_magic),
        Err(WireError::BadMagic(0xDEAD_BEEF))
    );

    let mut bad_ver = Vec::new();
    bad_ver.extend_from_slice(&WIRE_MAGIC.to_le_bytes());
    bad_ver.extend_from_slice(&99u32.to_le_bytes());
    bad_ver.extend_from_slice(&0u32.to_le_bytes());
    assert_eq!(
        mirror.apply(&bad_ver),
        Err(WireError::UnsupportedVersion(99))
    );

    let mut bad_mask = Vec::new();
    bad_mask.extend_from_slice(&WIRE_MAGIC.to_le_bytes());
    bad_mask.extend_from_slice(&WIRE_VERSION.to_le_bytes());
    bad_mask.extend_from_slice(&(1u32 << 20).to_le_bytes());
    assert!(matches!(
        mirror.apply(&bad_mask),
        Err(WireError::InvalidData(_))
    ));

    let mut trailing = Vec::new();
    trailing.extend_from_slice(&WIRE_MAGIC.to_le_bytes());
    trailing.extend_from_slice(&WIRE_VERSION.to_le_bytes());
    trailing.extend_from_slice(&0u32.to_le_bytes());
    trailing.push(0xFF);
    assert!(matches!(
        mirror.apply(&trailing),
        Err(WireError::InvalidData(_))
    ));
}

/// Uniform `SkyIbl` texels compress to a 16-byte run on frame 0 and 0 bytes
/// on subsequent frames, while non-uniform texels round-trip bit-for-bit.
#[test]
fn wire_sky_ibl_uniform_and_nonuniform_round_trip() {
    let mut scene = Scene::new();
    scene.sky_ibl = Some(SkyIbl {
        sh: Sh9 {
            coeffs: [[0.25, 0.35, 0.5]; 9],
        },
        mip_count: 1,
        tile_inner: 4,
        tile_size: 4,
        atlas_width: 4,
        atlas_height: 4,
        texels: [0.1, 0.2, 0.3, 1.0].repeat(16),
        outdoor: true,
        version: 1,
    });

    let mut writer = SceneWriter::new();
    let mut mirror = SceneMirror::new();
    let mut wire = Vec::new();
    let cam = WireCamera::default();

    writer.write(&scene, &cam, &mut wire).expect("uniform sky");
    assert_eq!(
        wire_asset_payload_bytes(&wire).expect("uniform payload"),
        16
    );
    mirror.apply(&wire).expect("apply uniform sky");
    assert_eq!(
        mirror.scene().sky_ibl.as_ref().expect("mirrored").texels,
        scene.sky_ibl.as_ref().expect("src").texels
    );

    // Unchanged frame sends 0 bulk payload bytes.
    writer.write(&scene, &cam, &mut wire).expect("idle sky");
    assert_eq!(wire_asset_payload_bytes(&wire).expect("idle payload"), 0);

    // Non-uniform texels with bumped version transmit full buffer and round-trip.
    if let Some(ibl) = scene.sky_ibl.as_mut() {
        ibl.texels[0] = 0.99;
        ibl.version = 2;
    }
    writer
        .write(&scene, &cam, &mut wire)
        .expect("nonuniform sky");
    assert_eq!(
        wire_asset_payload_bytes(&wire).expect("nonuniform payload"),
        16 * 4 * 4
    );
    mirror.apply(&wire).expect("apply nonuniform sky");
    assert_eq!(
        mirror.scene().sky_ibl.as_ref().expect("mirrored").texels,
        scene.sky_ibl.as_ref().expect("src").texels
    );
}
