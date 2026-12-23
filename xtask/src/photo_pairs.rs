//! Photo-versus-render ingestion, GPU capture, and scoring command
//! (`cargo run -p xtask -- photo-pairs`).
//!
//! ## Self-taken photos: the capture protocol
//!
//! 1. **Camera.** Any camera or phone that has a manual ("pro") mode. Shoot
//!    RAW+JPEG if possible. Turn off HDR, Night mode, scene detection, beauty
//!    filters, and any multi-frame merging; these make a photo that no single
//!    exposure produced.
//! 2. **Fix every dial and write it down.** Manual ISO, shutter, and aperture;
//!    white balance fixed (5500 K for sun, 2700 K setting **off** for the
//!    candle so its true warmth shows, or "Daylight" everywhere). Focus
//!    manually on the subject. Record the focal length in 35 mm equivalent;
//!    phones report it in EXIF as `FocalLengthIn35mmFilm`.
//! 3. **Tripod and tape measure.** Measure camera-to-subject distance, camera
//!    height above the table, and the downward tilt (a phone level app is
//!    fine). These become the demo's `cam=` pose.
//! 4. **Calibration frame.** Before the gallery frame, take one frame in the
//!    same light with an 18 % grey card (and a ColorChecker if available)
//!    where the subject will be, plus a ruler for scale. It is not published;
//!    it is used to check white balance and exposure.
//! 5. **Bracket.** Three frames at −2, 0, and +2 EV. The 0 EV frame is the
//!    gallery photo; the others allow an HDR merge later.
//! 6. **Scene and its numbers.** Plain matte background (black card for candle
//!    and soap film, mid-grey for the pendulum). Measure what the simulation
//!    needs: candle diameter and wick length; pendulum length and release
//!    angle (shutter 1/15 s so the blur is visible and comparable with
//!    `PhysicalCamera::blur_length`); soap-film frame size and the light
//!    behind it; glass diameter, water depth, and the date, time, and latitude
//!    to 1° so the sun elevation can be computed.
//! 7. **Privacy.** No people, faces, windows showing a street, brands, or
//!    labels. GPS is never committed: this ingest tool reads only the
//!    camera-setting EXIF tags and writes a fresh PNG with no metadata chunks,
//!    and `repo_rules::reference_photos` checks that.
//! 8. **Sidecar.** One `site/compare/pairs/<id>.toml` per photo holds the
//!    settings above, the crop rectangle, and the photographer's CC0
//!    dedication.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use repo_rules::reference_photos::{
    audit_compare_not_loaded_by_demos, audit_compare_png_metadata, audit_reference_photo_budgets,
    audit_reference_photos, ALLOWED_LICENSES,
};
use repo_rules::sha256::sha256_hex;
use simbiguity_reference::photo_match::{crop_rgb, resize_rgb, score_pair, PhotoPairScore, Rect};
use simbiguity_reference::{FloatImage, RgbImage};
use simbiguity_texture::Image;

use crate::fit_material_fetch::curl_download;
use crate::jpeg_decode::{decode_jpeg, read_exif_camera, ExifCamera};
pub use crate::photo_pairs_sidecar::{load_sidecars, resolve_camera, PairSidecar, ResolvedCamera};
use crate::png_decode::decode_png;
use crate::realism_floors::{parse_floors, DemoFloor};

/// Maximum shipped image width for `site/compare/` PNGs.
pub const MAX_SHIPPED_WIDTH: u32 = 640;

/// Outcome of evaluating one pair against its advisory floors in `site/realism-floor.txt`.
#[derive(Debug, Clone, PartialEq)]
pub struct PhotoPairFloorCheck {
    pub id: String,
    pub within_advisory: bool,
    pub advisories: Vec<String>,
}

/// Converts a bottom-to-top RGBA8 [`Image`] (from [`decode_jpeg`] or
/// [`decode_png`]) into a top-to-bottom [`RgbImage`].
pub fn image_to_rgb_top_down(img: &Image) -> RgbImage {
    let w = img.width;
    let h = img.height;
    let mut pixels = Vec::with_capacity((w as usize) * (h as usize));
    for y in 0..h {
        let src_y = h - 1 - y;
        for x in 0..w {
            let px = img.get(x, src_y);
            pixels.push([
                f64::from(px[0]) / 255.0,
                f64::from(px[1]) / 255.0,
                f64::from(px[2]) / 255.0,
            ]);
        }
    }
    RgbImage {
        width: w,
        height: h,
        pixels,
    }
}

