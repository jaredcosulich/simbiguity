//! Pinned fetcher and reduction tool (`cargo run -p xtask -- measured-brdf`)
//! for isotropic measured BRDFs from the EPFL Realistic Graphics Lab (RGL)
//! Material Database (Dupuy & Jakob 2018, <https://rgl.epfl.ch/materials>,
//! CC0-1.0).
//!
//! Zero external dependencies: parses the powitacq `.bsdf` binary tensor format
//! via [`crate::measured_brdf_tensor::TensorFile`] and
//! [`crate::measured_brdf_marginal::Marginal2D`], verifies every downloaded
//! file against a pinned SHA-256 digest via
//! [`repo_rules::scanned_assets::sha256_hex`], evaluates a fixed in-plane
//! `(θᵢ, θₒ)` grid, and emits the reduced Rust constants via
//! [`crate::measured_brdf_codegen::format_measured_brdf_data_rs`].

use std::f64::consts::PI;
use std::fs;
use std::path::{Path, PathBuf};

use repo_rules::scanned_assets::{is_valid_sha256_hex, sha256_hex};

use crate::fit_material_fetch::curl_download;
use crate::measured_brdf_codegen::format_measured_brdf_data_rs;
use crate::measured_brdf_marginal::Marginal2D;
use crate::measured_brdf_tensor::TensorFile;

/// Fixed in-plane incidence angles θᵢ (degrees) sampled from each `.bsdf`.
pub const THETA_I_DEG: [f64; 6] = [0.0, 15.0, 30.0, 45.0, 60.0, 75.0];

/// Fixed in-plane outgoing angles θₒ (degrees) sampled from each `.bsdf`.
/// Mirror reflection for incidence θᵢ sits at θₒ = −θᵢ.
pub const THETA_O_DEG: [f64; 17] = [
    -80.0, -70.0, -60.0, -50.0, -40.0, -30.0, -20.0, -10.0, 0.0, 10.0, 20.0, 30.0, 40.0, 50.0,
    60.0, 70.0, 80.0,
];

/// Retrieval date written into the generated provenance header.
pub const RETRIEVAL_DATE: &str = "2026-12-23";

/// One pinned RGL isotropic BRDF dataset entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinnedRglMaterial {
    /// Short stable identifier used in slugs and floor entries.
    pub id: &'static str,
    /// Human-readable material label.
    pub label: &'static str,
    /// Material category (`"glossy"`, `"matte"`, `"metal"`, `"satin"`).
    pub category: &'static str,
    /// Upstream RGL material slug.
    pub rgl_id: &'static str,
    /// Direct download URL for the RGB `.bsdf` tensor file.
    pub url: &'static str,
    /// Pinned lowercase SHA-256 hex digest of the downloaded `.bsdf` file.
    pub sha256: &'static str,
    /// SPDX licence identifier confirmed on the RGL catalogue page.
    pub licence: &'static str,
}

/// The four pinned isotropic CC0 materials from the EPFL RGL Material Database
/// covering glossy dielectric, matte paint, isotropic metallic, and satin.
pub const PINNED_RGL_MATERIALS: [PinnedRglMaterial; 4] = [
    PinnedRglMaterial {
        id: "ilm-l3-37-dark-green",
        label: "ILM L3-37 dark green gloss paint (ilm_l3_37_dark_green)",
        category: "glossy",
        rgl_id: "ilm_l3_37_dark_green",
        url: "https://d38rqfq1h7iukm.cloudfront.net/media/materials/ilm_l3_37_dark_green/ilm_l3_37_dark_green_rgb.bsdf",
        sha256: "f75c15b478f47d816a7bb37aab017c03ee44205763e82f58c8625114e4eb3d41",
        licence: "CC0-1.0",
    },
    PinnedRglMaterial {
        id: "laika-ceiling-paint",
        label: "LAIKA ultra-flat 18% gray ceiling paint (laika_ceiling_paint_18_gray)",
        category: "matte",
        rgl_id: "laika_ceiling_paint_18_gray",
        url: "https://d38rqfq1h7iukm.cloudfront.net/media/materials/laika_ceiling_paint_18_gray/laika_ceiling_paint_18_gray_rgb.bsdf",
        sha256: "1a0b06c7ef0eaadab84d1985210677e9450b9122e2b40d761b273eee63ae944d",
        licence: "CC0-1.0",
    },
    PinnedRglMaterial {
        id: "cc-ibiza-sunset",
        label: "TeckWrap Ibiza Sunset isotropic metallic (cc_ibiza_sunset)",
        category: "metal",
        rgl_id: "cc_ibiza_sunset",
        url: "https://d38rqfq1h7iukm.cloudfront.net/media/materials/cc_ibiza_sunset/cc_ibiza_sunset_rgb.bsdf",
        sha256: "ce356ec33ac086aa19eb534dbfc21e08c793790c299e2cab660705d40c665f0a",
        licence: "CC0-1.0",
    },
    PinnedRglMaterial {
        id: "satin-white",
        label: "TeckWrap White Satin vinyl (satin_white)",
        category: "satin",
        rgl_id: "satin_white",
        url: "https://d38rqfq1h7iukm.cloudfront.net/media/materials/satin_white/satin_white_rgb.bsdf",
        sha256: "06ae3e1914be27aaf635c6760071e3f7402b4da0d56948a2ff738a57077ce2bf",
        licence: "CC0-1.0",
    },
];

