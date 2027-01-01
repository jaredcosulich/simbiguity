//! Repository tooling for simbiguity.
//!
//! ```text
//! cargo run -p xtask -- site-report [--out <path>] [--reuse-logs]
//! ```
//!
//! `site-report` runs `cargo test --no-fail-fast` for every crate under
//! `crates/`, reads each test's description comment from source, joins them
//! with the crates' `capabilities.toml` manifests and writes the engine
//! status page's data to `site/status/report.json`. Failing tests do not
//! fail the command: showing them is the point of the page.

mod assets;
mod assets_astc;
mod assets_bc3;
mod assets_compress;
#[cfg(test)]
mod assets_compress_tests;
mod assets_etc2;
mod assets_foliage;
mod assets_manifest;
mod bake;
#[cfg(test)]
mod bake_tests;
mod bench;
mod bench_fixtures;
mod bench_ratios;
mod browser_bench;
mod browser_bench_cli;
mod browser_bench_gate;
mod browser_bench_load;
mod browser_bench_parse;
#[cfg(test)]
mod budget_restore;
#[cfg(test)]
mod caustics_tests;
mod circuit_bench;
mod coverage;
mod coverage_args;
mod coverage_collect;
mod coverage_per_file;
mod coverage_report;
mod cpu_clock;
mod deflate;
mod fit_material;
mod fit_material_fetch;
mod fit_material_format;
mod fit_material_specs;
mod glb_write;
mod gltf;
mod gpu_sim_parity;
mod gpu_sim_parity_fixtures;
mod gpu_sim_parity_smoke3d;
mod import_cc0_manifest;
mod import_cc0_models;
mod import_mesh;
mod import_mesh_cli;
mod import_mesh_lod;
mod import_mesh_materials;
mod import_prim;
mod jpeg_decode;
mod jpeg_exif;
mod jpeg_headers;
mod libtest_output;
mod measured_brdf_codegen;
mod measured_brdf_fetch;
mod measured_brdf_marginal;
mod measured_brdf_tensor;
mod new_engine;
mod new_engine_edits;
mod new_engine_plan;
mod new_engine_templates;
mod new_engine_templates_bridge;
mod new_engine_templates_demo;
mod new_engine_templates_meta;
mod new_engine_templates_web;
#[cfg(test)]
mod new_engine_tests;
mod new_engine_umbrella;
#[cfg(test)]
mod package_release_tests;
mod paths;
mod perf_history;
mod perf_history_backfill;
mod perf_history_io;
mod photo_pairs;
mod photo_pairs_sidecar;
mod png_decode;
mod publish;
mod realism;
mod realism_breakdown;
mod realism_breakdown_nodes;
mod realism_breakdown_passes;
mod realism_builders;
mod realism_builders_extended;
mod realism_checks;
mod realism_demos;
mod realism_floors;
mod realism_gpu;
mod realism_gpu_args;
mod realism_ground_truth;
mod realism_ground_truth_validation;
mod realism_image;
mod realism_plausibility;
mod realism_reference_cmd;
mod realism_render;
#[cfg(test)]
mod realism_tests;
mod realism_twinkle;
mod release;
mod release_checks;
mod release_tests;
mod report;
mod report_json;
#[cfg(test)]
mod screenshot_pixel_compare;
mod screenshot_tests;
#[cfg(test)]
mod sea_acceptance_tests;
mod shader_parity;
mod shader_parity_cascades;
mod shader_parity_composite;
mod shader_parity_composite_vision;
mod shader_parity_json;
mod shader_parity_p1;
mod shader_parity_p1_clouds;
mod shader_parity_p1_ssr;
mod shader_parity_p1_sss;
mod shader_parity_p1_taa;
mod shader_parity_p1_vol;
mod shader_parity_p2;
mod shader_parity_p2_inst;
mod shader_parity_p2_post;
mod shader_parity_p2_vert;
mod shader_parity_pbr;
mod shader_parity_pbr_baked;
mod shader_parity_pbr_brdf;
mod shader_parity_pbr_env;
mod shader_parity_refraction;
mod simd_tests;
mod site_manifest;
mod site_report_cmd;
mod stencil_bench;
#[cfg(test)]
mod stencil_simd_tests;
#[cfg(test)]
mod taa_acceptance_tests;
#[cfg(test)]
mod test_support;
mod timing_survey;
mod tours;
mod tours_parse;
mod walk_path;
mod walk_path_scenes;
#[cfg(test)]
mod wasm_size_reduction;
mod webgpu_bvh;
mod webgpu_pack;
mod webgpu_pack_lights;
mod webgpu_pack_shading;
mod webgpu_prototype;
#[cfg(test)]
mod webgpu_prototype_tests;

