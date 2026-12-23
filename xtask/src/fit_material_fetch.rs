//! Poly Haven CC0 scan fetcher, local cache loader and ORM roughness packer
//! for `xtask fit-material`.

use std::fs;
use std::path::Path;
use std::process::Command;

use simbiguity_texture::stats::MaterialStats;
use simbiguity_texture::Image;

use crate::png_decode::decode_png;

/// Loads cached CC0 Poly Haven 1k PNG maps for `asset_id` (fetching them into
/// `cache_dir` if absent) and computes their [`MaterialStats`].
pub(crate) fn load_or_fetch_photo_stats(
    cache_dir: &Path,
    asset_id: &str,
) -> Result<MaterialStats, String> {
    let dir = cache_dir.join(asset_id);
    fs::create_dir_all(&dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    let diff_path = dir.join("diff_1k.png");
    let rough_path = dir.join("rough_1k.png");
    let nor_path = dir.join("nor_gl_1k.png");

    fetch_polyhaven_maps(asset_id, &diff_path, &rough_path, &nor_path)?;

    let diff_bytes =
        fs::read(&diff_path).map_err(|e| format!("reading {}: {e}", diff_path.display()))?;
    let rough_bytes =
        fs::read(&rough_path).map_err(|e| format!("reading {}: {e}", rough_path.display()))?;
    let nor_bytes =
        fs::read(&nor_path).map_err(|e| format!("reading {}: {e}", nor_path.display()))?;

    let diff = decode_png(&diff_bytes).map_err(|e| format!("{asset_id} Diffuse: {e}"))?;
    let rough_img = decode_png(&rough_bytes).map_err(|e| format!("{asset_id} Rough: {e}"))?;
    let nor = decode_png(&nor_bytes).map_err(|e| format!("{asset_id} nor_gl: {e}"))?;
    let orm = pack_roughness_to_orm(&rough_img);

    Ok(MaterialStats::from_images(&diff, &orm, &nor))
}

fn fetch_polyhaven_maps(
    asset_id: &str,
    diff_path: &Path,
    rough_path: &Path,
    nor_path: &Path,
) -> Result<(), String> {
    if diff_path.exists() && rough_path.exists() && nor_path.exists() {
        return Ok(());
    }
    let meta_url = format!("https://api.polyhaven.com/files/{asset_id}");
    let meta = curl_text(&meta_url)?;
    for (key, out_path) in [
        ("Diffuse", diff_path),
        ("Rough", rough_path),
        ("nor_gl", nor_path),
    ] {
        if !out_path.exists() {
            let url = extract_polyhaven_1k_png_url(&meta, key)
                .ok_or_else(|| format!("missing 1k png URL for {asset_id}/{key}"))?;
            curl_download(&url, out_path)?;
        }
    }
    Ok(())
}

/// Packs a grayscale roughness image into the green channel of a glTF ORM image.
pub(crate) fn pack_roughness_to_orm(rough_img: &Image) -> Image {
    let mut orm = Image::new(rough_img.width, rough_img.height);
    for (src, dst) in rough_img
        .pixels
        .chunks_exact(4)
        .zip(orm.pixels.chunks_exact_mut(4))
    {
        dst[0] = 255;
        dst[1] = src[0];
        dst[2] = 0;
        dst[3] = 255;
    }
    orm
}

pub(crate) fn curl_text(url: &str) -> Result<String, String> {
    let out = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "30",
            "-A",
            "simbiguity-material-calibrator/0.2",
            url,
        ])
        .output()
        .map_err(|e| format!("running curl for {url}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "curl failed for {url}: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("utf8 from {url}: {e}"))
}

pub(crate) fn curl_download(url: &str, dest: &Path) -> Result<(), String> {
    let status = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "60",
            "-A",
            "simbiguity-material-calibrator/0.2",
            "-o",
        ])
        .arg(dest)
        .arg(url)
        .status()
        .map_err(|e| format!("downloading {url}: {e}"))?;
    if !status.success() {
        return Err(format!("curl failed downloading {url}"));
    }
    Ok(())
}

/// Extracts `.<key>.<resolution>."png"."url"` (e.g. `"1k"` or `"2k"`) from
/// Poly Haven's `/files/<asset>` JSON.
pub(crate) fn extract_polyhaven_png_url(
    json: &str,
    map_key: &str,
    resolution: &str,
) -> Option<String> {
    let needle = format!("\"{map_key}\"");
    let start = json.find(&needle)?;
    let rest = &json[start + needle.len()..];
    let res_needle = format!("\"{resolution}\"");
    let k_res = rest.find(&res_needle)?;
    let rest = &rest[k_res + res_needle.len()..];
    let png = rest.find("\"png\"")?;
    let rest = &rest[png + 5..];
    let url_key = rest.find("\"url\"")?;
    let rest = &rest[url_key + 5..];
    let q1 = rest.find('"')?;
    let after_q1 = &rest[q1 + 1..];
    let q2 = after_q1.find('"')?;
    Some(after_q1[..q2].replace("\\/", "/"))
}

/// Extracts `.<key>."1k"."png"."url"` from Poly Haven's `/files/<asset>` JSON.
pub(crate) fn extract_polyhaven_1k_png_url(json: &str, map_key: &str) -> Option<String> {
    extract_polyhaven_png_url(json, map_key, "1k")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `extract_polyhaven_1k_png_url` parses escaped URLs for each PBR map key
    /// and returns `None` for missing keys.
    #[test]
    fn extract_polyhaven_1k_png_url_parses_maps_and_handles_missing() {
        let json = r#"{"Diffuse":{"1k":{"png":{"url":"https:\/\/dl.polyhaven.org\/diff.png"}}},"Rough":{"1k":{"png":{"url":"https://dl.polyhaven.org/rough.png"}}}}"#;
        assert_eq!(
            extract_polyhaven_1k_png_url(json, "Diffuse").as_deref(),
            Some("https://dl.polyhaven.org/diff.png")
        );
        assert_eq!(
            extract_polyhaven_1k_png_url(json, "Rough").as_deref(),
            Some("https://dl.polyhaven.org/rough.png")
        );
        assert!(extract_polyhaven_1k_png_url(json, "nor_gl").is_none());

        let json_2k = r#"{"Diffuse":{"1k":{"png":{"url":"https://dl.polyhaven.org/diff_1k.png"}},"2k":{"png":{"url":"https:\/\/dl.polyhaven.org\/diff_2k.png"}}}}"#;
        assert_eq!(
            extract_polyhaven_png_url(json_2k, "Diffuse", "2k").as_deref(),
            Some("https://dl.polyhaven.org/diff_2k.png")
        );
        assert!(extract_polyhaven_png_url(json_2k, "Diffuse", "4k").is_none());
    }

    /// `pack_roughness_to_orm` places grayscale roughness into channel G with
    /// full AO (255), zero metallic (0) and opaque alpha (255).
    #[test]
    fn pack_roughness_to_orm_maps_red_to_green() {
        let mut r = Image::new(2, 1);
        r.set(0, 0, [42, 42, 42, 255]);
        r.set(1, 0, [200, 200, 200, 255]);
        let orm = pack_roughness_to_orm(&r);
        assert_eq!(orm.get(0, 0), [255, 42, 0, 255]);
        assert_eq!(orm.get(1, 0), [255, 200, 0, 255]);
    }
}