/// Decodes a JPEG or PNG photograph and extracts camera-only EXIF settings.
pub fn decode_photo_bytes(bytes: &[u8]) -> Result<(RgbImage, ExifCamera), String> {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let exif = read_exif_camera(bytes).unwrap_or_default();
        let img = decode_jpeg(bytes)?;
        Ok((image_to_rgb_top_down(&img), exif))
    } else {
        let img = decode_png(bytes)?;
        Ok((image_to_rgb_top_down(&img), ExifCamera::default()))
    }
}

/// Crops `rgb` to `crop` (when provided) and scales down to at most `max_width`
/// pixels wide while preserving aspect ratio.
pub fn prepare_shipped_rgb(rgb: &RgbImage, crop: Option<[u32; 4]>, max_width: u32) -> RgbImage {
    let cropped = match crop {
        Some([x, y, w, h]) if w > 0 && h > 0 => crop_rgb(
            rgb,
            Rect {
                x,
                y,
                width: w,
                height: h,
            },
        ),
        _ => rgb.clone(),
    };
    let cap = max_width.max(1);
    if cropped.width <= cap {
        return cropped;
    }
    let target_h = ((f64::from(cropped.height) * f64::from(cap) / f64::from(cropped.width)).round()
        as u32)
        .max(1);
    resize_rgb(&cropped, cap, target_h)
}

/// Fetches a pinned external photograph into `cache_dir` using `curl` and
/// refuses if the downloaded bytes do not match `expected_sha256`.
pub fn fetch_pinned_photo(
    cache_dir: &Path,
    id: &str,
    url: &str,
    expected_sha256: &str,
) -> Result<Vec<u8>, String> {
    fs::create_dir_all(cache_dir).map_err(|e| format!("creating {}: {e}", cache_dir.display()))?;
    let dest = cache_dir.join(format!("{id}.orig"));
    if !dest.exists() {
        curl_download(url, &dest)?;
    }
    let bytes = fs::read(&dest).map_err(|e| format!("reading {}: {e}", dest.display()))?;
    let actual = sha256_hex(&bytes);
    if actual != expected_sha256 {
        return Err(format!(
            "SHA-256 mismatch for {id} ({url}): got {actual}, expected {expected_sha256}"
        ));
    }
    Ok(bytes)
}

/// Checks one scored pair against its advisory floors (`photo-<id>` in
/// `site/realism-floor.txt`).
pub fn check_pair_against_floor(
    id: &str,
    score: &PhotoPairScore,
    floors: &BTreeMap<String, DemoFloor>,
) -> PhotoPairFloorCheck {
    let key = format!("photo-{id}");
    let floor = floors.get(&key);
    let max_gap = floor.and_then(|f| f.max_gap).unwrap_or(1.0);
    let max_de = floor.and_then(|f| f.max_delta_e).unwrap_or(10.0);
    let max_flip = floor.and_then(|f| f.max_flip).unwrap_or(0.45);

    let mut advisories = Vec::new();
    if score.exposure_gap_stops.abs() > max_gap {
        advisories.push(format!(
            "{key}: exposure gap {:+.2} stops exceeds advisory floor ±{max_gap:.2}",
            score.exposure_gap_stops
        ));
    }
    if score.delta_e_mean > max_de {
        advisories.push(format!(
            "{key}: mean ΔE00 {:.2} exceeds advisory floor {max_de:.2}",
            score.delta_e_mean
        ));
    }
    if score.flip_glance > max_flip {
        advisories.push(format!(
            "{key}: glance FLIP {:.3} exceeds advisory floor {max_flip:.3}",
            score.flip_glance
        ));
    }
    PhotoPairFloorCheck {
        id: id.to_string(),
        within_advisory: advisories.is_empty(),
        advisories,
    }
}

