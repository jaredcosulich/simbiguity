//! Integration test verifying that downstream projects (such as The House of
//! Ambiguity) can call FLIP and the reference renderer directly through the
//! `simbiguity` facade without depending on `xtask`.

use simbiguity::math::{Mat4, Vec3};
use simbiguity::reference::{flip, render_live, render_reference_with_seed, RgbImage};
use simbiguity::render::scene::{LightSource, Material, Scene};
use simbiguity::render::{Look, Mesh, OrbitCamera};

/// A caller outside `xtask` computes FLIP between two images and compares a
/// live render against a path-traced reference through `simbiguity::reference`.
#[test]
fn house_can_call_flip_from_the_facade() {
    let black = RgbImage::solid(8, 8, [0.0, 0.0, 0.0]);
    let white = RgbImage::solid(8, 8, [1.0, 1.0, 1.0]);
    let (same, _) = flip(&black, &black);
    let (contrast, _) = flip(&black, &white);
    assert!(same < 1e-9, "identical images gave FLIP {same}");
    assert!(
        (contrast - 1.0).abs() <= 0.01,
        "black vs white gave FLIP {contrast}"
    );

    let mut scene = Scene::new();
    let floor = scene.add_mesh(Mesh::cuboid(Vec3::new(4.0, 0.2, 4.0)));
    scene.add_node(
        floor,
        Mat4::translation(Vec3::new(0.0, -0.1, 0.0)),
        Material::pbr([0.5, 0.5, 0.5], 0.8, 0.0),
    );
    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(0.3, 0.9, 0.3).normalize().unwrap_or(Vec3::Y),
        lux: 4_000.0,
        color: [1.0, 0.98, 0.94],
    });
    scene.ev100 = 9.0;
    scene.ambient_lux = 300.0;
    Look::realistic().apply_to_scene(&mut scene);

    let cam = OrbitCamera {
        target: Vec3::new(0.0, 0.2, 0.0),
        distance: 2.5,
        yaw: 0.4,
        pitch: 0.35,
        ..OrbitCamera::default()
    };

    let (live, _gbuf) = render_live(&scene, &cam, 8, 6);
    let reference = render_reference_with_seed(&scene, &cam, 8, 6, 2, 0);
    let (err, heatmap) = flip(&reference, &live);
    assert!((0.0..=1.0).contains(&err), "out-of-range FLIP {err}");
    assert_eq!(heatmap.len(), 48);
}

/// Expands `pub use path::{a, b}` lines in an `api/*.txt` snapshot into
/// individual canonical public-item entries so additive grouped re-exports
/// and inline-vs-file `pub mod prelude` splits compare cleanly.
fn expand_api_items(contents: &str) -> std::collections::BTreeSet<String> {
    let mut items = std::collections::BTreeSet::new();
    for line in contents.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let canonical = line
            .strip_prefix("lib.rs: mod prelude :: ")
            .map(|rest| format!("prelude.rs: {rest}"))
            .unwrap_or_else(|| line.to_string());
        if let Some((prefix, rest)) = canonical.split_once("::{") {
            if let Some(inner) = rest.strip_suffix('}') {
                for member in inner.split(',').map(str::trim).filter(|m| !m.is_empty()) {
                    items.insert(format!("{prefix}::{member}"));
                }
                continue;
            }
        }
        items.insert(canonical);
    }
    items
}

/// Public API changes in `api/simbiguity.txt`, `api/simbiguity-colour.txt`,
/// and `api/simbiguity-chemistry.txt` must be strictly additive — zero public
/// items renamed, removed, or changed (`breaking_changes == 0`).
#[test]
fn breaking_changes() {
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root");

    let mut broken = Vec::new();

    // Check every modified public API file against HEAD (when git is available)
    // to confirm zero items were renamed, removed, or altered.
    for rel in [
        "api/simbiguity.txt",
        "api/simbiguity-colour.txt",
        "api/simbiguity-chemistry.txt",
    ] {
        let current_text = std::fs::read_to_string(root.join(rel))
            .unwrap_or_else(|e| panic!("failed to read {rel}: {e}"));
        let current_items = expand_api_items(&current_text);

        if let Ok(output) = std::process::Command::new("git")
            .args(["show", &format!("HEAD:{rel}")])
            .current_dir(root)
            .output()
        {
            if output.status.success() {
                let base_text = String::from_utf8_lossy(&output.stdout);
                for item in expand_api_items(&base_text) {
                    if !current_items.contains(&item) {
                        broken.push(format!("{rel}: removed/changed `{item}`"));
                    }
                }
            }
        }
    }

    // Also verify the required new public facade and API additions are present.
    let facade_items = expand_api_items(
        &std::fs::read_to_string(root.join("api/simbiguity.txt")).expect("read api/simbiguity.txt"),
    );
    for required in [
        "lib.rs: pub use simbiguity_reference as reference",
        "lib.rs: pub use simbiguity_colour as colour",
        "lib.rs: pub use simbiguity_chemistry as chemistry",
        "lib.rs: pub use simbiguity_render as render",
        "lib.rs: pub fn version() -> &'static str",
    ] {
        if !facade_items.contains(required) {
            broken.push(format!("api/simbiguity.txt: missing `{required}`"));
        }
    }

    assert_eq!(
        broken.len(),
        0,
        "expected 0 breaking API changes, found {}: {broken:?}",
        broken.len()
    );
}