/// Loaded isotropic RGB RGL `.bsdf` model matching `powitacq_rgb::BRDF`.
#[derive(Debug, Clone)]
pub struct PowitacqRgbBrdf {
    pub description: String,
    pub isotropic: bool,
    ndf: Marginal2D,
    sigma: Marginal2D,
    vndf: Marginal2D,
    rgb: Marginal2D,
}

impl PowitacqRgbBrdf {
    /// Parses a powitacq RGB `.bsdf` tensor buffer.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let tf = TensorFile::parse(bytes)?;
        let theta_i = tf.field("theta_i")?;
        let phi_i = tf.field("phi_i")?;
        let ndf = tf.field("ndf")?;
        let sigma = tf.field("sigma")?;
        let vndf = tf.field("vndf")?;
        let rgb = tf.field("rgb")?;
        let description = tf.field("description")?;

        if ndf.shape.len() != 2
            || sigma.shape.len() != 2
            || vndf.shape.len() != 4
            || rgb.shape.len() != 5
            || rgb.shape[2] != 3
        {
            return Err("invalid RGL RGB .bsdf tensor shapes".into());
        }

        let phi_vals = phi_i.as_f32_vec()?;
        let theta_vals = theta_i.as_f32_vec()?;
        let isotropic = phi_vals.len() <= 2;
        if !isotropic {
            return Err(
                "anisotropic .bsdf files are not supported by this isotropic reducer".into(),
            );
        }

        let desc_str = String::from_utf8_lossy(&description.bytes)
            .trim_end_matches('\0')
            .to_string();

        let ndf_m = Marginal2D::new(
            ndf.shape[1],
            ndf.shape[0],
            &ndf.as_f32_vec()?,
            Vec::new(),
            false,
            false,
        )?;
        let sigma_m = Marginal2D::new(
            sigma.shape[1],
            sigma.shape[0],
            &sigma.as_f32_vec()?,
            Vec::new(),
            false,
            false,
        )?;
        let vndf_m = Marginal2D::new(
            vndf.shape[3],
            vndf.shape[2],
            &vndf.as_f32_vec()?,
            vec![phi_vals.clone(), theta_vals.clone()],
            true,
            true,
        )?;
        let rgb_m = Marginal2D::new(
            rgb.shape[4],
            rgb.shape[3],
            &rgb.as_f32_vec()?,
            vec![phi_vals, theta_vals, vec![0.0, 1.0, 2.0]],
            false,
            false,
        )?;

