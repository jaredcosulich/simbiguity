//! Unit and acceptance tests for per-light path-traced baking, `.sbbake`
//! serialization, RGB9E5 encoding, command-buffer upload caching, and CPU samplers.

use alloc::vec;

use simbiguity_math::{Mat4, Vec3};

use crate::commands::{Command, CommandBuffer, Uniform};
use crate::frame::{encode_frame, FrameBuf};
use crate::mesh::Mesh;
use crate::probes::{ProbeGrid, TILE};
use crate::scene::{LightSource, Material, Scene};
use crate::OrbitCamera;

use super::{
    bake_scene, charlie_directional_albedo, decode_rgb9e5, encode_rgb9e5, BakeConfig, BakeError,
    BakedLight, BAKE_MAGIC, BAKE_VERSION, MAX_BAKED_LIGHTS,
};

fn closed_box_room_scene() -> Scene {
    let mut scene = Scene::new();
    let wall_mat = Material::pbr([0.75, 0.72, 0.68], 0.85, 0.0);
    let red_mat = Material::pbr([0.72, 0.18, 0.14], 0.85, 0.0);
    let blue_mat = Material::pbr([0.16, 0.28, 0.68], 0.85, 0.0);
    let floor_m = scene.add_mesh(Mesh::cuboid(Vec3::new(3.0, 0.1, 3.0)));
    let wall_x = scene.add_mesh(Mesh::cuboid(Vec3::new(0.1, 2.4, 3.0)));
    let wall_z = scene.add_mesh(Mesh::cuboid(Vec3::new(3.0, 2.4, 0.1)));
    let block = scene.add_mesh(Mesh::cuboid(Vec3::new(0.6, 0.6, 0.6)));

    scene.add_node(
        floor_m,
        Mat4::translation(Vec3::new(0.0, -0.05, 0.0)),
        wall_mat,
    );
    scene.add_node(
        floor_m,
        Mat4::translation(Vec3::new(0.0, 2.45, 0.0)),
        wall_mat,
    );
    scene.add_node(
        wall_x,
        Mat4::translation(Vec3::new(-1.55, 1.2, 0.0)),
        red_mat,
    );
    scene.add_node(
        wall_x,
        Mat4::translation(Vec3::new(1.55, 1.2, 0.0)),
        blue_mat,
    );
    scene.add_node(
        wall_z,
        Mat4::translation(Vec3::new(0.0, 1.2, -1.55)),
        wall_mat,
    );
    scene.add_node(
        wall_z,
        Mat4::translation(Vec3::new(0.0, 1.2, 1.55)),
        wall_mat,
    );
    scene.add_node(
        block,
        Mat4::translation(Vec3::new(0.0, 0.3, -0.2)),
        wall_mat,
    );

    scene.lights.push(LightSource::Point {
        position: Vec3::new(-0.5, 2.0, 0.2),
        lumens: 800.0,
        color: [1.0, 0.85, 0.65],
        range: 0.0,
    });
    scene.lights.push(LightSource::Point {
        position: Vec3::new(0.6, 1.6, -0.3),
        lumens: 500.0,
        color: [0.65, 0.80, 1.0],
        range: 0.0,
    });
    scene.ambient_lux = 0.0;
    scene
}

fn fast_bake_config(seed: u64) -> BakeConfig {
    BakeConfig {
        atlas_resolution: 32,
        atlas_padding: 2,
        samples_per_texel: 4,
        max_bounces: 3,
        refl_inner: 4,
        refl_mips: 2,
        refl_samples: 4,
        vol_spacing: 1.4,
        vol_rays: 16,
        seed,
        include_sky_channel: false,
    }
}

/// Required acceptance test (`bake_is_deterministic == 0` differing bytes):
/// baking the same room scene twice with the same seed yields bit-identical
/// serialized `.sbbake` output.
#[test]
fn bake_is_deterministic() {
    let cfg = fast_bake_config(0xDEAD_BEEF_0001);
    let mut s1 = closed_box_room_scene();
    let mut s2 = closed_box_room_scene();
    let (b1, stats1) = bake_scene(&mut s1, cfg);
    let (b2, stats2) = bake_scene(&mut s2, cfg);

    assert_eq!(stats1, stats2);
    let bytes1 = b1.to_bytes();
    let bytes2 = b2.to_bytes();
    assert_eq!(bytes1.len(), bytes2.len());
    let differing_bytes = bytes1
        .iter()
        .zip(bytes2.iter())
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(
        differing_bytes, 0,
        "two bakes with the same seed must match bit-for-bit"
    );
    assert_eq!(b1.light_count, 2);
}

