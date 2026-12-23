//! Camera-only EXIF APP1 TIFF reader for `cargo xtask photo-pairs`.
//!
//! Reads **only** the five camera-setting EXIF tags (`FNumber`, `ExposureTime`,
//! `ISOSpeedRatings`, `FocalLength`, `FocalLengthIn35mmFilm`). Every other tag,
//! including GPS coordinates (`0x8825`), thumbnails, and serial numbers, is
//! skipped and never stored.

/// Camera exposure and lens metadata extracted from an EXIF APP1 block.
///
/// GPS, date/time, device serials, and all other EXIF tags are deliberately
/// omitted so no private metadata ever enters the pipeline.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct ExifCamera {
    /// Aperture f-number (`FNumber`, tag `0x829D`).
    pub f_number: Option<f64>,
    /// Shutter exposure time in seconds (`ExposureTime`, tag `0x829A`).
    pub exposure_time_s: Option<f64>,
    /// Sensor ISO speed (`ISOSpeedRatings`, tag `0x8827`).
    pub iso: Option<u32>,
    /// Physical focal length in millimetres (`FocalLength`, tag `0x920A`).
    pub focal_length_mm: Option<f64>,
    /// 35 mm-equivalent focal length in millimetres (`FocalLengthIn35mmFilm`, tag `0xA405`).
    pub focal_length_35mm: Option<f64>,
}

fn read_u16_endian(bytes: &[u8], offset: usize, little_endian: bool) -> Result<u16, String> {
    if offset + 2 > bytes.len() {
        return Err("truncated EXIF u16".into());
    }
    Ok(if little_endian {
        u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
    } else {
        u16::from_be_bytes([bytes[offset], bytes[offset + 1]])
    })
}

fn read_u32_endian(bytes: &[u8], offset: usize, little_endian: bool) -> Result<u32, String> {
    if offset + 4 > bytes.len() {
        return Err("truncated EXIF u32".into());
    }
    Ok(if little_endian {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    } else {
        u32::from_be_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    })
}

fn read_rational(tiff: &[u8], offset: usize, little_endian: bool) -> Result<Option<f64>, String> {
    let num = read_u32_endian(tiff, offset, little_endian)?;
    let den = read_u32_endian(tiff, offset + 4, little_endian)?;
    if den == 0 {
        return Ok(None);
    }
    Ok(Some(f64::from(num) / f64::from(den)))
}

fn parse_exif_tiff(tiff: &[u8]) -> Result<ExifCamera, String> {
    if tiff.len() < 8 {
        return Err("truncated TIFF header in EXIF APP1".into());
    }
    let little_endian = match &tiff[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return Err("invalid TIFF byte-order marker in EXIF".into()),
    };
    if read_u16_endian(tiff, 2, little_endian)? != 42 {
        return Err("invalid TIFF magic number in EXIF".into());
    }
    let ifd0_offset = read_u32_endian(tiff, 4, little_endian)? as usize;
    let ifd0_count = usize::from(read_u16_endian(tiff, ifd0_offset, little_endian)?);

    let mut exif_ifd_offset: Option<usize> = None;
    for i in 0..ifd0_count {
        let entry = ifd0_offset + 2 + i * 12;
        if entry + 12 > tiff.len() {
            break;
        }
        let tag = read_u16_endian(tiff, entry, little_endian)?;
        // Only follow ExifIFDPointer (0x8769); deliberately ignore GPS (0x8825) & all others.
        if tag == 0x8769 {
            exif_ifd_offset = Some(read_u32_endian(tiff, entry + 8, little_endian)? as usize);
            break;
        }
    }

    let Some(exif_off) = exif_ifd_offset else {
        return Ok(ExifCamera::default());
    };
    let exif_count = usize::from(read_u16_endian(tiff, exif_off, little_endian)?);
    let mut out = ExifCamera::default();

    for i in 0..exif_count {
        let entry = exif_off + 2 + i * 12;
        if entry + 12 > tiff.len() {
            break;
        }
        let tag = read_u16_endian(tiff, entry, little_endian)?;
        let ty = read_u16_endian(tiff, entry + 2, little_endian)?;
        let count = read_u32_endian(tiff, entry + 4, little_endian)?;
        let val_off = entry + 8;

        match tag {
            0x829A if ty == 5 && count >= 1 => {
                let ptr = read_u32_endian(tiff, val_off, little_endian)? as usize;
                out.exposure_time_s = read_rational(tiff, ptr, little_endian)?;
            }
            0x829D if ty == 5 && count >= 1 => {
                let ptr = read_u32_endian(tiff, val_off, little_endian)? as usize;
                out.f_number = read_rational(tiff, ptr, little_endian)?;
            }
            0x8827 if count >= 1 => {
                out.iso = match ty {
                    3 => Some(u32::from(read_u16_endian(tiff, val_off, little_endian)?)),
                    4 => Some(read_u32_endian(tiff, val_off, little_endian)?),
                    _ => None,
                };
            }
            0x920A if ty == 5 && count >= 1 => {
                let ptr = read_u32_endian(tiff, val_off, little_endian)? as usize;
                out.focal_length_mm = read_rational(tiff, ptr, little_endian)?;
            }
            0xA405 if count >= 1 => {
                out.focal_length_35mm = match ty {
                    3 => Some(f64::from(read_u16_endian(tiff, val_off, little_endian)?)),
                    4 => Some(f64::from(read_u32_endian(tiff, val_off, little_endian)?)),
                    _ => None,
                };
            }
            _ => {}
        }
    }

    Ok(out)
}

/// Reads camera settings (`FNumber`, `ExposureTime`, `ISOSpeedRatings`,
/// `FocalLength`, `FocalLengthIn35mmFilm`) from a JPEG's APP1 EXIF segment.
///
/// GPS tags and all other non-camera tags are skipped and never stored.
pub(crate) fn read_exif_camera(data: &[u8]) -> Result<ExifCamera, String> {
    if data.starts_with(b"Exif\0\0") {
        return parse_exif_tiff(&data[6..]);
    }
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return Err("not a JPEG file (missing SOI marker)".into());
    }
    let mut pos = 2usize;
    while pos + 2 <= data.len() {
        if data[pos] != 0xFF {
            break;
        }
        while pos < data.len() && data[pos] == 0xFF {
            pos += 1;
        }
        if pos >= data.len() {
            break;
        }
        let marker = data[pos];
        pos += 1;
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        if pos + 2 > data.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([data[pos], data[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > data.len() {
            break;
        }
        let seg = &data[pos + 2..pos + seg_len];
        pos += seg_len;

        if marker == 0xE1 && seg.starts_with(b"Exif\0\0") {
            return parse_exif_tiff(&seg[6..]);
        }
    }
    Ok(ExifCamera::default())
}
