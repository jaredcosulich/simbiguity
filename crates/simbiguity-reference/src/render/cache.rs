//! Deterministic scene hashing and parallel/cached path-traced reference
//! rendering (`PhotoRenderer`).

use alloc::vec;
#[cfg(feature = "std")]
use alloc::vec::Vec;
#[cfg(feature = "std")]
use std::{format, fs, path::Path};

use simbiguity_render::camera::Camera;
use simbiguity_render::scene::{LightSource, Scene};
use simbiguity_render::terrain_material::{TERRAIN_LAYER_LINEAR_COLOR, TERRAIN_LAYER_ROUGHNESS};
use simbiguity_render::{PhotoRenderer, TraceScene};

use crate::image::RgbImage;

use super::tone_and_encode;

pub(super) fn hash_light(mix: &mut impl FnMut(&[u8]), light: &LightSource) {
    match *light {
        LightSource::Sun {
            direction,
            lux,
            color,
        } => {
            mix(&[1]);
            for v in [direction.x, direction.y, direction.z, lux] {
                mix(&v.to_bits().to_le_bytes());
            }
            for c in color {
                mix(&c.to_bits().to_le_bytes());
            }
        }
        LightSource::Point {
            position,
            lumens,
            range,
            color,
        } => {
            mix(&[2]);
            for v in [position.x, position.y, position.z, lumens, range] {
                mix(&v.to_bits().to_le_bytes());
            }
            for c in color {
                mix(&c.to_bits().to_le_bytes());
            }
        }
        LightSource::Spot {
            position,
            direction,
            lumens,
            inner,
            outer,
            range,
            color,
        } => {
            mix(&[3]);
            for v in [
                position.x,
                position.y,
                position.z,
                direction.x,
                direction.y,
                direction.z,
                lumens,
                inner,
                outer,
                range,
            ] {
                mix(&v.to_bits().to_le_bytes());
            }
            for c in color {
                mix(&c.to_bits().to_le_bytes());
            }
        }
        LightSource::Area {
            position,
            lumens,
            range,
            color,
            ..
        } => {
            mix(&[4]);
            for v in [position.x, position.y, position.z, lumens, range] {
                mix(&v.to_bits().to_le_bytes());
            }
            for c in color {
                mix(&c.to_bits().to_le_bytes());
            }
        }
        LightSource::Projector {
            position,
            direction,
            lux,
            throw,
            half_width,
            half_height,
            image,
            blur,
            range,
            color,
        } => {
            mix(&[5]);
            for v in [
                position.x,
                position.y,
                position.z,
                direction.x,
                direction.y,
                direction.z,
                lux,
                throw,
                half_width,
                half_height,
                blur,
                range,
            ] {
                mix(&v.to_bits().to_le_bytes());
            }
            mix(&image.0.to_le_bytes());
            for c in color {
                mix(&c.to_bits().to_le_bytes());
            }
        }
        LightSource::Spectral { emitter, spectrum } => {
            mix(&[6]);
            hash_light(mix, &emitter.into_light());
            for b in spectrum.0 {
                mix(&b.to_bits().to_le_bytes());
            }
        }
    }
}

/// Mixes outdoor and instanced scene layers (`instance_sets`, `instances`,
/// `grass`, `terrain`, `ocean`) into the deterministic cache hash.
fn hash_outdoor_scene(mix: &mut impl FnMut(&[u8]), scene: &Scene) {
    mix(&(scene.instance_sets.len() as u64).to_le_bytes());
    for set in &scene.instance_sets {
        mix(&set.mesh.0.to_le_bytes());
        mix(&(set.transforms.len() as u64).to_le_bytes());
        mix(&[u8::from(set.casts_shadow)]);
        for c in set.material.color {
            mix(&c.to_bits().to_le_bytes());
        }
    }
    mix(&(scene.instances.len() as u64).to_le_bytes());
    for inst in &scene.instances {
        mix(&inst.mesh.0.to_le_bytes());
        mix(&(inst.offsets.len() as u64).to_le_bytes());
        mix(&inst.scale.to_bits().to_le_bytes());
    }
    mix(&[u8::from(scene.grass.is_some())]);
    if let Some(grass) = &scene.grass {
        mix(&grass.mesh.0.to_le_bytes());
        mix(&(grass.transforms.len() as u64).to_le_bytes());
        mix(&grass.max_bend.to_bits().to_le_bytes());
    }
    mix(&[u8::from(scene.terrain.as_ref().is_some_and(|t| t.visible))]);
    if let Some(terrain) = &scene.terrain {
        mix(&terrain.world_size.to_bits().to_le_bytes());
        mix(&(terrain.clipmap.levels.len() as u64).to_le_bytes());
        mix(&[u8::from(terrain.clipmap.layered_splat)]);
        for c in terrain.material.color {
            mix(&c.to_bits().to_le_bytes());
        }
        mix(&terrain.material.roughness.to_bits().to_le_bytes());
        if terrain.clipmap.layered_splat {
            for rgb in TERRAIN_LAYER_LINEAR_COLOR {
                for c in rgb {
                    mix(&c.to_bits().to_le_bytes());
                }
            }
            for r in TERRAIN_LAYER_ROUGHNESS {
                mix(&r.to_bits().to_le_bytes());
            }
        }
        let words = terrain.clipmap.atlas_words();
        mix(&(words.len() as u64).to_le_bytes());
        for &w in words {
            mix(&w.to_le_bytes());
        }
    }
    mix(&[u8::from(scene.ocean.as_ref().is_some_and(|o| o.visible))]);
    if let Some(ocean) = &scene.ocean {
        mix(&ocean.depth.to_bits().to_le_bytes());
        mix(&ocean.max_height.to_bits().to_le_bytes());
        mix(&[u8::from(ocean.detail.float_atlas)]);
        mix(&ocean.detail.cascade4_size.to_bits().to_le_bytes());
        for c in ocean.water_color {
            mix(&c.to_bits().to_le_bytes());
        }
    }
    mix(&[u8::from(
        scene
            .sky_ibl
            .as_ref()
            .is_some_and(|i| i.outdoor && i.mip_count > 0),
    )]);
    if let Some(ibl) = scene
        .sky_ibl
        .as_ref()
        .filter(|i| i.outdoor && i.mip_count > 0)
    {
        mix(&ibl.version.to_le_bytes());
        mix(&ibl.mip_count.to_le_bytes());
        for c in ibl.sh.coeffs[0] {
            mix(&c.to_bits().to_le_bytes());
        }
    }
}