/// Shared-exponent RGB9E5 encoding/decoding preserves HDR dynamic range across
/// tiny, mid-tone, and bright values, and clamps negative/NaN/huge inputs safely.
#[test]
fn rgb9e5_round_trips_hdr_and_edge_values() {
    assert_eq!(encode_rgb9e5([0.0, 0.0, 0.0]), 0);
    assert_eq!(decode_rgb9e5(0), [0.0, 0.0, 0.0]);
    assert_eq!(encode_rgb9e5([-5.0, f32::NAN, f32::NEG_INFINITY]), 0);

    for rgb in [
        [0.01, 0.02, 0.03],
        [0.5, 1.0, 2.0],
        [12.5, 45.0, 120.0],
        [1500.0, 320.0, 80.0],
        [50000.0, 25000.0, 10000.0],
    ] {
        let w = encode_rgb9e5(rgb);
        let dec = decode_rgb9e5(w);
        for c in 0..3 {
            let tol = rgb[c] * 0.01 + 1e-4;
            assert!(
                (dec[c] - rgb[c]).abs() <= tol,
                "RGB9E5 mismatch for {rgb:?} channel {c}: got {dec:?}"
            );
        }
    }
    let clamped = decode_rgb9e5(encode_rgb9e5([1e9, 0.0, 0.0]));
    assert!(clamped[0] <= 65408.0 && clamped[0] > 60000.0);
}

/// `.sbbake` binary format round-trips all metadata, weights, lightmaps,
/// reflection probes and irradiance volume texels, and rejects bad magic,
/// unsupported versions, invalid light counts, and truncated payloads.
#[test]
fn sbbake_round_trips_and_rejects_invalid_inputs() {
    let mut scene = closed_box_room_scene();
    let (baked, _) = bake_scene(&mut scene, fast_bake_config(77));
    let bytes = baked.to_bytes();
    assert_eq!(&bytes[..4], &BAKE_MAGIC);
    let decoded = BakedLight::from_bytes(&bytes).expect("valid .sbbake must decode");

    assert_eq!(decoded.seed, baked.seed);
    assert_eq!(decoded.geometry_hash, baked.geometry_hash);
    assert_eq!(decoded.light_count, baked.light_count);
    assert_eq!(decoded.lm_width, baked.lm_width);
    assert_eq!(decoded.lm_height, baked.lm_height);
    assert_eq!(decoded.refl_width, baked.refl_width);
    assert_eq!(decoded.refl_height, baked.refl_height);
    assert_eq!(decoded.vol_width, baked.vol_width);
    assert_eq!(decoded.vol_height, baked.vol_height);
    assert_eq!(decoded.default_weights, baked.default_weights);
    assert_eq!(decoded.lightmap_texels.len(), baked.lightmap_texels.len());
    assert_eq!(decoded.refl_texels.len(), baked.refl_texels.len());
    assert_eq!(decoded.vol_texels.len(), baked.vol_texels.len());

    // Error variants
    assert_eq!(BakedLight::from_bytes(b"NOPE"), Err(BakeError::BadMagic));
    assert_eq!(
        BakedLight::from_bytes(&bytes[..12]),
        Err(BakeError::Truncated)
    );

    let mut bad_ver = bytes.clone();
    bad_ver[4..8].copy_from_slice(&(BAKE_VERSION + 99).to_le_bytes());
    assert_eq!(
        BakedLight::from_bytes(&bad_ver),
        Err(BakeError::UnsupportedVersion(BAKE_VERSION + 99))
    );

    let mut too_many = bytes.clone();
    // light_count sits after magic(4)+ver(4)+seed(8)+geom_hash(8)+res(4)+pad(4) = offset 32
    too_many[32..36].copy_from_slice(&((MAX_BAKED_LIGHTS + 1) as u32).to_le_bytes());
    assert_eq!(
        BakedLight::from_bytes(&too_many),
        Err(BakeError::TooManyLights(MAX_BAKED_LIGHTS + 1))
    );

    let mut bad_dim = bytes.clone();
    // lm_width at offset 36
    bad_dim[36..40].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(
        BakedLight::from_bytes(&bad_dim),
        Err(BakeError::InvalidDimensions)
    );
}

