//! CLI argument parser and runner for `cargo run -p xtask -- import-mesh`.

use std::fs;
use std::path::{Path, PathBuf};

use crate::{import_cc0_models, import_mesh};

/// Parsed flags for `xtask import-mesh`.
pub(crate) struct ImportMeshCliArgs {
    pub(crate) input: String,
    pub(crate) output: String,
    pub(crate) opts: import_mesh::ImportOptions,
    pub(crate) manifest_path: Option<PathBuf>,
    pub(crate) source_url: Option<String>,
    pub(crate) source_id: Option<String>,
    pub(crate) license: String,
    pub(crate) category: String,
}

/// Parses `import-mesh` CLI arguments into an [`ImportMeshCliArgs`] struct.
pub(crate) fn parse_import_mesh_args(args: &[String]) -> Result<ImportMeshCliArgs, String> {
    if args.len() < 2 {
        return Err(
            "usage: import-mesh <in.glb|in.gltf> <out.sbmesh> [--lods] [--max-tris N] [--collider] [--catalog-material <id>] [--manifest <path> --source-url <url> --source-id <id>]"
                .into(),
        );
    }
    let input = args[0].clone();
    let output = args[1].clone();
    let mut opts = import_mesh::ImportOptions::default();
    let mut manifest_path: Option<PathBuf> = None;
    let mut source_url: Option<String> = None;
    let mut source_id: Option<String> = None;
    let mut license = String::from("CC0-1.0");
    let mut category = String::from("prop");
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--lods" => {
                opts.lod_specs = import_mesh::default_lod_specs();
                opts.map_catalog_materials = true;
            }
            "--collider" => opts.generate_collider = true,
            "--catalog-material" => {
                i += 1;
                let id = args.get(i).ok_or("--catalog-material needs an id")?;
                opts.map_catalog_materials = true;
                opts.catalog_material_override = Some(id.clone());
            }
            "--max-tris" => {
                i += 1;
                let n: usize = args
                    .get(i)
                    .ok_or("--max-tris needs a number")?
                    .parse()
                    .map_err(|_| "--max-tris must be a positive integer")?;
                opts.max_lod0_triangles = Some(n);
            }
            "--floor-center" => opts.floor_center = true,
            "--origin-center" => opts.origin_center = true,
            "--manifest" => {
                i += 1;
                manifest_path = Some(PathBuf::from(args.get(i).ok_or("--manifest needs a path")?));
            }
            "--source-url" => {
                i += 1;
                source_url = Some(args.get(i).ok_or("--source-url needs a URL")?.clone());
            }
            "--source-id" => {
                i += 1;
                source_id = Some(args.get(i).ok_or("--source-id needs an id")?.clone());
            }
            "--license" => {
                i += 1;
                license = args.get(i).ok_or("--license needs a value")?.clone();
            }
            "--category" => {
                i += 1;
                category = args.get(i).ok_or("--category needs a value")?.clone();
            }
            other => return Err(format!("unknown import-mesh flag `{other}`")),
        }
        i += 1;
    }
    Ok(ImportMeshCliArgs {
        input,
        output,
        opts,
        manifest_path,
        source_url,
        source_id,
        license,
        category,
    })
}

/// Runs `import-mesh <in.glb|in.gltf> <out.sbmesh> [options]`: converts, prints
/// what the model holds, writes `.sbmesh` + `.import.txt`, and optionally
/// updates a CC0 manifest file.
pub(crate) fn run_import_mesh_cmd(args: &[String]) -> Result<(), String> {
    let cli = parse_import_mesh_args(args)?;
    let in_path = Path::new(&cli.input);
    let in_bytes_len = fs::metadata(in_path)
        .map_err(|e| format!("reading {}: {e}", cli.input))?
        .len();
    let imported = import_mesh::import_gltf_path_with_options(in_path, &cli.opts)
        .map_err(|e| format!("{}: {e}", cli.input))?;
    let out = imported.model.encode();
    fs::write(&cli.output, &out).map_err(|e| format!("writing {}: {e}", cli.output))?;

    let m = &imported.model;
    let mut log: Vec<String> = imported
        .warnings
        .iter()
        .map(|w| format!("warning: {w}"))
        .collect();
    if !m.catalog_materials.is_empty() {
        log.push(format!(
            "catalog materials: {}",
            m.catalog_materials.join(", ")
        ));
    }
    if imported.lod_info.len() > 1 {
        for info in &imported.lod_info {
            match info.below_pixels {
                None => log.push(format!(
                    "LOD 0: {} vertices, {} triangles (base)",
                    info.vertices, info.triangles
                )),
                Some(px) => log.push(format!(
                    "LOD {}: {} vertices, {} triangles, error {:.4} m, switch < {:.1} px",
                    info.level, info.vertices, info.triangles, info.error_m, px
                )),
            }
        }
    }
    if imported.collider_triangles > 0 {
        log.push(format!(
            "collider: {} triangles (from lowest LOD)",
            imported.collider_triangles
        ));
    }
    let source = in_path
        .file_name()
        .map_or(cli.input.clone(), |n| n.to_string_lossy().into_owned());
    log.push(format!(
        "{} part(s), {} vertices, {} triangles, {} bytes from {source} ({in_bytes_len} bytes)",
        m.parts.len(),
        m.vertex_count(),
        m.triangle_count(),
        out.len(),
    ));
    for line in &log {
        eprintln!("import-mesh: {line}");
    }
    let log_path = format!("{}.import.txt", cli.output.trim_end_matches(".sbmesh"));
    fs::write(&log_path, log.join("\n") + "\n").map_err(|e| format!("writing {log_path}: {e}"))?;

    if let Some(mpath) = cli.manifest_path {
        let out_p = Path::new(&cli.output);
        let file = out_p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("model.sbmesh")
            .to_string();
        let id = file.trim_end_matches(".sbmesh").to_string();
        let b = m.bounds();
        let sz = b.max - b.min;
        let entry = import_cc0_models::ModelManifestEntry {
            id: id.clone(),
            file,
            category: cli.category,
            source_id: cli.source_id.unwrap_or(id),
            source_url: cli
                .source_url
                .unwrap_or_else(|| "https://polyhaven.com/models".into()),
            provider: "Poly Haven".into(),
            license: cli.license,
            license_url: "https://creativecommons.org/publicdomain/zero/1.0/".into(),
            bytes: out.len() as u64,
            sha256: repo_rules::scanned_assets::sha256_hex(&out),
            catalog_materials: m.catalog_materials.clone(),
            lods: imported.lod_info,
            collider_triangles: imported.collider_triangles,
            bounds_m: [sz.x, sz.y, sz.z],
        };
        import_cc0_models::upsert_manifest_entry(&mpath, entry)?;
    }
    Ok(())
}