/// Deterministic 64-bit FNV-1a hash of a scene, camera, resolution and sample
/// count so cached reference path-traced renders stay valid until geometry,
/// materials, lights, or camera change.
pub fn scene_cache_hash(
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    samples: u32,
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    mix(b"realism-ref-v12");
    mix(&width.to_le_bytes());
    mix(&height.to_le_bytes());
    mix(&samples.to_le_bytes());
    mix(&scene.ev100.to_bits().to_le_bytes());
    mix(&scene.ambient_lux.to_bits().to_le_bytes());

    let eye = camera.eye();
    for c in [eye.x, eye.y, eye.z] {
        mix(&c.to_bits().to_le_bytes());
    }
    let vp = camera.view_projection(f64::from(width.max(1)) / f64::from(height.max(1)));
    for c in vp.m {
        mix(&c.to_bits().to_le_bytes());
    }
    for l in &scene.lights {
        hash_light(&mut mix, l);
    }
    mix(&(scene.nodes.len() as u64).to_le_bytes());
    for node in &scene.nodes {
        mix(&[u8::from(node.visible)]);
        mix(&node.mesh.0.to_le_bytes());
        for c in node.transform.m {
            mix(&c.to_bits().to_le_bytes());
        }
        for c in node.material.color {
            mix(&c.to_bits().to_le_bytes());
        }
        mix(&node.material.roughness.to_bits().to_le_bytes());
        mix(&node.material.metallic.to_bits().to_le_bytes());
        mix(&node.material.ior.to_bits().to_le_bytes());
        mix(&node.material.emissive.to_bits().to_le_bytes());
        for c in node.material.subsurface.mfp {
            mix(&c.to_bits().to_le_bytes());
        }
        for c in node.material.subsurface.single_scatter_albedo {
            mix(&c.to_bits().to_le_bytes());
        }
        mix(&node.material.subsurface.g.to_bits().to_le_bytes());
        mix(&node.material.subsurface.scale.to_bits().to_le_bytes());
        mix(&node
            .material
            .maps
            .albedo
            .map_or(u32::MAX, |t| t.0)
            .to_le_bytes());
        mix(&node
            .material
            .maps
            .metal_rough
            .map_or(u32::MAX, |t| t.0)
            .to_le_bytes());
        mix(&[u8::from(node.material.maps.packed_surface)]);
        for c in node.material.wear_bare {
            mix(&c.to_bits().to_le_bytes());
        }
        for c in node.material.wear_tint {
            mix(&c.to_bits().to_le_bytes());
        }
    }
    mix(&(scene.mesh_wear.len() as u64).to_le_bytes());
    for stream in &scene.mesh_wear {
        mix(&(stream.len() as u64).to_le_bytes());
        mix(stream);
    }
    hash_outdoor_scene(&mut mix, scene);
    if scene.surface_weather.is_active() {
        let sw = &scene.surface_weather;
        for v in [
            sw.rain_rate_mm_h,
            sw.time_since_rain_s,
            sw.soak,
            sw.puddle_level,
            sw.snow_accumulation,
            sw.snow_albedo,
            sw.dust,
            sw.time_s,
        ] {
            mix(&v.to_bits().to_le_bytes());
        }
    }
    mix(&(scene.textures.len() as u64).to_le_bytes());
    mix(&(scene.meshes.len() as u64).to_le_bytes());
    for m in &scene.meshes {
        mix(&(m.vertices.len() as u64).to_le_bytes());
        mix(&(m.indices.len() as u64).to_le_bytes());
        let b = m.bounds();
        for c in [b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z] {
            mix(&c.to_bits().to_le_bytes());
        }
    }
    h
}

