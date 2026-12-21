//! CLI option parsing and stdout metadata extraction for headless Chromium GPU
//! realism capture (`xtask/src/realism_gpu.rs`).

use std::path::PathBuf;

use simbiguity_reference::{REFERENCE_HEIGHT, REFERENCE_SAMPLES, REFERENCE_WIDTH};

/// Configuration for headless browser GPU frame capture and WebGPU references.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuCaptureOptions {
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub seed: u64,
    pub settle_frames: u32,
    pub stability_frames: u32,
    pub renderer: String,
    pub demo: Option<String>,
    pub out_dir: Option<PathBuf>,
}

impl Default for GpuCaptureOptions {
    fn default() -> Self {
        Self {
            width: REFERENCE_WIDTH,
            height: REFERENCE_HEIGHT,
            samples: REFERENCE_SAMPLES,
            seed: 0,
            settle_frames: 12,
            stability_frames: 8,
            renderer: "webgl2".to_string(),
            demo: None,
            out_dir: None,
        }
    }
}

fn parse_pos_u32(val: Option<&String>, flag: &str) -> Result<u32, String> {
    let n = val
        .ok_or_else(|| format!("{flag} needs a positive integer"))?
        .parse::<u32>()
        .map_err(|_| format!("invalid {flag} value"))?;
    if n == 0 {
        return Err(format!("invalid {flag} value"));
    }
    Ok(n)
}

/// Parses GPU capture / full-resolution reference CLI flags.
pub fn parse_gpu_args(args: &[String]) -> Result<GpuCaptureOptions, String> {
    let mut opts = GpuCaptureOptions::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--gpu" => {}
            "--renderer" => {
                i += 1;
                let r = args
                    .get(i)
                    .ok_or("--renderer needs `webgl2` or `webgpu`")?
                    .to_ascii_lowercase();
                if r != "webgl2" && r != "webgpu" {
                    return Err(format!(
                        "invalid --renderer value `{r}` (expected webgl2 or webgpu)"
                    ));
                }
                opts.renderer = r;
            }
            "--width" => {
                i += 1;
                opts.width = parse_pos_u32(args.get(i), "--width")?;
            }
            "--height" => {
                i += 1;
                opts.height = parse_pos_u32(args.get(i), "--height")?;
            }
            "--samples" => {
                i += 1;
                opts.samples = parse_pos_u32(args.get(i), "--samples")?;
            }
            "--seed" => {
                i += 1;
                opts.seed = args
                    .get(i)
                    .ok_or("--seed needs an integer")?
                    .parse::<u64>()
                    .map_err(|_| "invalid --seed value")?;
            }
            "--settle-frames" => {
                i += 1;
                opts.settle_frames = parse_pos_u32(args.get(i), "--settle-frames")?;
            }
            "--stability-frames" => {
                i += 1;
                opts.stability_frames = parse_pos_u32(args.get(i), "--stability-frames")?;
            }
            "--demo" => {
                i += 1;
                opts.demo = Some(args.get(i).ok_or("--demo needs a slug")?.clone());
            }
            "--out-dir" | "--images-dir" => {
                i += 1;
                opts.out_dir = Some(PathBuf::from(args.get(i).ok_or("--out-dir needs a path")?));
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }
    Ok(opts)
}

/// Extracts a positive `u32` JSON field printed by `capture-demo.js`.
pub fn parse_u32_field_from_stdout(stdout: &str, key: &str, fallback: u32) -> u32 {
    let needle = format!("\"{key}\"");
    for line in stdout.lines().rev() {
        if let Some(pos) = line.find(&needle) {
            let rest = &line[pos + needle.len()..];
            if let Some(colon) = rest.find(':') {
                let digits: String = rest[colon + 1..]
                    .trim_start()
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                if let Ok(v) = digits.parse::<u32>() {
                    if v > 0 {
                        return v;
                    }
                }
            }
        }
    }
    fallback
}

/// Extracts an optional `f64` JSON field (e.g. `giGpuMs`) from `capture-demo.js` stdout.
pub fn parse_f64_field_from_stdout(stdout: &str, key: &str) -> Option<f64> {
    let needle = format!("\"{key}\"");
    for line in stdout.lines().rev() {
        if let Some(pos) = line.find(&needle) {
            let rest = &line[pos + needle.len()..];
            if let Some(colon) = rest.find(':') {
                let raw = rest[colon + 1..].trim_start();
                if raw.starts_with("null") {
                    return None;
                }
                let tok: String = raw
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | 'e' | 'E' | '+'))
                    .collect();
                if let Ok(v) = tok.parse::<f64>() {
                    if v.is_finite() {
                        return Some(v);
                    }
                }
            }
        }
    }
    None
}

/// Extracts a boolean JSON field (e.g. `rtGiActive`) from `capture-demo.js` stdout.
pub fn parse_bool_field_from_stdout(stdout: &str, key: &str) -> bool {
    let needle = format!("\"{key}\"");
    for line in stdout.lines().rev() {
        if let Some(pos) = line.find(&needle) {
            let rest = &line[pos + needle.len()..];
            if let Some(colon) = rest.find(':') {
                return rest[colon + 1..].trim_start().starts_with("true");
            }
        }
    }
    false
}

/// Extracts the `"backend"` string field from `capture-demo.js` stdout.
pub fn parse_backend_from_stdout(stdout: &str) -> String {
    for line in stdout.lines().rev() {
        if let Some(pos) = line.find("\"backend\"") {
            let rest = &line[pos + 9..];
            if let Some(start) = rest.find('"') {
                let tail = &rest[start + 1..];
                if let Some(end) = tail.find('"') {
                    return tail[..end].to_string();
                }
            }
        }
    }
    "headless-chromium".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies parse_gpu_args accepts --renderer webgpu and rejects invalid renderer names,
    /// while stdout parsers decode backend, rtGiActive, and giGpuMs fields.
    #[test]
    fn parse_gpu_args_and_stdout_helpers_handle_webgpu_renderer_fields() {
        let s = |xs: &[&str]| xs.iter().map(|v| (*v).to_string()).collect::<Vec<_>>();
        let parsed = parse_gpu_args(&s(&[
            "--gpu",
            "--renderer",
            "webgpu",
            "--demo",
            "house",
            "--width",
            "64",
            "--height",
            "48",
            "--samples",
            "2",
            "--settle-frames",
            "2",
            "--stability-frames",
            "2",
        ]))
        .expect("webgpu renderer arg must parse");
        assert_eq!(parsed.renderer, "webgpu");
        assert_eq!(parsed.demo.as_deref(), Some("house"));
        assert_eq!(parsed.width, 64);
        assert_eq!(parsed.height, 48);
        assert_eq!(parsed.samples, 2);
        assert_eq!(parsed.settle_frames, 2);
        assert_eq!(parsed.stability_frames, 2);
        assert!(parse_gpu_args(&s(&["--width", "0"])).is_err());
        assert!(parse_gpu_args(&s(&["--renderer", "vulkan"])).is_err());

        let sample = r#"{"backend":"webgpu","rtGiActive":true,"giGpuMs":3.42,"width":640}"#;
        assert_eq!(parse_backend_from_stdout(sample), "webgpu");
        assert!(parse_bool_field_from_stdout(sample, "rtGiActive"));
        assert!((parse_f64_field_from_stdout(sample, "giGpuMs").unwrap() - 3.42).abs() < 1e-6);
        assert_eq!(parse_u32_field_from_stdout(sample, "width", 128), 640);
        assert_eq!(
            parse_f64_field_from_stdout(r#"{"giGpuMs":null}"#, "giGpuMs"),
            None
        );
    }
}