/// Scores an in-memory photograph and render pair and writes metadata-free PNG
/// bytes for both images alongside the computed [`PhotoPairScore`].
pub fn ingest_and_score_in_memory(
    photo_bytes: &[u8],
    render_srgb: &RgbImage,
    render_hdr: &FloatImage,
    sidecar: &PairSidecar,
) -> Result<(Vec<u8>, Vec<u8>, ResolvedCamera, PhotoPairScore), String> {
    let (decoded_photo, exif) = decode_photo_bytes(photo_bytes)?;
    let camera = resolve_camera(sidecar, exif);
    let photo_ready = prepare_shipped_rgb(&decoded_photo, sidecar.crop, MAX_SHIPPED_WIDTH);
    let render_ready = resize_rgb(render_srgb, photo_ready.width, photo_ready.height);
    let region = Rect::from_normalized(
        photo_ready.width,
        photo_ready.height,
        sidecar.subject_region,
    );
    let score = score_pair(&photo_ready, &render_ready, render_hdr, region);
    let photo_png = photo_ready.encode_png();
    let render_png = render_ready.encode_png();
    Ok((photo_png, render_png, camera, score))
}

fn capture_demo_gpu_pair(
    root: &Path,
    demo: &str,
    hash: &str,
) -> Result<(RgbImage, FloatImage), String> {
    let script = root.join("scripts/realism/capture-demo.js");
    let out_dir = root.join("target/xtask/photo-pairs-capture").join(demo);
    fs::create_dir_all(&out_dir).map_err(|e| format!("creating {}: {e}", out_dir.display()))?;
    let status = Command::new("node")
        .arg(&script)
        .args(["--demo", demo, "--hash", hash, "--out-dir"])
        .arg(&out_dir)
        .status()
        .map_err(|e| format!("running {}: {e}", script.display()))?;
    if !status.success() {
        return Err(format!("capture-demo.js failed for `{demo}` ({hash})"));
    }
    let sbf3_path = out_dir.join(format!("{demo}.sbf3"));
    let sbf3_bytes =
        fs::read(&sbf3_path).map_err(|e| format!("reading {}: {e}", sbf3_path.display()))?;
    let hdr = FloatImage::decode_sbf3(&sbf3_bytes)?;
    let srgb = hdr.to_srgb_tonemapped();
    Ok((srgb, hdr))
}