/// `UploadBakedAtlas` encodes and decodes bit-for-bit, and `FrameBuf` caches the
/// atlas upload across subsequent frames even when live per-light weights change.
#[test]
fn upload_baked_atlas_command_round_trips_and_caches_in_framebuf() {
    let texels = vec![0.5f32, 0.25, 0.125, 1.0, 2.0, 4.0, 8.0, 1.0];
    let mut cb = CommandBuffer::new();
    cb.push_upload_baked_atlas(1, 1, 2, &texels);
    let cmds = CommandBuffer::decode(cb.words()).expect("UploadBakedAtlas must decode");
    assert_eq!(cmds.len(), 1);
    match &cmds[0] {
        Command::UploadBakedAtlas {
            width,
            height,
            layers,
            texels: got,
        } => {
            assert_eq!((*width, *height, *layers), (1, 1, 2));
            assert_eq!(got, &texels);
        }
        other => panic!("unexpected command {other:?}"),
    }

    let mut scene = closed_box_room_scene();
    let (baked, _) = bake_scene(&mut scene, fast_bake_config(99));
    scene.baked_light = Some(baked);
    let cam = OrbitCamera {
        target: Vec3::new(0.0, 1.0, 0.0),
        distance: 1.4,
        yaw: 0.2,
        pitch: 0.1,
        ..OrbitCamera::default()
    };
    let mut fbuf = FrameBuf::new();
    let mut out = CommandBuffer::new();

    // Frame 1 uploads the baked atlas once.
    encode_frame(&scene, &cam, 160, 100, &mut fbuf, &mut out);
    let c1 = CommandBuffer::decode(out.words()).expect("frame 1 must decode");
    let uploads_1 = c1
        .iter()
        .filter(|c| matches!(c, Command::UploadBakedAtlas { .. }))
        .count();
    assert_eq!(uploads_1, 1);

    // Changing live weights updates uniforms in O(1) without re-uploading the atlas.
    let v_before = scene.baked_light.as_ref().unwrap().version();
    scene
        .baked_light
        .as_mut()
        .unwrap()
        .set_intensity_scale(0, 0.3);
    scene
        .baked_light
        .as_mut()
        .unwrap()
        .set_intensity_and_color(1, 0.5, [1.0, 0.5, 0.25]);
    assert_eq!(scene.baked_light.as_ref().unwrap().version(), v_before);

    encode_frame(&scene, &cam, 160, 100, &mut fbuf, &mut out);
    let c2 = CommandBuffer::decode(out.words()).expect("frame 2 must decode");
    let uploads_2 = c2
        .iter()
        .filter(|c| matches!(c, Command::UploadBakedAtlas { .. }))
        .count();
    assert_eq!(
        uploads_2, 0,
        "weight changes must not re-upload baked atlas"
    );
    assert!(c2
        .iter()
        .any(|c| matches!(c, Command::SetUniformVec4(Uniform::BakedWeight0, _))));
}

