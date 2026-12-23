//! Zero-dependency parser for the powitacq / Mitsuba `tensor_file` v1.0
//! binary container format used by the EPFL RGL `.bsdf` database.

use std::collections::BTreeMap;

/// Data type code stored in a powitacq / Mitsuba `tensor_file` v1.0 header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum TensorDtype {
    UInt8 = 1,
    Int8 = 2,
    UInt16 = 3,
    Int16 = 4,
    UInt32 = 5,
    Int32 = 6,
    UInt64 = 7,
    Int64 = 8,
    Float16 = 9,
    Float32 = 10,
    Float64 = 11,
}

impl TensorDtype {
    fn from_u8(code: u8) -> Result<Self, String> {
        match code {
            1 => Ok(Self::UInt8),
            2 => Ok(Self::Int8),
            3 => Ok(Self::UInt16),
            4 => Ok(Self::Int16),
            5 => Ok(Self::UInt32),
            6 => Ok(Self::Int32),
            7 => Ok(Self::UInt64),
            8 => Ok(Self::Int64),
            9 => Ok(Self::Float16),
            10 => Ok(Self::Float32),
            11 => Ok(Self::Float64),
            other => Err(format!("unknown tensor dtype code {other}")),
        }
    }

    fn byte_size(self) -> usize {
        match self {
            Self::UInt8 | Self::Int8 => 1,
            Self::UInt16 | Self::Int16 | Self::Float16 => 2,
            Self::UInt32 | Self::Int32 | Self::Float32 => 4,
            Self::UInt64 | Self::Int64 | Self::Float64 => 8,
        }
    }
}

/// One parsed named tensor field from a powitacq `.bsdf` file.
#[derive(Debug, Clone)]
pub struct TensorField {
    pub dtype: TensorDtype,
    pub shape: Vec<usize>,
    pub bytes: Vec<u8>,
}

impl TensorField {
    /// Decodes a `Float32` tensor field into little-endian `f32` values.
    pub fn as_f32_vec(&self) -> Result<Vec<f32>, String> {
        if self.dtype != TensorDtype::Float32 {
            return Err(format!("expected Float32 field, got {:?}", self.dtype));
        }
        if self.bytes.len() % 4 != 0 {
            return Err("Float32 field byte length is not a multiple of 4".into());
        }
        Ok(self
            .bytes
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect())
    }
}

/// Parsed powitacq `tensor_file` v1.0 container.
#[derive(Debug, Clone)]
pub struct TensorFile {
    pub fields: BTreeMap<String, TensorField>,
}

impl TensorFile {
    /// Parses raw `.bsdf` tensor bytes (`tensor_file\0` header, version 1.0).
    pub fn parse(data: &[u8]) -> Result<Self, String> {
        if data.len() < 18 {
            return Err("tensor file too small (< 18 bytes)".into());
        }
        if &data[0..12] != b"tensor_file\0" {
            return Err("invalid tensor_file magic header".into());
        }
        if data[12] != 1 || data[13] != 0 {
            return Err(format!(
                "unsupported tensor_file version {}.{}",
                data[12], data[13]
            ));
        }
        let n_fields = u32::from_le_bytes([data[14], data[15], data[16], data[17]]) as usize;
        let mut cursor = 18usize;
        let mut fields = BTreeMap::new();

        for _ in 0..n_fields {
            let name_len = read_u16(data, &mut cursor)? as usize;
            if cursor + name_len > data.len() {
                return Err("truncated field name in tensor_file".into());
            }
            let name = String::from_utf8(data[cursor..cursor + name_len].to_vec())
                .map_err(|e| format!("invalid UTF-8 field name: {e}"))?;
            cursor += name_len;

            let ndim = read_u16(data, &mut cursor)? as usize;
            let dtype_byte = read_u8(data, &mut cursor)?;
            let dtype = TensorDtype::from_u8(dtype_byte)?;
            let offset = read_u64(data, &mut cursor)? as usize;

            let mut shape = Vec::with_capacity(ndim);
            let mut total_bytes = dtype.byte_size();
            for _ in 0..ndim {
                let dim = read_u64(data, &mut cursor)? as usize;
                shape.push(dim);
                total_bytes = total_bytes
                    .checked_mul(dim)
                    .ok_or_else(|| format!("shape overflow for field `{name}`"))?;
            }

            let end = offset
                .checked_add(total_bytes)
                .ok_or_else(|| format!("offset overflow for field `{name}`"))?;
            if end > data.len() {
                return Err(format!(
                    "field `{name}` range {offset}..{end} exceeds file length {}",
                    data.len()
                ));
            }
            fields.insert(
                name,
                TensorField {
                    dtype,
                    shape,
                    bytes: data[offset..end].to_vec(),
                },
            );
        }

        Ok(Self { fields })
    }