use std::fs;
use std::process::ExitCode;

use paths::repo_root;
use repo_rules::{
    bridge_exports, bridge_headers, capabilities, demo_preloads, public_api, wasm_budget,
};
#[cfg(test)]
use site_report_cmd::{civil_from_days, manifest_value};
use site_report_cmd::{now_iso8601, site_report};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("site-report") => run_subcommand("site-report", site_report(&args[1..])),
        Some("bench") => run_subcommand("bench", bench::run(&args[1..])),
        Some("browser-bench") => run_subcommand(
            "browser-bench",
            browser_bench::run(&repo_root(), &args[1..]),
        ),
        Some("check-bench") => run_subcommand("check-bench", bench::check_bench(&args[1..])),
        Some("realism") => run_subcommand("realism", realism::run_cmd(&repo_root(), &args[1..])),
        Some("check-realism") => run_subcommand(
            "check-realism",
            realism::check_cmd(&repo_root(), &args[1..]),
        ),
        Some("reference") => run_subcommand(
            "reference",
            realism::reference_cmd(&repo_root(), &args[1..]),
        ),
        Some("ground-truth") => {
            run_subcommand("ground-truth", realism::ground_truth_cmd(&args[1..]))
        }
        Some("moonlit-twinkle") => {
            run_subcommand("moonlit-twinkle", realism::twinkle_cmd(&args[1..]))
        }
        Some("realism-breakdown") => run_subcommand(
            "realism-breakdown",
            realism_breakdown::breakdown_cmd(&repo_root(), &args[1..]),
        ),
        Some("import-mesh") => run_subcommand("import-mesh", import_mesh_cmd(&args[1..])),
        Some("import-cc0-models") => run_subcommand(
            "import-cc0-models",
            import_cc0_models::run(&repo_root(), &args[1..]),
        ),
        Some("sample-glb") => run_subcommand("sample-glb", sample_glb_cmd(&args[1..])),
        Some("public-api") => run_subcommand("public-api", public_api::write_all(&repo_root())),
        Some("exports") => run_subcommand(
            "exports",
            bridge_exports::write_abi_records(&repo_root())
                .and_then(|()| bridge_exports::write_all(&repo_root())),
        ),
        Some("headers") => run_subcommand("headers", bridge_headers::write_all(&repo_root())),
        Some("tours") => run_subcommand("tours", tours::run(&repo_root(), &args[1..])),
        Some("site-manifest") => run_subcommand(
            "site-manifest",
            site_manifest::run(&repo_root(), &args[1..]),
        ),
        Some("preloads") => run_subcommand("preloads", demo_preloads::write_all(&repo_root())),
        Some("split-capabilities") => run_subcommand(
            "split-capabilities",
            capabilities::migrate_all(&repo_root()),
        ),
        Some("split-budgets") => run_subcommand(
            "split-budgets",
            wasm_budget::migrate_budget_file(&repo_root()).map(|n| {
                eprintln!("split-budgets: wrote {n} per-bundle file(s) under site/pkg-budget/");
            }),
        ),
        Some("readme") => run_subcommand("readme", release::readme(&repo_root())),
        Some("manifest") => run_subcommand("manifest", release::manifest(&repo_root())),
        Some("demos") => run_subcommand("demos", release::demos(&repo_root())),
        Some("changelog") => run_subcommand("changelog", release::changelog(&repo_root())),
        Some("crate-readmes") => {
            run_subcommand("crate-readmes", publish::crate_readmes(&repo_root()))
        }
        Some("publish-order") => {
            run_subcommand("publish-order", publish::print_order(&repo_root()))
        }
        Some("publish") => run_subcommand("publish", publish::run(&repo_root(), &args[1..])),
        Some("release") => run_subcommand("release", release::run(&repo_root(), &args[1..])),
        Some("perf-history") => {
            run_subcommand("perf-history", perf_history::run(&repo_root(), &args[1..]))
        }
        Some("shader-parity-ref") => {
            run_subcommand("shader-parity-ref", shader_parity::run(&args[1..]))
        }
        Some("webgpu-prototype") => run_subcommand(
            "webgpu-prototype",
            webgpu_prototype::run(&repo_root(), &args[1..]),
        ),
        Some("gpu-sim-parity") => run_subcommand(
            "gpu-sim-parity",
            gpu_sim_parity::run(&repo_root(), &args[1..]),
        ),
        Some("fit-material") => {
            run_subcommand("fit-material", fit_material::run(&repo_root(), &args[1..]))
        }
        Some("photo-pairs") => {
            run_subcommand("photo-pairs", photo_pairs::run(&repo_root(), &args[1..]))
        }
        Some("measured-brdf") => run_subcommand(
            "measured-brdf",
            measured_brdf_fetch::run(&repo_root(), &args[1..]),
        ),
        Some("assets") => run_subcommand("assets", assets::run(&repo_root(), &args[1..])),
        Some("bake") => run_subcommand("bake", bake::run(&repo_root(), &args[1..])),
        Some("timing-survey") => run_subcommand("timing-survey", timing_survey::run(&repo_root())),
        Some("coverage") => run_subcommand("coverage", coverage::run(&repo_root(), &args[1..])),
        Some("new-engine") => {
            run_subcommand("new-engine", new_engine::run(&repo_root(), &args[1..]))
        }
        _ => {
            eprintln!(
                "usage: cargo run -p xtask -- [site-report|bench] [--out <path>] [--reuse-logs]\n       cargo run -p xtask -- browser-bench [--demo <slug>] [--out <path>] [--budget <path>]\n       cargo run -p xtask -- realism [--images-dir <dir>] [--no-images] [--samples <n>]\n       cargo run -p xtask -- check-realism <floor-file> [--samples <n>]\n       cargo run -p xtask -- ground-truth [--samples <n>]\n       cargo run -p xtask -- moonlit-twinkle [--width <w>] [--height <h>] [--frames <n>]\n       cargo run -p xtask -- reference <demo> [--out <path>] [--width <w>] [--height <h>] [--samples <n>] [--seed <n>] [--compare]\n       cargo run -p xtask -- import-mesh <in.glb> <out.sbmesh>\n       cargo run -p xtask -- sample-glb <cube|chair|skinned> <out.glb>\n       cargo run -p xtask -- public-api\n       cargo run -p xtask -- exports\n       cargo run -p xtask -- headers\n       cargo run -p xtask -- preloads\n       cargo run -p xtask -- readme\n       cargo run -p xtask -- manifest\n       cargo run -p xtask -- demos\n       cargo run -p xtask -- changelog\n       cargo run -p xtask -- crate-readmes\n       cargo run -p xtask -- publish-order\n       cargo run -p xtask -- publish [--dry-run]\n       cargo run -p xtask -- release <version> [--dry-run]\n       cargo run -p xtask -- perf-history snapshot [--release vX.Y.Z] | backfill <tag>\n       cargo run -p xtask -- shader-parity-ref <shadow-filter|shadow-cascades|pbr|composite|p1|p2|moonlit-twinkle|glass-refraction> [options]\n       cargo run -p xtask -- fit-material [--material <id>] [--cache-dir <dir>] [--date <YYYY-MM-DD>] [--check]\n       cargo run -p xtask -- timing-survey\n       cargo run -p xtask -- coverage [--measure] [--export-only] [--ignore-run-fail] [--lcov <path>] [--out <path>] [--per-file-out <path>] [--min-percent <f64>] [--check]\n       cargo xtask new-engine <name> [--title \"<Title>\"] [--blurb \"<one line>\"] [--dry-run]"
            );
            ExitCode::FAILURE
        }
    }
}

fn run_subcommand(name: &str, result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{name}: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `import-mesh <in.glb|in.gltf> <out.sbmesh> [options]`: converts, prints
/// what the model holds (including LOD chain, collider and catalog material
/// mappings) and writes the `.sbmesh` (+ optional manifest entry).
fn import_mesh_cmd(args: &[String]) -> Result<(), String> {
    import_mesh_cli::run_import_mesh_cmd(args)
}

/// `sample-glb <cube|chair|skinned> <out.glb>`: writes a sample model.
fn sample_glb_cmd(args: &[String]) -> Result<(), String> {
    let [which, output] = args else {
        return Err("usage: sample-glb <cube|chair|skinned> <out.glb>".into());
    };
    let doc = match which.as_str() {
        "cube" => glb_write::cube(),
        "chair" => glb_write::chair(),
        "skinned" => glb_write::skinned_cube(),
        other => return Err(format!("unknown sample `{other}`")),
    };
    let bytes = doc.to_glb();
    fs::write(output, &bytes).map_err(|e| format!("writing {output}: {e}"))?;
    eprintln!("sample-glb: {which} ({} bytes) → {output}", bytes.len());
    Ok(())
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;