        Ok(Self {
            description: desc_str,
            isotropic,
            ndf: ndf_m,
            sigma: sigma_m,
            vndf: vndf_m,
            rgb: rgb_m,
        })
    }

    /// Evaluates the unweighted BRDF `f_r(wi, wo)` in linear sRGB (D65) for
    /// unit vectors `wi`, `wo` in the upper hemisphere (`z > 0`).
    pub fn eval_brdf(&self, wi: [f64; 3], wo: [f64; 3]) -> [f64; 3] {
        let cos_weighted = self.eval_cosine_weighted(wi, wo);
        if wo[2] <= 1e-6 {
            return [0.0; 3];
        }
        [
            (cos_weighted[0] / wo[2]).max(0.0),
            (cos_weighted[1] / wo[2]).max(0.0),
            (cos_weighted[2] / wo[2]).max(0.0),
        ]
    }

    /// Evaluates `f_r(wi, wo) * cos(θₒ)` matching `powitacq_rgb::BRDF::eval`.
    pub fn eval_cosine_weighted(&self, wi: [f64; 3], wo: [f64; 3]) -> [f64; 3] {
        if wi[2] <= 0.0 || wo[2] <= 0.0 {
            return [0.0; 3];
        }
        let h_raw = [wi[0] + wo[0], wi[1] + wo[1], wi[2] + wo[2]];
        let h_len = (h_raw[0] * h_raw[0] + h_raw[1] * h_raw[1] + h_raw[2] * h_raw[2]).sqrt();
        if h_len <= 1e-12 {
            return [0.0; 3];
        }
        let wm = [h_raw[0] / h_len, h_raw[1] / h_len, h_raw[2] / h_len];

        let theta_i = elevation(wi);
        let phi_i = wi[1].atan2(wi[0]);
        let theta_m = elevation(wm);
        let phi_m = wm[1].atan2(wm[0]);

        let u_wi = [theta2u(theta_i) as f32, phi2u(phi_i) as f32];
        let phi_rel = if self.isotropic { phi_m - phi_i } else { phi_m };
        let u_wm_y = phi2u(phi_rel);
        let u_wm = [theta2u(theta_m) as f32, (u_wm_y - u_wm_y.floor()) as f32];

        let params2 = [phi_i as f32, theta_i as f32];
        let (sample, _vndf_pdf) = self.vndf.invert(u_wm, &params2);

        let mut fr = [0.0_f64; 3];
        for (c, out) in fr.iter_mut().enumerate() {
            let params3 = [phi_i as f32, theta_i as f32, c as f32];
            *out = (self.rgb.eval(sample, &params3) as f64).max(0.0);
        }

        let ndf_val = self.ndf.eval(u_wm, &[]) as f64;
        let sigma_val = self.sigma.eval(u_wi, &[]) as f64;
        if sigma_val <= 1e-12 {
            return [0.0; 3];
        }
        let scale = ndf_val / (4.0 * sigma_val);
        [
            (fr[0] * scale).max(0.0),
            (fr[1] * scale).max(0.0),
            (fr[2] * scale).max(0.0),
        ]
    }
}

fn elevation(d: [f64; 3]) -> f64 {
    let dx = d[0];
    let dy = d[1];
    let dz = d[2] - 1.0;
    2.0 * (0.5 * (dx * dx + dy * dy + dz * dz).sqrt())
        .clamp(0.0, 1.0)
        .asin()
}

fn theta2u(theta: f64) -> f64 {
    (theta * (2.0 / PI)).clamp(0.0, 1.0).sqrt()
}

fn phi2u(phi: f64) -> f64 {
    (phi + PI) / (2.0 * PI)
}

/// Evaluates `brdf` on the fixed `6 × 17` in-plane `(θᵢ, θₒ)` grid.
pub fn sample_in_plane_grid(brdf: &PowitacqRgbBrdf) -> [[[f64; 3]; 17]; 6] {
    let mut grid = [[[0.0_f64; 3]; 17]; 6];
    for (ii, &ti_deg) in THETA_I_DEG.iter().enumerate() {
        let ti = ti_deg.to_radians();
        let wi = [ti.sin(), 0.0, ti.cos()];
        for (io, &to_deg) in THETA_O_DEG.iter().enumerate() {
            let to = to_deg.to_radians();
            let wo = [to.sin(), 0.0, to.cos()];
            grid[ii][io] = brdf.eval_brdf(wi, wo);
        }
    }
    grid
}

/// Verifies `bytes` against a pinned lowercase 64-character SHA-256 hex digest.
pub fn verify_pinned_sha256(
    label: &str,
    bytes: &[u8],
    expected_sha256: &str,
) -> Result<(), String> {
    if !is_valid_sha256_hex(expected_sha256) {
        return Err(format!(
            "{label}: invalid pinned SHA-256 `{expected_sha256}`"
        ));
    }
    let actual = sha256_hex(bytes);
    if actual != expected_sha256 {
        return Err(format!(
            "{label}: SHA-256 mismatch (expected {expected_sha256}, got {actual})"
        ));
    }
    Ok(())
}

