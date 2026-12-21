//! Reading binary glTF (`.glb`), the format Blender exports.
//!
//! A `.glb` file is a 12-byte header followed by **chunks**:
//!
//! ```text
//! header   magic "glTF" · version 2 · total length          (3 × u32)
//! chunk 0  length · type "JSON" · the scene description     (padded with spaces)
//! chunk 1  length · type "BIN\0" · every vertex and index   (padded with zeros)
//! ```
//!
//! The JSON describes the data in three layers of indirection:
//!
//! - a **buffer** is a block of bytes (in a `.glb`, buffer 0 is the BIN chunk);
//! - a **buffer view** is a byte range of a buffer, with an optional stride
//!   between consecutive elements;
//! - an **accessor** reads `count` elements of one `type` (`SCALAR`, `VEC3`
//!   …) and one component type (`5126` = `f32`, `5123` = `u16` …) out of a
//!   buffer view, starting at `byteOffset`.
//!
//! [`Glb::accessor`] follows those three layers and returns plain `f64`s, so
//! the importer never has to think about strides or component types again.

use repo_rules::json::{self, Json};

/// What went wrong reading a `.glb`.
#[derive(Debug, Clone, PartialEq)]
pub enum GltfError {
    /// The file does not start with `glTF`.
    NotGlb,
    /// A glTF container version other than 2.
    UnsupportedVersion(u32),
    /// The file is shorter than its headers say.
    Truncated,
    /// The first chunk is not JSON.
    MissingJson,
    /// The JSON chunk is not valid JSON.
    Json(json::JsonError),
    /// The JSON is valid but describes something impossible (a missing
    /// accessor, a view past the end of its buffer, …).
    Invalid(String),
    /// A feature that makes the file unreadable without support for it.
    Unsupported(String),
}

impl std::fmt::Display for GltfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GltfError::NotGlb => write!(
                f,
                "not a binary glTF file (no `glTF` magic); export as .glb"
            ),
            GltfError::UnsupportedVersion(v) => {
                write!(f, "glTF container version {v} (only 2 is supported)")
            }
            GltfError::Truncated => write!(f, "the file is shorter than its header says"),
            GltfError::MissingJson => {
                write!(f, "the first chunk is not the JSON scene description")
            }
            GltfError::Json(e) => write!(f, "{e}"),
            GltfError::Invalid(m) => write!(f, "invalid glTF: {m}"),
            GltfError::Unsupported(m) => write!(f, "unsupported: {m}"),
        }
    }
}

const CHUNK_JSON: u32 = 0x4E4F_534A; // "JSON"
const CHUNK_BIN: u32 = 0x004E_4942; // "BIN\0"

/// A parsed `.glb`: its scene description and its binary chunk.
#[derive(Debug, Clone)]
pub struct Glb {
    /// The JSON scene description.
    pub json: Json,
    /// The BIN chunk (empty when the file has none).
    pub bin: Vec<u8>,
}

fn u32_at(b: &[u8], at: usize) -> Result<u32, GltfError> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or(GltfError::Truncated)
}

fn invalid(m: impl Into<String>) -> GltfError {
    GltfError::Invalid(m.into())
}

