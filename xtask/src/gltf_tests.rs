use super::*;

/// Wraps a JSON scene description and a BIN chunk into a `.glb`, padding
/// each chunk to 4 bytes the way the specification asks.
fn glb(json: &str, bin: &[u8]) -> Vec<u8> {
    let mut j = json.as_bytes().to_vec();
    while j.len() % 4 != 0 {
        j.push(b' ');
    }
    let mut b = bin.to_vec();
    while b.len() % 4 != 0 {
        b.push(0);
    }
    let total = 12 + 8 + j.len() + if b.is_empty() { 0 } else { 8 + b.len() };
    let mut out = Vec::new();
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(j.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&j);
    if !b.is_empty() {
        out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&b);
    }
    out
}

/// One accessor over buffer view 0, with `extra` JSON fields on the accessor
/// and `view_extra` on the view.
fn one_accessor(extra: &str, view_extra: &str, bin: &[u8]) -> Glb {
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":{n}}}],
        "bufferViews":[{{"buffer":0,"byteLength":{n}{view_extra}}}],
        "accessors":[{{"bufferView":0{extra}}}]}}"#,
        n = bin.len()
    );
    Glb::parse(&glb(&json, bin)).unwrap()
}

/// A file split into its two chunks: the JSON is parsed and the BIN bytes
/// are kept as they are.
#[test]
fn splits_a_glb_into_json_and_bin() {
    let g = Glb::parse(&glb(r#"{"asset":{"version":"2.0"}}"#, &[1, 2, 3, 4])).unwrap();
    assert!(g.json.get("asset").is_some());
    assert_eq!(g.bin, vec![1, 2, 3, 4]);
}

/// The header is checked before anything else: not `glTF`, version 1, a
/// length longer than the file, or a first chunk that is not JSON are each
/// their own error, so the message can say what to fix in Blender.
#[test]
fn header_problems_are_distinct_errors() {
    assert_eq!(
        Glb::parse(b"PK\x03\x04 a zip file").unwrap_err(),
        GltfError::NotGlb
    );
    let mut v1 = glb("{}", &[]);
    v1[4] = 1;
    assert_eq!(
        Glb::parse(&v1).unwrap_err(),
        GltfError::UnsupportedVersion(1)
    );
    let whole = glb("{}", &[9; 8]);
    assert_eq!(
        Glb::parse(&whole[..whole.len() - 4]).unwrap_err(),
        GltfError::Truncated
    );
    let mut bin_first = glb("{}", &[]);
    bin_first[16..20].copy_from_slice(b"BIN\0");
    assert_eq!(Glb::parse(&bin_first).unwrap_err(), GltfError::MissingJson);
}

/// Bad JSON inside a good container reports the JSON error and its byte.
#[test]
fn bad_json_chunk_is_a_json_error() {
    let e = Glb::parse(&glb("{oops}", &[])).unwrap_err();
    assert!(matches!(e, GltfError::Json(_)));
    assert!(e.to_string().contains("JSON error at byte 1"));
}

/// A VEC3 of `f32`s reads back as three numbers per element.
#[test]
fn reads_a_vec3_float_accessor() {
    let bin: Vec<u8> = [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    let g = one_accessor(r#","count":2,"type":"VEC3","componentType":5126"#, "", &bin);
    let a = g.accessor(0).unwrap();
    assert_eq!(a.count(), 2);
    assert_eq!(a.get::<3>(1), [4.0, 5.0, 6.0]);
}

/// `byteStride` skips the bytes between elements: here two `f32` positions
/// are interleaved with an unrelated `f32` each (stride 16 bytes), the way
/// exporters pack several attributes into one buffer view.
#[test]
fn honours_byte_stride() {
    let bin: Vec<u8> = [1.0f32, 2.0, 3.0, 99.0, 4.0, 5.0, 6.0, 99.0]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    let g = one_accessor(
        r#","count":2,"type":"VEC3","componentType":5126"#,
        r#","byteStride":16"#,
        &bin,
    );
    assert_eq!(
        g.accessor(0).unwrap().values,
        vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
    );
}

/// A `normalized` unsigned byte maps 0..=255 onto 0..=1 (255 → 1, 51 → 0.2),
/// and a normalized signed short maps −32767..=32767 onto −1..=1.
#[test]
fn maps_normalized_integers_to_unit_range() {
    let g = one_accessor(
        r#","count":2,"type":"SCALAR","componentType":5121,"normalized":true"#,
        "",
        &[255, 51],
    );
    assert_eq!(g.accessor(0).unwrap().values, vec![1.0, 0.2]);
    let bin: Vec<u8> = [-32767i16, 32767, -32768]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    let g = one_accessor(
        r#","count":3,"type":"SCALAR","componentType":5122,"normalized":true"#,
        "",
        &bin,
    );
    assert_eq!(g.accessor(0).unwrap().values, vec![-1.0, 1.0, -1.0]);
}

/// Without `normalized`, integers are read as whole numbers: how indices
/// are stored (here `u16` 0, 1, 65535).
#[test]
fn reads_integer_indices_unscaled() {
    let bin: Vec<u8> = [0u16, 1, 65535]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    let g = one_accessor(
        r#","count":3,"type":"SCALAR","componentType":5123"#,
        "",
        &bin,
    );
    assert_eq!(g.accessor(0).unwrap().values, vec![0.0, 1.0, 65535.0]);
}

/// An accessor whose last element ends past its buffer view is refused,
/// not read out of bounds.
#[test]
fn reading_past_the_view_is_invalid() {
    let g = one_accessor(
        r#","count":2,"type":"VEC3","componentType":5126"#,
        "",
        &[0; 12],
    );
    let e = g.accessor(0).unwrap_err();
    assert!(e.to_string().contains("past the end"));
}

/// Sparse accessors (edited or morph data) are refused with a hint to apply
/// the modifier in Blender; an unknown type or component type is invalid.
#[test]
fn sparse_and_unknown_accessors_are_refused() {
    let g = one_accessor(
        r#","count":1,"type":"SCALAR","componentType":5126,"sparse":{}"#,
        "",
        &[0; 4],
    );
    assert!(matches!(g.accessor(0), Err(GltfError::Unsupported(_))));
    let g = one_accessor(
        r#","count":1,"type":"MAT9","componentType":5126"#,
        "",
        &[0; 4],
    );
    assert!(matches!(g.accessor(0), Err(GltfError::Invalid(_))));
    let g = one_accessor(
        r#","count":1,"type":"SCALAR","componentType":5130"#,
        "",
        &[0; 8],
    );
    assert!(matches!(g.accessor(0), Err(GltfError::Invalid(_))));
}

/// An accessor with no buffer view is all zeros, as the specification says.
#[test]
fn accessor_without_a_view_is_zeros() {
    let json = r#"{"accessors":[{"count":2,"type":"VEC2","componentType":5126}]}"#;
    let g = Glb::parse(&glb(json, &[])).unwrap();
    assert_eq!(g.accessor(0).unwrap().values, vec![0.0; 4]);
}

/// A missing item names its array and index, so the error points at the
/// broken reference.
#[test]
fn a_missing_item_names_itself() {
    let g = Glb::parse(&glb(r#"{"meshes":[]}"#, &[])).unwrap();
    assert_eq!(
        g.item("meshes", 3).unwrap_err().to_string(),
        "invalid glTF: meshes[3] does not exist"
    );
}

/// `Accessor::get` copies only the components the accessor has, so reading
/// a VEC2 as `[f64; 3]` leaves the third zero rather than reading the next
/// element.
#[test]
fn get_pads_missing_components_with_zero() {
    let a = Accessor {
        width: 2,
        values: vec![1.0, 2.0, 3.0, 4.0],
    };
    assert_eq!(a.get::<3>(0), [1.0, 2.0, 0.0]);
    assert_eq!(a.count(), 2);
}

/// `parse_material_transmission` extracts `KHR_materials_transmission`,
/// `KHR_materials_ior`, and `KHR_materials_volume`, warns when unsupported
/// transmission/thickness textures are present, and defaults cleanly when absent.
#[test]
fn parse_material_transmission_reads_khr_extensions_and_warns_on_textures() {
    let empty = repo_rules::json::parse(r#"{}"#).unwrap();
    let mut w = Vec::new();
    assert_eq!(
        parse_material_transmission(&empty, "Plain", &mut w),
        MaterialTransmission::default()
    );
    assert!(w.is_empty());

    let glass = repo_rules::json::parse(
        r#"{
            "extensions": {
                "KHR_materials_transmission": {
                    "transmissionFactor": 0.95,
                    "transmissionTexture": {"index": 0}
                },
                "KHR_materials_ior": { "ior": 1.52 },
                "KHR_materials_volume": {
                    "attenuationColor": [0.2, 0.8, 0.2],
                    "attenuationDistance": 0.05,
                    "thicknessTexture": {"index": 1}
                }
            }
        }"#,
    )
    .unwrap();
    let tx = parse_material_transmission(&glass, "Bottle", &mut w);
    assert!((tx.transmission - 0.95).abs() < 1e-6);
    assert!((tx.ior - 1.52).abs() < 1e-6);
    assert_eq!(tx.attenuation_color, [0.2, 0.8, 0.2]);
    assert!((tx.attenuation_distance - 0.05).abs() < 1e-6);
    assert_eq!(w.len(), 2);
    assert!(w[0].contains("transmissionTexture"));
    assert!(w[1].contains("thicknessTexture"));
}