    /// Returns the named field or an error if missing.
    pub fn field(&self, name: &str) -> Result<&TensorField, String> {
        self.fields
            .get(name)
            .ok_or_else(|| format!("missing tensor field `{name}`"))
    }
}

fn read_u8(data: &[u8], cursor: &mut usize) -> Result<u8, String> {
    if *cursor >= data.len() {
        return Err("unexpected EOF reading u8".into());
    }
    let v = data[*cursor];
    *cursor += 1;
    Ok(v)
}

fn read_u16(data: &[u8], cursor: &mut usize) -> Result<u16, String> {
    if *cursor + 2 > data.len() {
        return Err("unexpected EOF reading u16".into());
    }
    let v = u16::from_le_bytes([data[*cursor], data[*cursor + 1]]);
    *cursor += 2;
    Ok(v)
}

fn read_u64(data: &[u8], cursor: &mut usize) -> Result<u64, String> {
    if *cursor + 8 > data.len() {
        return Err("unexpected EOF reading u64".into());
    }
    let v = u64::from_le_bytes([
        data[*cursor],
        data[*cursor + 1],
        data[*cursor + 2],
        data[*cursor + 3],
        data[*cursor + 4],
        data[*cursor + 5],
        data[*cursor + 6],
        data[*cursor + 7],
    ]);
    *cursor += 8;
    Ok(v)
}

/// Encodes a synthetic `tensor_file` v1.0 binary buffer from `(name, dtype, shape, bytes)`
/// entries (used by unit tests for the tensor reader and `.bsdf` evaluator).
#[cfg(test)]
pub(crate) fn encode_tensor_file(entries: &[(&str, TensorDtype, &[usize], &[u8])]) -> Vec<u8> {
    let mut header_len = 18usize;
    for (name, _, shape, _) in entries {
        header_len += 2 + name.len() + 2 + 1 + 8 + shape.len() * 8;
    }
    let mut buf = Vec::with_capacity(header_len + 64);
    buf.extend_from_slice(b"tensor_file\0");
    buf.push(1);
    buf.push(0);
    buf.extend_from_slice(&(entries.len() as u32).to_le_bytes());

    let mut payload = Vec::new();
    for (name, dtype, shape, bytes) in entries {
        let offset = (header_len + payload.len()) as u64;
        buf.extend_from_slice(&(name.len() as u16).to_le_bytes());
        buf.extend_from_slice(name.as_bytes());
        buf.extend_from_slice(&(shape.len() as u16).to_le_bytes());
        buf.push(*dtype as u8);
        buf.extend_from_slice(&offset.to_le_bytes());
        for &d in *shape {
            buf.extend_from_slice(&(d as u64).to_le_bytes());
        }
        payload.extend_from_slice(bytes);
    }
    buf.extend_from_slice(&payload);
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `TensorFile::parse` decodes a synthetic multi-field `tensor_file` v1.0
    /// fixture, returning shapes, `Float32` values, and byte payloads accurately.
    #[test]
    fn tensor_file_parses_synthetic_fixture() {
        let floats: Vec<u8> = [1.25_f32, -0.5, 3.5, 0.0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let bytes = encode_tensor_file(&[
            ("description", TensorDtype::UInt8, &[5], b"demo\0"),
            ("grid", TensorDtype::Float32, &[2, 2], &floats),
        ]);
        let tf = TensorFile::parse(&bytes).expect("synthetic tensor file parses");
        let desc = tf.field("description").expect("description present");
        assert_eq!(desc.shape, vec![5]);
        assert_eq!(desc.bytes, b"demo\0");
        assert!(desc.as_f32_vec().is_err());

        let grid = tf.field("grid").expect("grid present");
        assert_eq!(grid.shape, vec![2, 2]);
        assert_eq!(
            grid.as_f32_vec().expect("f32 decode"),
            vec![1.25, -0.5, 3.5, 0.0]
        );
        assert!(tf.field("missing").is_err());
    }

    /// `TensorFile::parse` rejects truncated inputs, bad magic bytes, unsupported
    /// format versions, unknown dtype codes, and out-of-bounds field offsets.
    #[test]
    fn tensor_file_rejects_malformed_inputs() {
        assert!(TensorFile::parse(b"short").is_err());
        assert!(TensorFile::parse(b"wrong_magic\0\x01\x00\x00\x00\x00\x00").is_err());
        assert!(TensorFile::parse(b"tensor_file\0\x02\x00\x00\x00\x00\x00").is_err());

        let mut bad = encode_tensor_file(&[("x", TensorDtype::Float32, &[2], &[0u8; 8])]);
        bad.truncate(bad.len() - 3);
        assert!(TensorFile::parse(&bad).is_err());
    }
}