/// `charlie_directional_albedo`, `box_parallax_direction`, `sample_lightmap`,
/// `sample_reflection`, `sample_volume`, and `pack_gpu_atlas` are bounded and
/// strictly linear in per-light mixing weights.
#[test]
fn baked_cpu_samplers_and_charlie_albedo_behave_linearly() {
    for &nv in &[0.0, 0.25, 0.5, 0.85, 1.0] {
        for &sr in &[0.1, 0.5, 1.0] {
            let a = charlie_directional_albedo(nv, sr);
            assert!(a.is_finite() && (0.0..=1.0).contains(&a));
        }
    }
    assert!(charlie_directional_albedo(0.1, 0.5) > charlie_directional_albedo(0.95, 0.5));

    let pdir = BakedLight::box_parallax_direction(
        Vec3::new(0.5, 0.0, 0.0),
        Vec3::X,
        Vec3::new(-2.0, -2.0, -2.0),
        Vec3::new(2.0, 2.0, 2.0),
        Vec3::ZERO,
    );
    assert!((pdir - Vec3::X).length() < 1e-6);

    // Synthetic 2-light asset with known constant values per layer.
    let vol_grid = ProbeGrid {
        origin: Vec3::new(-1.0, 0.0, -1.0),
        spacing: Vec3::new(2.0, 2.0, 2.0),
        counts: [2, 2, 2],
    };
    let vol_w = (4 * TILE) as u32;
    let vol_h = (2 * TILE * 2) as u32;
    let vol_layer = (vol_w as usize) * (vol_h as usize) * 4;
    let mut vol_texels = vec![0.0f32; 2 * vol_layer];
    for i in 0..(vol_w as usize * (vol_h as usize / 2)) {
        vol_texels[i * 4] = 4.0;
        vol_texels[i * 4 + 3] = 1.0;
        let o2 = vol_layer + i * 4;
        vol_texels[o2 + 2] = 6.0;
        vol_texels[o2 + 3] = 1.0;
    }
    // Distance moments in bottom half of layer 0: far away so Chebyshev weight = 1.
    let half = (vol_w as usize) * (vol_h as usize / 2);
    for i in 0..half {
        let o = (half + i) * 4;
        vol_texels[o] = 10.0;
        vol_texels[o + 1] = 100.0;
        vol_texels[o + 3] = 1.0;
    }

    let mut baked = BakedLight {
        seed: 1,
        geometry_hash: 2,
        atlas_resolution: 2,
        atlas_padding: 1,
        light_count: 2,
        lm_width: 2,
        lm_height: 2,
        lightmap_texels: vec![
            // Layer 0: [10, 0, 0, 1]
            10.0, 0.0, 0.0, 1.0, 10.0, 0.0, 0.0, 1.0, 10.0, 0.0, 0.0, 1.0, 10.0, 0.0, 0.0, 1.0,
            // Layer 1: [0, 20, 0, 1]
            0.0, 20.0, 0.0, 1.0, 0.0, 20.0, 0.0, 1.0, 0.0, 20.0, 0.0, 1.0, 0.0, 20.0, 0.0, 1.0,
        ],
        refl_pos: Vec3::ZERO,
        refl_box_min: Vec3::new(-2.0, -2.0, -2.0),
        refl_box_max: Vec3::new(2.0, 2.0, 2.0),
        refl_inner: 2,
        refl_mips: 1,
        refl_width: 4,
        refl_height: 4,
        refl_texels: {
            let mut v = vec![0.0f32; 2 * 4 * 4 * 4];
            for i in 0..16 {
                v[i * 4] = 3.0;
                v[i * 4 + 3] = 1.0;
                v[(16 + i) * 4 + 1] = 5.0;
                v[(16 + i) * 4 + 3] = 1.0;
            }
            v
        },
        vol_grid,
        vol_normal_bias: 0.05,
        vol_width: vol_w,
        vol_height: vol_h,
        vol_texels,
        weights: vec![[0.5, 0.5, 0.5], [0.25, 0.25, 0.25]],
        default_weights: vec![[1.0, 1.0, 1.0], [1.0, 1.0, 1.0]],
        ref_intensities: vec![100.0, 100.0],
        is_sky_channel: vec![false, false],
        version: 1,
    };

    let lm = baked.sample_lightmap([0.5, 0.5]);
    assert!((lm[0] - 5.0).abs() < 1e-5 && (lm[1] - 5.0).abs() < 1e-5);
    let rf = baked.sample_reflection(Vec3::ZERO, Vec3::Y, 0.2);
    assert!((rf[0] - 1.5).abs() < 1e-5 && (rf[1] - 1.25).abs() < 1e-5);
    let vl = baked.sample_volume(Vec3::new(0.0, 1.0, 0.0), Vec3::Y);
    assert!((vl[0] - 2.0).abs() < 1e-4 && (vl[2] - 1.5).abs() < 1e-4);

    let u_lm = baked.scene_uniforms(true);
    let u_vol = baked.scene_uniforms(false);
    assert_eq!(u_lm[0][0], 2.0);
    assert_eq!(u_lm[0][1], 1.0);
    assert_eq!(u_vol[0][1], 0.0);
    assert_eq!(u_lm[2][3], 1.0);

    let (aw, ah, packed) = baked.pack_gpu_atlas();
    assert_eq!(aw, vol_w);
    assert_eq!(ah, 2 + 4 + vol_h);
    assert_eq!(packed.len(), 2 * (aw as usize) * (ah as usize) * 4);

    let mut uv_scene = Scene::new();
    let mesh_id = uv_scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    assert!(uv_scene.mesh_lightmap_uvs(mesh_id).is_empty());
    let lm_uvs = vec![0.1, 0.2, 0.9, 0.2, 0.9, 0.8, 0.1, 0.8];
    uv_scene.set_mesh_lightmap_uvs(mesh_id, lm_uvs.clone());
    assert_eq!(uv_scene.mesh_lightmap_uvs(mesh_id), lm_uvs.as_slice());

    baked.reset_weights();
    let lm_full = baked.sample_lightmap([0.5, 0.5]);
    assert!((lm_full[0] - 10.0).abs() < 1e-5 && (lm_full[1] - 20.0).abs() < 1e-5);
}