/// Runs `cargo run -p xtask -- photo-pairs [--check]`.
pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let check_only = args.iter().any(|a| a == "--check");

    let floors_text = fs::read_to_string(root.join("site/realism-floor.txt"))
        .map_err(|e| format!("reading site/realism-floor.txt: {e}"))?;
    let floors = parse_floors(&floors_text)?;

    let sidecars = load_sidecars(root)?;
    if sidecars.is_empty() {
        return Err("no pair sidecars found under site/compare/pairs/".into());
    }

    if check_only {
        let photo_audit = audit_reference_photos(root)?;
        if !photo_audit.violations.is_empty() {
            return Err(photo_audit.violations.join("\n"));
        }
        let meta_violations = audit_compare_png_metadata(root)?;
        if !meta_violations.is_empty() {
            return Err(meta_violations.join("\n"));
        }
        let isolation_violations = audit_compare_not_loaded_by_demos(root)?;
        if !isolation_violations.is_empty() {
            return Err(isolation_violations.join("\n"));
        }
        let budget_audit = audit_reference_photo_budgets(root)?;
        if !budget_audit.violations.is_empty() {
            return Err(budget_audit.violations.join("\n"));
        }
        eprintln!(
            "photo-pairs --check: OK ({} sidecars, {} pairs audited, {} images, {} bytes total)",
            sidecars.len(),
            photo_audit.pairs_checked,
            budget_audit.image_count,
            budget_audit.total_bytes
        );
        return Ok(());
    }

    let cache_dir = root.join("target/xtask/photo-pairs-cache");
    let images_dir = root.join("site/compare/images");
    for sidecar in &sidecars {
        if sidecar.status == "photo-wanted" {
            eprintln!("photo-pairs: `{}` is photo-wanted — skipping", sidecar.id);
            continue;
        }
        if let Some(lic) = &sidecar.license {
            if !ALLOWED_LICENSES.contains(&lic.as_str()) {
                return Err(format!(
                    "pair `{}` has disallowed licence `{lic}`",
                    sidecar.id
                ));
            }
        }
        let photo_bytes = if let Some(local) = &sidecar.local_photo {
            let p = root.join(local);
            fs::read(&p).map_err(|e| format!("reading {}: {e}", p.display()))?
        } else if let (Some(url), Some(sha)) = (&sidecar.source_url, &sidecar.original_sha256) {
            fetch_pinned_photo(&cache_dir, &sidecar.id, url, sha)?
        } else {
            return Err(format!(
                "pair `{}` needs `photo_path` or `source_url` + `original_sha256`",
                sidecar.id
            ));
        };

        let (render_srgb, render_hdr) = capture_demo_gpu_pair(root, &sidecar.demo, &sidecar.hash)?;
        let (photo_png, render_png, _cam, score) =
            ingest_and_score_in_memory(&photo_bytes, &render_srgb, &render_hdr, sidecar)?;

        fs::create_dir_all(&images_dir)
            .map_err(|e| format!("creating {}: {e}", images_dir.display()))?;
        fs::write(
            images_dir.join(format!("{}-photo.png", sidecar.id)),
            &photo_png,
        )
        .map_err(|e| format!("writing photo png for {}: {e}", sidecar.id))?;
        fs::write(
            images_dir.join(format!("{}-render.png", sidecar.id)),
            &render_png,
        )
        .map_err(|e| format!("writing render png for {}: {e}", sidecar.id))?;

        let floor_check = check_pair_against_floor(&sidecar.id, &score, &floors);
        eprintln!(
            "photo-pairs: `{}` gap={:+.2} stops, ΔE00={:.2}, FLIP={:.3} ({})",
            sidecar.id,
            score.exposure_gap_stops,
            score.delta_e_mean,
            score.flip_glance,
            if floor_check.within_advisory {
                "within advisory floors"
            } else {
                "over advisory floor"
            }
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::repo_root;
    use crate::photo_pairs_sidecar::parse_pair_sidecar;
    use repo_rules::reference_photos::find_png_metadata_chunks;

    fn synthetic_pair(exposure_scale_render: f32) -> (Vec<u8>, RgbImage, FloatImage, PairSidecar) {
        let w = 32u32;
        let h = 24u32;
        let pixels: Vec<[f32; 3]> = (0..(w * h) as usize)
            .map(|i| {
                let x = (i as u32 % w) as f32 / w as f32;
                let y = (i as u32 / w) as f32 / h as f32;
                [0.25 + 0.35 * x, 0.20 + 0.25 * y, 0.18 + 0.15 * x]
            })
            .collect();
        let photo_hdr = FloatImage {
            width: w,
            height: h,
            exposure_scale: 1.0,
            pixels: pixels.clone(),
        };
        let render_hdr = FloatImage {
            width: w,
            height: h,
            exposure_scale: exposure_scale_render,
            pixels,
        };
        let photo_srgb = photo_hdr.to_srgb_tonemapped();
        let render_srgb = render_hdr.to_srgb_tonemapped();
        let photo_png = photo_srgb.encode_png();
        let sidecar = parse_pair_sidecar(
            r##"
id = "candle"
title = "Candle in a dark room"
demo = "flames"
hash = "#scene=evening&lens=50,5.9&t=5"
status = "scored"

[camera]
focal_35mm = 50
f_number = 2.8
shutter_s = 0.0166667
iso = 800

[subject]
region = [0.2, 0.2, 0.6, 0.6]
"##,
        )
        .unwrap();
        (photo_png, render_srgb, render_hdr, sidecar)
    }

    /// Synthetic in-memory pair ingestion measures exposure gap within the
    /// `<= 1.0` stops advisory floor and emits metadata-free PNGs.
    #[test]
    fn photo_pair_exposure_gap() {
        let (photo_png, render_srgb, render_hdr, sidecar) = synthetic_pair(0.85);
        let (out_photo, out_render, cam, score) =
            ingest_and_score_in_memory(&photo_png, &render_srgb, &render_hdr, &sidecar).unwrap();
        assert!((cam.focal_35mm - 50.0).abs() < 1e-6);
        assert!(score.exposure_gap_stops.abs() <= 1.0);
        assert!(find_png_metadata_chunks(&out_photo).unwrap().is_empty());
        assert!(find_png_metadata_chunks(&out_render).unwrap().is_empty());

        let floors_text = fs::read_to_string(repo_root().join("site/realism-floor.txt")).unwrap();
        let floors = parse_floors(&floors_text).unwrap();
        let check = check_pair_against_floor("candle", &score, &floors);
        assert!(
            check.within_advisory,
            "unexpected advisories: {:?}",
            check.advisories
        );
    }

    /// Synthetic in-memory pair ingestion measures subject-region mean ΔE00
    /// after exposure matching well below the `<= 10` advisory floor.
    #[test]
    fn photo_pair_delta_e() {
        let (photo_png, render_srgb, render_hdr, sidecar) = synthetic_pair(0.75);
        let (_, _, _, score) =
            ingest_and_score_in_memory(&photo_png, &render_srgb, &render_hdr, &sidecar).unwrap();
        assert!(
            score.delta_e_mean <= 10.0,
            "expected mean ΔE00 <= 10, got {:.3}",
            score.delta_e_mean
        );
    }

    /// Synthetic in-memory pair ingestion computes glance-level FLIP (10 ppd)
    /// below the `<= 0.45` advisory floor and `--check` passes against the repo.
    #[test]
    fn photo_pair_flip_glance() {
        let (photo_png, render_srgb, render_hdr, sidecar) = synthetic_pair(0.80);
        let (_, _, _, score) =
            ingest_and_score_in_memory(&photo_png, &render_srgb, &render_hdr, &sidecar).unwrap();
        let floor_limit = 0.45;
        let tolerance = 0.045;
        assert!(
            score.flip_glance <= floor_limit - tolerance,
            "expected glance FLIP <= {floor_limit} (10% margin {tolerance}), got {:.4}",
            score.flip_glance
        );

        run(&repo_root(), &[String::from("--check")]).expect("photo-pairs --check");
    }

    /// Exercises `image_to_rgb_top_down`, `decode_photo_bytes`, `prepare_shipped_rgb`,
    /// `fetch_pinned_photo`, `resolve_camera`, and `load_sidecars` directly.
    #[test]
    fn photo_pair_helpers_decode_crop_cache_and_load_sidecars() {
        let mut img = Image::new(4, 2);
        img.set(0, 1, [255, 0, 0, 255]); // top-left (y=1 in bottom-to-top)
        let rgb = image_to_rgb_top_down(&img);
        assert_eq!((rgb.width, rgb.height), (4, 2));
        assert!((rgb.pixels[0][0] - 1.0).abs() < 1e-6);

        let png = rgb.encode_png();
        let (decoded, exif) = decode_photo_bytes(&png).unwrap();
        assert_eq!((decoded.width, decoded.height), (4, 2));
        assert_eq!(exif, ExifCamera::default());

        let wide = RgbImage::solid(800, 400, [0.5, 0.5, 0.5]);
        let prepared = prepare_shipped_rgb(&wide, Some([0, 0, 800, 400]), 640);
        assert_eq!((prepared.width, prepared.height), (640, 320));

        let sidecars = load_sidecars(&repo_root()).unwrap();
        assert_eq!(sidecars.len(), 4);
        let cam = resolve_camera(
            &sidecars[0],
            ExifCamera {
                f_number: Some(2.8),
                exposure_time_s: Some(1.0 / 60.0),
                iso: Some(400),
                focal_length_mm: Some(5.0),
                focal_length_35mm: Some(26.0),
            },
        );
        assert!(cam.ev100.is_finite());

        let tmp = std::env::temp_dir().join(format!("photo-pairs-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let sample = b"cached-photo-bytes";
        fs::write(tmp.join("test-pair.orig"), sample).unwrap();
        let good_sha = sha256_hex(sample);
        let got = fetch_pinned_photo(
            &tmp,
            "test-pair",
            "https://example.invalid/x.jpg",
            &good_sha,
        )
        .unwrap();
        assert_eq!(got, sample);
        assert!(fetch_pinned_photo(
            &tmp,
            "test-pair",
            "https://example.invalid/x.jpg",
            "0000000000000000000000000000000000000000000000000000000000000000"
        )
        .is_err());
        let _ = fs::remove_dir_all(&tmp);
    }
}