impl Glb {
    /// Reads either a binary `.glb` or a JSON `.gltf` file (resolving its
    /// companion `.bin` buffer relative to `path`).
    pub fn from_path(path: &std::path::Path) -> Result<Glb, GltfError> {
        let bytes =
            std::fs::read(path).map_err(|e| invalid(format!("reading {}: {e}", path.display())))?;
        let is_glb_ext = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("glb"));
        if is_glb_ext || bytes.get(0..4) == Some(b"glTF") {
            return Glb::parse(&bytes);
        }
        let text =
            std::str::from_utf8(&bytes).map_err(|_| invalid("the .gltf file is not UTF-8"))?;
        let json = json::parse(text).map_err(GltfError::Json)?;
        let bin = if let Some(buf0) = json.get("buffers").and_then(|b| b.items().first()) {
            if let Some(uri) = buf0.get("uri").and_then(Json::as_str) {
                if uri.starts_with("data:") {
                    return Err(GltfError::Unsupported(
                        "data-URI buffers are not supported; use external .bin or .glb".into(),
                    ));
                }
                let dir = path.parent().unwrap_or_else(|| std::path::Path::new("."));
                let bin_path = dir.join(uri);
                std::fs::read(&bin_path).map_err(|e| {
                    invalid(format!(
                        "reading companion buffer {}: {e}",
                        bin_path.display()
                    ))
                })?
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        Ok(Glb { json, bin })
    }

    /// Splits a `.glb` into its JSON and BIN chunks and parses the JSON.
    pub fn parse(bytes: &[u8]) -> Result<Glb, GltfError> {
        if bytes.get(0..4) != Some(b"glTF") {
            return Err(GltfError::NotGlb);
        }
        let version = u32_at(bytes, 4)?;
        if version != 2 {
            return Err(GltfError::UnsupportedVersion(version));
        }
        let total = u32_at(bytes, 8)? as usize;
        let bytes = bytes.get(..total).ok_or(GltfError::Truncated)?;

        let mut at = 12;
        let mut json = None;
        let mut bin = Vec::new();
        while at < bytes.len() {
            let len = u32_at(bytes, at)? as usize;
            let kind = u32_at(bytes, at + 4)?;
            let data = bytes
                .get(at + 8..at + 8 + len)
                .ok_or(GltfError::Truncated)?;
            match kind {
                CHUNK_JSON if json.is_none() => {
                    let text = std::str::from_utf8(data)
                        .map_err(|_| invalid("the JSON chunk is not UTF-8"))?;
                    json = Some(json::parse(text).map_err(GltfError::Json)?);
                }
                CHUNK_BIN if bin.is_empty() => bin = data.to_vec(),
                _ => {} // Unknown chunks must be ignored (glTF 2.0 §4.4.3).
            }
            if json.is_none() {
                return Err(GltfError::MissingJson);
            }
            at += 8 + len;
        }
        Ok(Glb {
            json: json.ok_or(GltfError::MissingJson)?,
            bin,
        })
    }

    /// Element `i` of the top-level array `kind` (`"meshes"`, `"nodes"` …).
    pub fn item(&self, kind: &str, i: usize) -> Result<&Json, GltfError> {
        self.json
            .get(kind)
            .and_then(|a| a.items().get(i))
            .ok_or_else(|| invalid(format!("{kind}[{i}] does not exist")))
    }

    /// Reads accessor `i` as `count` elements of `width` components each,
    /// flattened. Integer components marked `normalized` are mapped to
    /// `0..=1` (unsigned) or `-1..=1` (signed), as the specification says.
    pub fn accessor(&self, i: usize) -> Result<Accessor, GltfError> {
        let a = self.item("accessors", i)?;
        if a.get("sparse").is_some() {
            return Err(GltfError::Unsupported(format!(
                "accessor {i} is sparse (morph-target or edited data); apply the modifier before export"
            )));
        }
        let count = a
            .get("count")
            .and_then(Json::as_usize)
            .ok_or_else(|| invalid(format!("accessor {i} has no count")))?;
        let width = match a.get("type").and_then(Json::as_str) {
            Some("SCALAR") => 1,
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4") => 4,
            Some("MAT4") => 16,
            other => return Err(invalid(format!("accessor {i} has type {other:?}"))),
        };
        let ctype = a
            .get("componentType")
            .and_then(Json::as_usize)
            .ok_or_else(|| invalid(format!("accessor {i} has no componentType")))?;
        let size = match ctype {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return Err(invalid(format!("accessor {i} has componentType {ctype}"))),
        };
        let normalized = a.get("normalized") == Some(&Json::Bool(true));
        let mut values = Vec::with_capacity(count * width);
        let Some(view) = a.get("bufferView").and_then(Json::as_usize) else {
            // No buffer view: all zeros (glTF 2.0 §5.1.1).
            values.resize(count * width, 0.0);
            return Ok(Accessor { width, values });
        };
        let v = self.item("bufferViews", view)?;
        if v.get("buffer").and_then(Json::as_usize) != Some(0) {
            return Err(GltfError::Unsupported(format!(
                "buffer view {view} reads an external buffer; export as a single .glb"
            )));
        }
        let start = v.get("byteOffset").and_then(Json::as_usize).unwrap_or(0)
            + a.get("byteOffset").and_then(Json::as_usize).unwrap_or(0);
        let view_len = v
            .get("byteLength")
            .and_then(Json::as_usize)
            .ok_or_else(|| invalid(format!("buffer view {view} has no byteLength")))?;
        let view_end = v.get("byteOffset").and_then(Json::as_usize).unwrap_or(0) + view_len;
        let stride = v
            .get("byteStride")
            .and_then(Json::as_usize)
            .unwrap_or(size * width);
        if count > 0 {
            let end = start + stride * (count - 1) + size * width;
            if end > view_end || view_end > self.bin.len() {
                return Err(invalid(format!(
                    "accessor {i} reads past the end of its buffer view"
                )));
            }
        }
        for e in 0..count {
            for c in 0..width {
                let at = start + e * stride + c * size;
                let b = &self.bin[at..at + size];
                let x = match ctype {
                    5120 => {
                        let n = f64::from(b[0] as i8);
                        if normalized {
                            (n / 127.0).max(-1.0)
                        } else {
                            n
                        }
                    }
                    5121 => {
                        let n = f64::from(b[0]);
                        if normalized {
                            n / 255.0
                        } else {
                            n
                        }
                    }
                    5122 => {
                        let n = f64::from(i16::from_le_bytes([b[0], b[1]]));
                        if normalized {
                            (n / 32767.0).max(-1.0)
                        } else {
                            n
                        }
                    }
                    5123 => {
                        let n = f64::from(u16::from_le_bytes([b[0], b[1]]));
                        if normalized {
                            n / 65535.0
                        } else {
                            n
                        }
                    }
                    5125 => f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                    _ => f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                };
                values.push(x);
            }
        }
        Ok(Accessor { width, values })
    }
}

/// The values an accessor reads, flattened.
#[derive(Debug, Clone, PartialEq)]
pub struct Accessor {
    /// Components per element (3 for `VEC3`).
    pub width: usize,
    /// `count × width` numbers.
    pub values: Vec<f64>,
}

impl Accessor {
    /// Number of elements.
    pub fn count(&self) -> usize {
        self.values.len() / self.width.max(1)
    }