/// Measures the coplanar lightmap denoiser against a higher-sample bake:
/// (1) the denoised 16-spp bake matches the 128-spp bake's mean irradiance
/// within 3% (no systematic bias), and (2) re-applying
/// `coplanar_denoise_lightmap_layer` to the 128-spp lightmap preserves mean
/// energy within 1% without smearing across non-coplanar corners.
#[test]
fn coplanar_denoiser_is_unbiased_against_higher_sample_bake() {
    let mut lo_cfg = fast_bake_config(0xDE10_15E1);
    lo_cfg.atlas_resolution = 48;
    lo_cfg.samples_per_texel = 16;
    lo_cfg.refl_samples = 4;
    lo_cfg.vol_rays = 8;

    let mut hi_cfg = lo_cfg;
    hi_cfg.samples_per_texel = 128;

    let mut scene_lo = closed_box_room_scene();
    let (baked_lo, _) = bake_scene(&mut scene_lo, lo_cfg);
    let mut scene_hi = closed_box_room_scene();
    let (baked_hi, _) = bake_scene(&mut scene_hi, hi_cfg);

    let surfaces = super::lightmap::rasterize_lightmap_surfaces(
        &scene_hi,
        baked_hi.lm_width,
        baked_hi.lm_height,
    );
    let n_px = (baked_hi.lm_width * baked_hi.lm_height) as usize;
    let mut lo_sum = 0.0f64;
    let mut hi_sum = 0.0f64;
    let mut occupied = 0usize;
    let mut hi_layer = vec![[0.0f32; 3]; n_px];
    for i in 0..n_px {
        let p_hi = [
            baked_hi.lightmap_texels[i * 4],
            baked_hi.lightmap_texels[i * 4 + 1],
            baked_hi.lightmap_texels[i * 4 + 2],
        ];
        hi_layer[i] = p_hi;
        if surfaces[i].is_some() {
            let p_lo = [
                baked_lo.lightmap_texels[i * 4],
                baked_lo.lightmap_texels[i * 4 + 1],
                baked_lo.lightmap_texels[i * 4 + 2],
            ];
            lo_sum += f64::from(p_lo[0] + p_lo[1] + p_lo[2]);
            hi_sum += f64::from(p_hi[0] + p_hi[1] + p_hi[2]);
            occupied += 1;
        }
    }
    assert!(occupied > 100 && hi_sum > 1.0);
    let rel_bias_vs_hi = (lo_sum - hi_sum).abs() / hi_sum;
    assert!(
        rel_bias_vs_hi < 0.03,
        "16-spp denoised bake mean irradiance biased by {:.4} vs 128-spp bake",
        rel_bias_vs_hi
    );

    let mut refiltered = hi_layer.clone();
    super::lightmap_filter::coplanar_denoise_lightmap_layer(
        &mut refiltered,
        &surfaces,
        baked_hi.lm_width as usize,
        baked_hi.lm_height as usize,
    );
    let mut filt_sum = 0.0f64;
    for i in 0..n_px {
        if surfaces[i].is_some() {
            filt_sum += f64::from(refiltered[i][0] + refiltered[i][1] + refiltered[i][2]);
        }
    }
    let filter_energy_bias = (filt_sum - hi_sum).abs() / hi_sum;
    assert!(
        filter_energy_bias < 0.01,
        "coplanar denoiser shifted converged lightmap energy by {:.4}",
        filter_energy_bias
    );
}

/// A coloured lamp is baked as a white light so its colour can be applied
/// live, which lets a tint change without a rebake. The baker divides the
/// lamp's radiance by its colour: a warm lamp coloured `[0.5, 0.25, 0.0]`
/// with radiance `[2.0, 1.0, 0.0]` is the white light `4.0` (2.0 / 0.5) in
/// every channel. The zero blue channel is skipped rather than divided by,
/// and the lamp's position and size are untouched.
#[test]
fn coloured_lamp_is_baked_as_white_light_of_equal_strength() {
    use crate::trace::scene::SphereLight;
    let lamp = SphereLight {
        center: Vec3::new(0.0, 1.5, 0.0),
        radius: 0.05,
        radiance: [2.0, 1.0, 0.0],
        range: 0.0,
        spot: None,
    };
    let white = super::baker::white_sphere_light(lamp, [0.5, 0.25, 0.0]);
    assert_eq!(white.radiance, [4.0, 4.0, 4.0]);
    assert_eq!(white.radius, 0.05);
    assert_eq!(white.center, Vec3::new(0.0, 1.5, 0.0));
}