/// Renders one row of path-traced reference pixels from `photo` into `row`.
pub(super) fn trace_reference_row(
    photo: &PhotoRenderer,
    y: u32,
    spp: u32,
    inv_spp: f64,
    exp: f64,
    row: &mut [[f64; 3]],
) {
    for (x, pixel) in row.iter_mut().enumerate() {
        let mut sum = [0.0; 3];
        for pass in 0..spp {
            let rad = photo.trace_pixel_sample(x as u32, y, pass);
            sum[0] += rad[0];
            sum[1] += rad[1];
            sum[2] += rad[2];
        }
        *pixel = tone_and_encode([sum[0] * inv_spp, sum[1] * inv_spp, sum[2] * inv_spp], exp);
    }
}

/// Renders the path-traced reference image (`PhotoRenderer`) to `samples`
/// passes with an explicit RNG `seed` using a pre-configured [`TraceScene`]
/// (e.g. `SpectralMode::Hero` or `fixed_wavelength_nm`).
pub fn render_reference_trace_with_seed(
    trace_scene: TraceScene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    samples: u32,
    seed: u64,
) -> RgbImage {
    let w = width.max(1);
    let h = height.max(1);
    let spp = samples.max(1);
    let photo = PhotoRenderer::with_seed(trace_scene, camera, w, h, seed);
    let exp = photo.exposure_scale();
    let inv_spp = 1.0 / f64::from(spp);

    #[cfg(feature = "std")]
    let pixels = {
        use core::sync::atomic::{AtomicUsize, Ordering};
        let threads = std::thread::available_parallelism()
            .map(core::num::NonZeroUsize::get)
            .unwrap_or(1)
            .min(h as usize)
            .max(1);
        let next_row = AtomicUsize::new(0);
        let next_ref = &next_row;
        let photo_ref = &photo;
        let parts: Vec<Vec<(usize, Vec<[f64; 3]>)>> = std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(threads);
            for _ in 0..threads {
                handles.push(scope.spawn(move || {
                    let mut done = Vec::new();
                    loop {
                        let y = next_ref.fetch_add(1, Ordering::Relaxed);
                        if y >= h as usize {
                            break;
                        }
                        let mut row = vec![[0.0; 3]; w as usize];
                        trace_reference_row(photo_ref, y as u32, spp, inv_spp, exp, &mut row);
                        done.push((y, row));
                    }
                    done
                }));
            }
            handles
                .into_iter()
                .map(|handle| handle.join().unwrap_or_default())
                .collect()
        });

        let mut rows: Vec<Vec<[f64; 3]>> = vec![Vec::new(); h as usize];
        for part in parts {
            for (y, row) in part {
                rows[y] = row;
            }
        }
        let mut pixels = Vec::with_capacity((w as usize) * (h as usize));
        for row in rows {
            pixels.extend(row);
        }
        pixels
    };

    #[cfg(not(feature = "std"))]
    let pixels = {
        let mut pixels = vec![[0.0; 3]; (w as usize) * (h as usize)];
        for y in 0..h {
            let start = (y as usize) * (w as usize);
            let row = &mut pixels[start..start + (w as usize)];
            trace_reference_row(&photo, y, spp, inv_spp, exp, row);
        }
        pixels
    };

    RgbImage {
        width: w,
        height: h,
        pixels,
    }
}

/// Renders the path-traced reference image (`PhotoRenderer`) to `samples`
/// passes with an explicit RNG `seed`.
///
/// Under the `std` feature this parallelises pixel rows across available CPU
/// cores while producing bit-identical output to single-threaded
/// `PhotoRenderer` (and to `no_std` builds).
pub fn render_reference_with_seed(
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    samples: u32,
    seed: u64,
) -> RgbImage {
    render_reference_trace_with_seed(
        TraceScene::from_scene(scene),
        camera,
        width,
        height,
        samples,
        seed,
    )
}

/// Renders the path-traced reference image (`PhotoRenderer`) to `samples`
/// passes, reading/writing a deterministic cache keyed by [`scene_cache_hash`].
#[cfg(feature = "std")]
pub fn render_reference_cached(
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    samples: u32,
    cache_dir: Option<&Path>,
) -> RgbImage {
    let w = width.max(1);
    let h = height.max(1);
    let spp = samples.max(1);
    let expected_bytes = (w as usize) * (h as usize) * 4;

    let cache_path = cache_dir.map(|dir| {
        let hash = scene_cache_hash(scene, camera, w, h, spp);
        dir.join(format!("{hash:016x}.rgba"))
    });

    if let Some(path) = &cache_path {
        if let Ok(bytes) = fs::read(path) {
            if bytes.len() == expected_bytes {
                return RgbImage::from_rgba8(w, h, &bytes);
            }
        }
    }

    let img = render_reference_with_seed(scene, camera, w, h, spp, 0);
    let rgba = img.to_rgba8();

    if let Some(path) = &cache_path {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, &rgba);
    }

    RgbImage::from_rgba8(w, h, &rgba)
}