/// Ensures the pinned `.bsdf` file is present in `cache_dir`, downloads it via
/// `curl` if missing, and refuses to continue on any SHA-256 mismatch.
pub fn fetch_verified_bsdf(cache_dir: &Path, mat: &PinnedRglMaterial) -> Result<Vec<u8>, String> {
    fs::create_dir_all(cache_dir)
        .map_err(|e| format!("creating cache dir {}: {e}", cache_dir.display()))?;
    let path = cache_dir.join(format!("{}_rgb.bsdf", mat.rgl_id));
    if !path.exists() {
        curl_download(mat.url, &path)?;
    }
    let bytes = fs::read(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    verify_pinned_sha256(mat.id, &bytes, mat.sha256)?;
    Ok(bytes)
}

/// CLI handler for `cargo run -p xtask -- measured-brdf [--cache <dir>] [--out <path>] [--inspect <bsdf>]`.
pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let mut cache_dir = root.join("target/xtask/measured-brdf-cache");
    let mut out_path = root.join("crates/simbiguity-reference/src/measured_brdf_data.rs");
    let mut inspect_paths: Vec<PathBuf> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--cache" | "--cache-dir" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "missing value after --cache".to_string())?;
                cache_dir = PathBuf::from(val);
            }
            "--out" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "missing value after --out".to_string())?;
                out_path = PathBuf::from(val);
            }
            "--inspect" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "missing value after --inspect".to_string())?;
                inspect_paths.push(PathBuf::from(val));
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }

    if !inspect_paths.is_empty() {
        for p in inspect_paths {
            let bytes = fs::read(&p).map_err(|e| format!("reading {}: {e}", p.display()))?;
            let brdf = PowitacqRgbBrdf::from_bytes(&bytes)?;
            let grid = sample_in_plane_grid(&brdf);
            let dummy = simbiguity_reference::MeasuredBrdf {
                name: "inspect",
                label: "inspect",
                category: "inspect",
                source_url: "",
                sha256: "",
                licence: "CC0-1.0",
                theta_i_deg: THETA_I_DEG,
                theta_o_deg: THETA_O_DEG,
                rgb: grid,
            };
            let mat = simbiguity_reference::fit_ggx_material(&THETA_I_DEG, &THETA_O_DEG, &grid);
            let rep = simbiguity_reference::score_material_against_measured(&dummy, &mat);
            println!(
                "{:<34} log_rmse={:.4} dE45={:5.2} pkErr={:4.1} r={:.3} m={:.2}",
                p.file_name().and_then(|n| n.to_str()).unwrap_or("?"),
                rep.log_rmse,
                rep.delta_e_45_0,
                rep.peak_angle_error_deg,
                rep.fitted_roughness,
                rep.fitted_metallic,
            );
        }
        return Ok(());
    }

    let mut reduced = Vec::with_capacity(PINNED_RGL_MATERIALS.len());
    for mat in PINNED_RGL_MATERIALS {
        let bytes = fetch_verified_bsdf(&cache_dir, &mat)?;
        let brdf = PowitacqRgbBrdf::from_bytes(&bytes)?;
        eprintln!("measured-brdf: parsed {} ({})", mat.id, brdf.description);
        let grid = sample_in_plane_grid(&brdf);
        reduced.push((mat, grid));
    }

    let source = format_measured_brdf_data_rs(&reduced);
    fs::write(&out_path, source).map_err(|e| format!("writing {}: {e}", out_path.display()))?;
    eprintln!(
        "measured-brdf: wrote {} materials to {}",
        reduced.len(),
        out_path.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::measured_brdf_tensor::{encode_tensor_file, TensorDtype};

    fn f32_bytes(vals: &[f32]) -> Vec<u8> {
        vals.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn build_synthetic_bsdf(phi_len: usize) -> Vec<u8> {
        let theta_i = f32_bytes(&[0.0, 1.570_796_4]);
        let phi_i = f32_bytes(&vec![0.0_f32; phi_len]);
        let ndf = f32_bytes(&[1.0; 4]);
        let sigma = f32_bytes(&[1.0; 4]);
        let vndf = f32_bytes(&vec![1.0_f32; phi_len * 2 * 2 * 2]);
        let mut rgb_vals = Vec::new();
        for _ in 0..phi_len {
            for _ in 0..2 {
                rgb_vals.extend_from_slice(&[0.2, 0.2, 0.2, 0.2]);
                rgb_vals.extend_from_slice(&[0.4, 0.4, 0.4, 0.4]);
                rgb_vals.extend_from_slice(&[0.6, 0.6, 0.6, 0.6]);
            }
        }
        let rgb = f32_bytes(&rgb_vals);
        encode_tensor_file(&[
            ("description", TensorDtype::UInt8, &[14], b"synthetic_mat\0"),
            ("theta_i", TensorDtype::Float32, &[2], &theta_i),
            ("phi_i", TensorDtype::Float32, &[phi_len], &phi_i),
            ("ndf", TensorDtype::Float32, &[2, 2], &ndf),
            ("sigma", TensorDtype::Float32, &[2, 2], &sigma),
            ("vndf", TensorDtype::Float32, &[phi_len, 2, 2, 2], &vndf),
            ("rgb", TensorDtype::Float32, &[phi_len, 2, 3, 2, 2], &rgb),
        ])
    }

    /// `PowitacqRgbBrdf::from_bytes` and `sample_in_plane_grid` decode a
    /// synthetic isotropic `.bsdf` tensor into finite positive RGB slices and
    /// reject anisotropic tensors.
    #[test]
    fn powitacq_brdf_parses_synthetic_tensor_and_rejects_anisotropic() {
        let bytes = build_synthetic_bsdf(1);
        let brdf = PowitacqRgbBrdf::from_bytes(&bytes).expect("synthetic bsdf parses");
        assert!(brdf.isotropic);
        assert_eq!(brdf.description, "synthetic_mat");

        let grid = sample_in_plane_grid(&brdf);
        for slice in &grid {
            for rgb in slice {
                assert!(rgb.iter().all(|c| c.is_finite() && *c > 0.0));
                assert!(rgb[2] > rgb[1] && rgb[1] > rgb[0]);
            }
        }
        assert_eq!(brdf.eval_brdf([0.0, 0.0, -1.0], [0.0, 0.0, 1.0]), [0.0; 3]);
        let cos_w = brdf.eval_cosine_weighted([0.0, 0.0, 1.0], [0.0, 0.0, 1.0]);
        let raw = brdf.eval_brdf([0.0, 0.0, 1.0], [0.0, 0.0, 1.0]);
        assert!(cos_w.iter().zip(raw).all(|(a, b)| (*a - b).abs() < 1e-9));
        assert_eq!(
            brdf.eval_cosine_weighted([0.0, 0.0, 1.0], [0.0, 0.0, -1.0]),
            [0.0; 3]
        );

        let aniso = build_synthetic_bsdf(4);
        assert!(PowitacqRgbBrdf::from_bytes(&aniso).is_err());
    }

    /// `verify_pinned_sha256` and `fetch_verified_bsdf` accept matching bytes
    /// and refuse to continue on any SHA-256 mismatch or invalid digest format.
    #[test]
    fn verify_pinned_sha256_and_fetch_reject_mismatch() {
        let payload = b"synthetic-rgl-bsdf-bytes";
        let digest = sha256_hex(payload);
        assert!(verify_pinned_sha256("test", payload, &digest).is_ok());

        let wrong = "0".repeat(64);
        let err = verify_pinned_sha256("test", payload, &wrong).expect_err("mismatch fails");
        assert!(err.contains("SHA-256 mismatch"));
        assert!(verify_pinned_sha256("test", payload, "not-hex").is_err());

        let cache = std::env::temp_dir().join(format!(
            "simbiguity-measured-brdf-sha-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&cache);
        fs::create_dir_all(&cache).expect("create cache");
        let mat = PinnedRglMaterial {
            id: "fake-mat",
            label: "Fake",
            category: "matte",
            rgl_id: "fake_mat",
            url: "https://example.invalid/fake_mat_rgb.bsdf",
            sha256: Box::leak(wrong.into_boxed_str()),
            licence: "CC0-1.0",
        };
        fs::write(cache.join("fake_mat_rgb.bsdf"), payload).expect("write cached file");
        let fetch_err = fetch_verified_bsdf(&cache, &mat).expect_err("hash mismatch must fail");
        assert!(fetch_err.contains("SHA-256 mismatch"));
        let _ = fs::remove_dir_all(&cache);
    }

    /// `run` rejects unknown CLI flags and missing flag values before touching disk.
    #[test]
    fn run_rejects_invalid_cli_args() {
        let root = Path::new(".");
        assert!(run(root, &["--unknown".into()]).is_err());
        assert!(run(root, &["--cache".into()]).is_err());
        assert!(run(root, &["--out".into()]).is_err());
        assert!(run(root, &["--inspect".into()]).is_err());
    }
}
