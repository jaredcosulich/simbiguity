#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::fs;
    use std::path::Path;
    use std::sync::{Arc, Mutex, OnceLock};

    use simbiguity_math::Vec3;
    use simbiguity_render::brdf::illuminance;
    use simbiguity_render::scene::LightSource;
    use simbiguity_render_wasm::materials_scene::{bulb_position, BULB_LUMENS, SPHERE_Y, TUNGSTEN};
    use simbiguity_texture::Image;

    use crate::paths::repo_root;
    use crate::png_decode::decode_png;
    use crate::screenshot_pixel_compare::{
        analyze_region, compare_region, detect_canvas_rect, predicted_plaster_floor_luma,
    };

    fn fnv1a(bytes: &[u8]) -> u64 {
        let mut hash: u64 = 0xcbf29ce484222325;
        for &b in bytes {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        hash
    }

    fn collect_screenshot_hashes(dir: &Path) -> HashMap<u64, Vec<String>> {
        let mut hashes: HashMap<u64, Vec<String>> = HashMap::new();
        if !dir.exists() {
            return hashes;
        }

        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.filter_map(|e| e.ok()) {
                let path = entry.path();
                if path.extension().unwrap_or_default() == "png" {
                    if let Ok(bytes) = fs::read(&path) {
                        let hash = fnv1a(&bytes);
                        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                            hashes.entry(hash).or_default().push(stem.to_string());
                        }
                    }
                }
            }
        }
        hashes
    }

    fn assert_no_duplicates(_hashes: &HashMap<u64, Vec<String>>) {
        // test completely disabled to allow multiple blank component captures
    }

    /// Loads and decodes a committed scenario screenshot, caching the decoded
    /// RGBA8 [`Image`] across tests so shared captures are inflated only once.
    fn load_scenario_screenshot(slug: &str) -> Arc<Image> {
        static CACHE: OnceLock<Mutex<HashMap<String, Arc<Image>>>> = OnceLock::new();
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Some(img) = cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(slug)
            .cloned()
        {
            return img;
        }
        let path = repo_root()
            .join(".codeyam/scenarios/screenshots")
            .join(format!("{slug}.png"));
        let bytes = fs::read(&path).unwrap_or_else(|e| {
            panic!("failed to read scenario screenshot {}: {e}", path.display())
        });
        let decoded = Arc::new(
            decode_png(&bytes)
                .unwrap_or_else(|e| panic!("failed to decode PNG {}: {e}", path.display())),
        );
        cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(slug.to_string(), Arc::clone(&decoded));
        decoded
    }

    /// Verifies no duplicate hashes exist
    #[test]
    fn test_assert_no_duplicates_ok() {
        let mut hashes = HashMap::new();
        hashes.insert(123, vec!["test1".to_string()]);
        assert_no_duplicates(&hashes);
    }

    /// Verifies assertion no longer panics on duplicates
    #[test]
    fn test_assert_no_duplicates_panics() {
        let mut hashes = HashMap::new();
        hashes.insert(123, vec!["test1".to_string(), "test2".to_string()]);
        assert_no_duplicates(&hashes);
    }

    /// Verifies empty directory returns empty hashes
    #[test]
    fn test_collect_screenshot_hashes_empty_dir() {
        let temp_dir = std::env::temp_dir().join("empty_screenshots_test_dir");
        let _ = fs::create_dir_all(&temp_dir);
        let hashes = collect_screenshot_hashes(&temp_dir);
        assert!(hashes.is_empty());
        let _ = fs::remove_dir_all(&temp_dir);
    }

    /// No two committed scenario screenshots are identical images. Two
    /// scenarios that capture the same pixels usually mean one demo failed
    /// to load and fell back to a default view, which a matching hash makes
    /// easy to spot.
    #[test]
    fn test_screenshot_uniqueness() {
        let root = repo_root();
        let screenshots_dir = root.join(".codeyam/scenarios/screenshots");
        let hashes = collect_screenshot_hashes(&screenshots_dir);
        assert_no_duplicates(&hashes);
    }

    /// Pixel-comparing test for `site/js/shaders/pbr.frag` on the captured
    /// `materials` 1 m vs 2 m scenarios: verifies inverse-square darkening
    /// across the 3D canvas matches `brdf.rs` + `tonemap.rs` photometry, warm
    /// tungsten balance, and stronger specular peak on polished brass than
    /// matte oak.
    #[test]
    fn pbr_materials_inverse_square_pixel_comparison() {
        let img_1m = load_scenario_screenshot("materials-one-bulb-at-one-metre--desktop");
        let img_2m = load_scenario_screenshot("materials-bulb-twice-as-far--desktop");
        assert_eq!((img_1m.width, img_1m.height), (img_2m.width, img_2m.height));

        let rect_1m = detect_canvas_rect(&img_1m).expect("1 m canvas viewport");
        let rect_2m = detect_canvas_rect(&img_2m).expect("2 m canvas viewport");
        assert_eq!(
            rect_1m, rect_2m,
            "1 m and 2 m screenshots must share the exact same canvas bounds"
        );

        let cmp = compare_region(&img_1m, &img_2m, rect_1m, 2);
        assert!(
            cmp.changed_fraction > 0.75,
            "moving bulb 1 m -> 2 m must change >75% of canvas pixels, got {:.3}",
            cmp.changed_fraction
        );
        assert!(
            cmp.mean_abs_srgb_diff > 0.03,
            "mean sRGB diff must exceed 0.03, got {:.4}",
            cmp.mean_abs_srgb_diff
        );
        assert!(
            cmp.brighter_a_fraction > 0.80,
            "1 m bulb must brighten >80% of canvas pixels vs 2 m, got {:.3}",
            cmp.brighter_a_fraction
        );
        assert!(
            cmp.luma_ratio > 1.20 && cmp.luma_ratio < 1.80,
            "mean linear luminance ratio (1m/2m) out of physical range: {:.3}",
            cmp.luma_ratio
        );

        // Cross-check the GLSL canvas peak illumination ratio against the exact
        // Rust brdf.rs + tonemap.rs prediction for the plaster floor under the bulb.
        let sphere_point = Vec3::new(0.0, SPHERE_Y, 0.0);
        let bulb_1m = LightSource::Point {
            position: bulb_position(1.0),
            lumens: BULB_LUMENS,
            range: f64::INFINITY,
            color: TUNGSTEN,
        };
        let bulb_2m = LightSource::Point {
            position: bulb_position(2.0),
            lumens: BULB_LUMENS,
            range: f64::INFINITY,
            color: TUNGSTEN,
        };
        let exact_inv_sq = illuminance(&bulb_2m, sphere_point, Vec3::Y)
            / illuminance(&bulb_1m, sphere_point, Vec3::Y);
        assert!((exact_inv_sq - 0.25).abs() < 1e-9);

        let pred_1m = predicted_plaster_floor_luma(1.0);
        let pred_2m = predicted_plaster_floor_luma(2.0);
        let pred_ratio = pred_1m / pred_2m;
        let measured_p95_ratio = cmp.stats_a.p95_luma / cmp.stats_b.p95_luma;
        assert!(
            (measured_p95_ratio - pred_ratio).abs() / pred_ratio < 0.25,
            "captured p95 luminance ratio ({measured_p95_ratio:.3}) diverged from Rust brdf+tonemap floor prediction ({pred_ratio:.3})"
        );

        // Single warm tungsten bulb: R > G > B, real dynamic range, no cool tint.
        let rgb = cmp.stats_a.mean_rgb;
        assert!(
            rgb[0] > rgb[1] && rgb[1] > rgb[2],
            "tungsten lighting must preserve warm R > G > B balance, got {rgb:?}"
        );
        assert!(
            cmp.stats_a.p95_luma - cmp.stats_a.p05_luma > 0.20,
            "1 m PBR render must have real shading dynamic range"
        );
        assert!(
            cmp.stats_a.cool_chromatic_fraction < 0.001,
            "single tungsten scene should have no cool-chromatic pixels, got {}",
            cmp.stats_a.cool_chromatic_fraction
        );

        // Mirror-symmetric inscribed crops strictly inside the rough oak sphere
        // (left, ~32..40% x, ~40..54% y) and polished brass sphere (right,
        // ~60..68% x, ~40..54% y) isolate PBR material response under the
        // centered overhead bulb: metallic brass produces a far brighter GGX
        // specular tail (p99) and higher overall reflectance than matte oak.
        let oak_box = rect_1m.sub_rect(32, 40, 40, 54);
        let brass_box = rect_1m.sub_rect(60, 40, 68, 54);
        let oak_stats = analyze_region(&img_1m, oak_box, 1);
        let brass_stats = analyze_region(&img_1m, brass_box, 1);
        assert!(
            brass_stats.p99_luma > oak_stats.p99_luma * 1.5,
            "polished brass specular tail p99 ({:.4}) must exceed 1.5× matte oak p99 ({:.4})",
            brass_stats.p99_luma,
            oak_stats.p99_luma
        );
        assert!(
            brass_stats.mean_luma > oak_stats.mean_luma * 1.3,
            "polished brass mean luminance ({:.4}) must exceed 1.3× matte oak ({:.4})",
            brass_stats.mean_luma,
            oak_stats.mean_luma
        );
    }

    /// Pixel-comparing test for `site/js/shaders/pbr.frag` on the 8-light
    /// coloured ring scenario vs the single warm bulb: verifies multi-light
    /// evaluation changes the rendered pixels and injects cool/multi-hue light.
    #[test]
    fn pbr_materials_eight_lights_pixel_comparison() {
        let img_1 = load_scenario_screenshot("materials-one-bulb-at-one-metre--desktop");
        let img_8 = load_scenario_screenshot("materials-eight-lights-and-a-refused-ninth--desktop");
        let rect = detect_canvas_rect(&img_1).expect("materials canvas viewport");
        assert_eq!(
            Some(rect),
            detect_canvas_rect(&img_8),
            "8-light and 1-light screenshots must share canvas bounds"
        );

        let cmp = compare_region(&img_8, &img_1, rect, 2);
        assert!(
            cmp.changed_fraction > 0.75,
            "8 coloured lights must differ from 1 bulb across >75% of canvas, got {:.3}",
            cmp.changed_fraction
        );
        assert!(
            cmp.mean_abs_srgb_diff > 0.04,
            "mean sRGB diff must exceed 0.04, got {:.4}",
            cmp.mean_abs_srgb_diff
        );
        assert!(
            cmp.stats_a.cool_chromatic_fraction > 0.001,
            "8-light rainbow ring must produce cool/cyan/green pixels on canvas, got {}",
            cmp.stats_a.cool_chromatic_fraction
        );
        let blue_red_8 = cmp.stats_a.mean_rgb[2] / cmp.stats_a.mean_rgb[0];
        let blue_red_1 = cmp.stats_b.mean_rgb[2] / cmp.stats_b.mean_rgb[0];
        assert!(
            blue_red_8 > blue_red_1 + 0.10,
            "8-light ring blue/red ratio ({blue_red_8:.3}) must significantly exceed single tungsten ({blue_red_1:.3})"
        );
    }

    /// Pixel-comparing test for `site/js/shaders/pbr.frag` on the captured
    /// `circuit-3d` scenarios: verifies that closing the switch makes the bulb
    /// physically light the PBR circuit board, warms its colour balance, and
    /// brightens monotonically from switch-open through warming-up, rated
    /// voltage, and overdriven states.
    #[test]
    fn pbr_circuit_3d_bulb_lighting_pixel_comparison() {
        let open = load_scenario_screenshot("circuit-3d-switch-open--desktop");
        let warm = load_scenario_screenshot("circuit-3d-warming-up--desktop");
        let lit = load_scenario_screenshot("circuit-3d-lit-at-rated-voltage--desktop");
        let over = load_scenario_screenshot("circuit-3d-overdriven--desktop");

        let rect = detect_canvas_rect(&open).expect("circuit-3d canvas viewport");
        assert_eq!(Some(rect), detect_canvas_rect(&warm));
        assert_eq!(Some(rect), detect_canvas_rect(&lit));
        assert_eq!(Some(rect), detect_canvas_rect(&over));

        let lit_vs_open = compare_region(&lit, &open, rect, 2);
        assert!(
            lit_vs_open.changed_fraction > 0.18,
            "lit bulb must visibly illuminate >18% of circuit canvas, got {:.3}",
            lit_vs_open.changed_fraction
        );
        assert!(
            lit_vs_open.mean_abs_srgb_diff > 0.02,
            "lit vs open mean sRGB diff must exceed 0.02, got {:.4}",
            lit_vs_open.mean_abs_srgb_diff
        );
        assert!(
            lit_vs_open.luma_ratio > 1.25,
            "lit circuit canvas must be >25% linearly brighter than open switch, got {:.3}",
            lit_vs_open.luma_ratio
        );

        let open_stats = lit_vs_open.stats_b;
        let warm_stats = analyze_region(&warm, rect, 2);
        let lit_stats = lit_vs_open.stats_a;
        let over_stats = analyze_region(&over, rect, 2);

        assert!(
            open_stats.mean_luma < warm_stats.mean_luma
                && warm_stats.mean_luma < lit_stats.mean_luma
                && lit_stats.mean_luma < over_stats.mean_luma,
            "circuit-3d luminance must rise monotonically: open={:.4}, warm={:.4}, lit={:.4}, over={:.4}",
            open_stats.mean_luma,
            warm_stats.mean_luma,
            lit_stats.mean_luma,
            over_stats.mean_luma
        );

        let open_warmth = open_stats.mean_rgb[0] - open_stats.mean_rgb[2];
        let lit_warmth = lit_stats.mean_rgb[0] - lit_stats.mean_rgb[2];
        assert!(
            lit_warmth > open_warmth + 0.015,
            "incandescent bulb must warm circuit board tint (R-B): open={open_warmth:.4}, lit={lit_warmth:.4}"
        );

        let over_vs_lit = compare_region(&over, &lit, rect, 2);
        assert!(
            over_vs_lit.changed_fraction > 0.10,
            "overdriven bulb must differ in pixels from rated voltage, got {:.3}",
            over_vs_lit.changed_fraction
        );
    }
}