    /// Element `i`'s first `N` components.
    pub fn get<const N: usize>(&self, i: usize) -> [f64; N] {
        let mut out = [0.0; N];
        let s = &self.values[i * self.width..];
        for (k, o) in out.iter_mut().enumerate().take(self.width) {
            *o = s[k];
        }
        out
    }
}

/// Parsed optical transmission, IOR, and Beer–Lambert volume attenuation from
/// a glTF material's `KHR_materials_transmission`, `KHR_materials_ior`, and
/// `KHR_materials_volume` extensions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaterialTransmission {
    /// Transmission factor in `0..=1` (`KHR_materials_transmission`).
    pub transmission: f32,
    /// Index of refraction, `≥ 1.0` (`KHR_materials_ior`, default `1.5`).
    pub ior: f32,
    /// Linear RGB volumetric transmittance at `attenuation_distance`
    /// (`KHR_materials_volume.attenuationColor`, default `[1, 1, 1]`).
    pub attenuation_color: [f32; 3],
    /// Reference distance in metres (`KHR_materials_volume.attenuationDistance`,
    /// default `f32::INFINITY`).
    pub attenuation_distance: f32,
}

impl Default for MaterialTransmission {
    fn default() -> MaterialTransmission {
        MaterialTransmission {
            transmission: 0.0,
            ior: 1.5,
            attenuation_color: [1.0, 1.0, 1.0],
            attenuation_distance: f32::INFINITY,
        }
    }
}

/// Maps glTF `KHR_materials_transmission`, `KHR_materials_ior`, and
/// `KHR_materials_volume` on a material JSON object into [`MaterialTransmission`].
/// Any unsupported textures (`transmissionTexture`, `thicknessTexture`) are
/// reported into `warnings` while scalar factors are preserved.
pub fn parse_material_transmission(
    material: &Json,
    name: &str,
    warnings: &mut Vec<String>,
) -> MaterialTransmission {
    let mut out = MaterialTransmission::default();
    let Some(ext) = material.get("extensions") else {
        return out;
    };
    if let Some(tx) = ext.get("KHR_materials_transmission") {
        if let Some(f) = tx.get("transmissionFactor").and_then(Json::as_f64) {
            out.transmission = (f as f32).clamp(0.0, 1.0);
        }
        if tx.get("transmissionTexture").is_some() {
            warnings.push(format!(
                "material \"{name}\": transmissionTexture ignored, transmissionFactor kept"
            ));
        }
    }
    if let Some(ior_ext) = ext.get("KHR_materials_ior") {
        if let Some(n) = ior_ext.get("ior").and_then(Json::as_f64) {
            if n.is_finite() && n >= 1.0 {
                out.ior = n as f32;
            }
        }
    }
    if let Some(vol) = ext.get("KHR_materials_volume") {
        if let Some(c) = vol.get("attenuationColor").and_then(Json::floats::<3>) {
            out.attenuation_color = [
                (c[0] as f32).clamp(0.0, 1.0),
                (c[1] as f32).clamp(0.0, 1.0),
                (c[2] as f32).clamp(0.0, 1.0),
            ];
        }
        if let Some(d) = vol.get("attenuationDistance").and_then(Json::as_f64) {
            if d.is_finite() && d > 0.0 {
                out.attenuation_distance = d as f32;
            }
        }
        if vol.get("thicknessTexture").is_some() {
            warnings.push(format!(
                "material \"{name}\": thicknessTexture ignored, attenuation factors kept"
            ));
        }
    }
    out
}

#[cfg(test)]
#[path = "gltf_tests.rs"]
mod tests;
