use std::fs;

use repo_rules::json::Json;
use repo_rules::scanned_assets::sha256_hex;

use super::*;

fn provenance_field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key}:");
    text.lines()
        .find_map(|line| line.strip_prefix(&prefix).map(str::trim))
}

/// A real unmodified Blender export (`AttenuationTest.glb`, Khronos glTF Blender
/// I/O v1.5.17) imports from disk with pinned material, vertex, and triangle
/// counts, upright +Y extent, preserved transmission/volume material parameters,
/// and the exact expected warning list.
/// (Acceptance row: blender_export_imports_with_pinned_counts >= 1 material.)
#[test]
fn blender_export_imports_with_pinned_counts() {
    let glb_path = tests::blender_fixture_dir().join("attenuation_test.glb");
    let bytes = fs::read(&glb_path).expect("read committed Blender .glb fixture");
    let parsed = Glb::parse(&bytes).expect("parse Blender .glb container");
    let generator = parsed
        .json
        .get("asset")
        .and_then(|a| a.get("generator"))
        .and_then(Json::as_str);
    assert_eq!(generator, Some("Khronos glTF Blender I/O v1.5.17"));

    let out = import_gltf_path_with_options(&glb_path, &ImportOptions::default())
        .expect("import real Blender .glb from disk");

    let material_count = out.model.parts.len();
    assert!(
        material_count >= 1,
        "expected at least 1 imported material, got {material_count}"
    );
    assert_eq!(material_count, 18);
    assert_eq!(out.model.vertex_count(), 584);
    assert_eq!(out.model.triangle_count(), 292);
    assert_eq!(out.model.encode().len(), 21_784);

    let bounds = out.model.bounds();
    let size = bounds.max - bounds.min;
    assert!((size.x - 20.0).abs() < 1e-4, "size.x={}", size.x);
    assert!((size.y - 20.0).abs() < 1e-4, "size.y={}", size.y);
    assert!((size.z - 4.0).abs() < 1e-4, "size.z={}", size.z);
    assert!(
        size.y >= size.x && size.y > size.z,
        "expected model upright on +Y, got {size:?}"
    );

    assert!(
        out.model
            .parts
            .iter()
            .any(|p| p.material.transmission > 0.0 && p.material.attenuation_distance > 0.0),
        "expected KHR_materials_transmission / KHR_materials_volume factors to survive import"
    );

    assert_eq!(
        out.warnings,
        vec![
            "3 texture image(s) ignored: only material colour, roughness and metalness are imported",
            "material \"LabelMaterial\": baseColorTexture ignored, factors kept",
            "material \"R3_ThicknessTex_Mat\": thicknessTexture ignored, attenuation factors kept",
            "material \"FlatBackdrop\": baseColorTexture ignored, factors kept",
        ]
    );
}

/// The committed provenance sidecar (`attenuation_test.import.txt`) records the
/// exact SHA-256 digest, byte size, and `asset.generator` of the `.glb` fixture
/// on disk, with zero mismatches.
/// (Acceptance row: blender_fixture_provenance_matches_bytes = 0 mismatches.)
#[test]
fn blender_fixture_provenance_matches_bytes() {
    let dir = tests::blender_fixture_dir();
    let glb_path = dir.join("attenuation_test.glb");
    let prov_path = dir.join("attenuation_test.import.txt");
    let bytes = fs::read(&glb_path).expect("read committed Blender .glb fixture");
    let prov = fs::read_to_string(&prov_path).expect("read Blender fixture provenance");

    let recorded_sha = provenance_field(&prov, "sha256").expect("sha256 field in provenance");
    let actual_sha = sha256_hex(&bytes);
    let mismatches = usize::from(recorded_sha != actual_sha);
    assert_eq!(
        mismatches, 0,
        "provenance sha256 {recorded_sha} != actual {actual_sha}"
    );

    let recorded_bytes: usize = provenance_field(&prov, "bytes")
        .expect("bytes field in provenance")
        .parse()
        .expect("numeric bytes field");
    assert_eq!(bytes.len(), recorded_bytes);

    let parsed = Glb::parse(&bytes).expect("parse Blender .glb container");
    let actual_generator = parsed
        .json
        .get("asset")
        .and_then(|a| a.get("generator"))
        .and_then(Json::as_str)
        .expect("asset.generator in .glb");
    assert_eq!(provenance_field(&prov, "generator"), Some(actual_generator));
    assert!(provenance_field(&prov, "license").is_some_and(|s| s.contains("CC-BY-4.0")));
    assert!(provenance_field(&prov, "source").is_some_and(|s| s.contains("https://")));
}
