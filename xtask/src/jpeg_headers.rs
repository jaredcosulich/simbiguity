//! JPEG marker segment parser (`DQT`, `DHT`, `DRI`, `SOF0`, `SOS`) and
//! canonical Huffman table construction for [`crate::jpeg_decode`].

/// Natural-order index for each zig-zag position `0..64`.
pub(crate) const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

#[derive(Clone, Default)]
pub(crate) struct HuffmanTable {
    codes: Vec<(u16, u8, u8)>, // (code, bit_len, symbol)
    valid: bool,
}

impl HuffmanTable {
    pub(crate) fn from_counts(counts: &[u8; 16], symbols: &[u8]) -> Result<Self, String> {
        let mut codes = Vec::with_capacity(symbols.len());
        let mut code: u32 = 0;
        let mut sym_idx = 0usize;
        for (bits_minus_1, &count) in counts.iter().enumerate() {
            let bit_len = (bits_minus_1 + 1) as u8;
            for _ in 0..count {
                if sym_idx >= symbols.len() {
                    return Err("truncated JPEG Huffman symbol list".into());
                }
                if code >= (1u32 << bit_len) {
                    return Err("invalid JPEG Huffman tree overflow".into());
                }
                codes.push((code as u16, bit_len, symbols[sym_idx]));
                code += 1;
                sym_idx += 1;
            }
            code <<= 1;
        }
        Ok(Self { codes, valid: true })
    }

    pub(crate) fn decode_symbol(
        &self,
        mut read_bit: impl FnMut() -> Result<u16, String>,
    ) -> Result<u8, String> {
        if !self.valid {
            return Err("missing JPEG Huffman table".into());
        }
        let mut code: u16 = 0;
        for len in 1..=16u8 {
            let bit = read_bit()?;
            code = (code << 1) | bit;
            for &(c, l, sym) in &self.codes {
                if l == len && c == code {
                    return Ok(sym);
                }
            }
        }
        Err("invalid JPEG Huffman code in entropy stream".into())
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ComponentSpec {
    pub id: u8,
    pub h_samp: u8,
    pub v_samp: u8,
    pub qt_id: usize,
    pub dc_id: usize,
    pub ac_id: usize,
}

pub(crate) struct JpegFrameHeader {
    pub width: u16,
    pub height: u16,
    pub qt: [[u16; 64]; 4],
    pub dc_tables: [HuffmanTable; 4],
    pub ac_tables: [HuffmanTable; 4],
    pub components: Vec<ComponentSpec>,
    pub restart_interval: u16,
    pub scan_data_start: usize,
}

fn parse_dqt(
    seg: &[u8],
    qt: &mut [[u16; 64]; 4],
    qt_present: &mut [bool; 4],
) -> Result<(), String> {
    let mut i = 0usize;
    while i < seg.len() {
        let pq_tq = seg[i];
        let precision = pq_tq >> 4;
        let table_id = usize::from(pq_tq & 0x0F);
        i += 1;
        if table_id >= 4 {
            return Err(format!("invalid DQT table id {table_id}"));
        }
        if precision == 0 {
            if i + 64 > seg.len() {
                return Err("truncated 8-bit DQT table".into());
            }
            for zz in 0..64 {
                qt[table_id][ZIGZAG[zz]] = u16::from(seg[i + zz]);
            }
            i += 64;
        } else if precision == 1 {
            if i + 128 > seg.len() {
                return Err("truncated 16-bit DQT table".into());
            }
            for zz in 0..64 {
                qt[table_id][ZIGZAG[zz]] =
                    u16::from_be_bytes([seg[i + zz * 2], seg[i + zz * 2 + 1]]);
            }
            i += 128;
        } else {
            return Err(format!("unsupported DQT precision {precision}"));
        }
        qt_present[table_id] = true;
    }
    Ok(())
}

fn parse_dht(
    seg: &[u8],
    dc_tables: &mut [HuffmanTable; 4],
    ac_tables: &mut [HuffmanTable; 4],
) -> Result<(), String> {
    let mut i = 0usize;
    while i < seg.len() {
        if i + 17 > seg.len() {
            return Err("truncated DHT header".into());
        }
        let tc_th = seg[i];
        let class = tc_th >> 4;
        let table_id = usize::from(tc_th & 0x0F);
        if table_id >= 4 || class > 1 {
            return Err("invalid DHT class or table id".into());
        }
        let mut counts = [0u8; 16];
        counts.copy_from_slice(&seg[i + 1..i + 17]);
        let total: usize = counts.iter().map(|&c| usize::from(c)).sum();
        i += 17;
        if i + total > seg.len() {
            return Err("truncated DHT symbols".into());
        }
        let table = HuffmanTable::from_counts(&counts, &seg[i..i + total])?;
        if class == 0 {
            dc_tables[table_id] = table;
        } else {
            ac_tables[table_id] = table;
        }
        i += total;
    }
    Ok(())
}

fn parse_sof0(seg: &[u8]) -> Result<(u16, u16, Vec<ComponentSpec>), String> {
    if seg.len() < 6 {
        return Err("truncated SOF0 segment".into());
    }
    let precision = seg[0];
    if precision != 8 {
        return Err(format!("unsupported JPEG sample precision {precision}-bit"));
    }
    let height = u16::from_be_bytes([seg[1], seg[2]]);
    let width = u16::from_be_bytes([seg[3], seg[4]]);
    let ncomp = usize::from(seg[5]);
    if (ncomp != 1 && ncomp != 3) || seg.len() != 6 + ncomp * 3 {
        return Err(format!("unsupported JPEG component count {ncomp}"));
    }
    let mut components = Vec::with_capacity(ncomp);
    for c in 0..ncomp {
        let base = 6 + c * 3;
        let id = seg[base];
        let hv = seg[base + 1];
        let h_samp = hv >> 4;
        let v_samp = hv & 0x0F;
        let qt_id = usize::from(seg[base + 2]);
        if h_samp == 0 || v_samp == 0 || h_samp > 2 || v_samp > 2 || qt_id >= 4 {
            return Err("unsupported JPEG subsampling factor or quantization table".into());
        }
        components.push(ComponentSpec {
            id,
            h_samp,
            v_samp,
            qt_id,
            dc_id: 0,
            ac_id: 0,
        });
    }
    Ok((width, height, components))
}

fn parse_sos(seg: &[u8], components: &mut [ComponentSpec]) -> Result<(), String> {
    if seg.len() < 4 {
        return Err("truncated SOS segment".into());
    }
    let ns = usize::from(seg[0]);
    if ns != components.len() || seg.len() != 1 + ns * 2 + 3 {
        return Err("JPEG scan component count does not match frame header".into());
    }
    for s in 0..ns {
        let cid = seg[1 + s * 2];
        let td_ta = seg[2 + s * 2];
        let dc_id = usize::from(td_ta >> 4);
        let ac_id = usize::from(td_ta & 0x0F);
        if dc_id >= 4 || ac_id >= 4 {
            return Err("invalid SOS Huffman table selector".into());
        }
        let comp = components
            .iter_mut()
            .find(|c| c.id == cid)
            .ok_or_else(|| format!("SOS references unknown component id {cid}"))?;
        comp.dc_id = dc_id;
        comp.ac_id = ac_id;
    }
    Ok(())
}

/// Parses JPEG header markers up to `SOS` and validates that the frame is
/// baseline sequential 8-bit Huffman (`SOF0`).
pub(crate) fn parse_jpeg_headers(data: &[u8]) -> Result<JpegFrameHeader, String> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return Err("not a JPEG file (missing SOI 0xFFD8 marker)".into());
    }
    let mut pos = 2usize;
    let mut qt = [[1u16; 64]; 4];
    let mut qt_present = [false; 4];
    let mut dc_tables: [HuffmanTable; 4] = Default::default();
    let mut ac_tables: [HuffmanTable; 4] = Default::default();
    let mut width = 0u16;
    let mut height = 0u16;
    let mut components: Vec<ComponentSpec> = Vec::new();
    let mut restart_interval = 0u16;
    let mut scan_data_start: Option<usize> = None;

    while pos + 2 <= data.len() {
        if data[pos] != 0xFF {
            return Err(format!("expected JPEG marker 0xFF at offset {pos}"));
        }
        while pos < data.len() && data[pos] == 0xFF {
            pos += 1;
        }
        if pos >= data.len() {
            break;
        }
        let marker = data[pos];
        pos += 1;
        match marker {
            0xD8 | 0x01 | 0xD0..=0xD7 => continue,
            0xD9 => break,
            0xC2 => {
                return Err(
                    "progressive JPEG (SOF2) is not supported; please export a baseline (sequential) JPEG"
                        .into(),
                );
            }
            0xC9 | 0xCA | 0xCB | 0xCD | 0xCE | 0xCF => {
                return Err(
                    "arithmetic-coded JPEG is not supported; please export a baseline Huffman JPEG"
                        .into(),
                );
            }
            0xC1 | 0xC3 | 0xC5 | 0xC6 | 0xC7 => {
                return Err(format!(
                    "unsupported JPEG frame type 0xFF{marker:02X}; please export a baseline (SOF0) JPEG"
                ));
            }
            _ => {}
        }

        if pos + 2 > data.len() {
            return Err("truncated JPEG segment length".into());
        }
        let seg_len = u16::from_be_bytes([data[pos], data[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > data.len() {
            return Err("invalid JPEG segment length".into());
        }
        let seg = &data[pos + 2..pos + seg_len];
        pos += seg_len;

        match marker {
            0xDB => parse_dqt(seg, &mut qt, &mut qt_present)?,
            0xC4 => parse_dht(seg, &mut dc_tables, &mut ac_tables)?,
            0xDD => {
                if seg.len() != 2 {
                    return Err("invalid DRI length".into());
                }
                restart_interval = u16::from_be_bytes([seg[0], seg[1]]);
            }
            0xC0 => {
                let (w, h, comps) = parse_sof0(seg)?;
                width = w;
                height = h;
                components = comps;
            }
            0xDA => {
                parse_sos(seg, &mut components)?;
                scan_data_start = Some(pos);
                break;
            }
            _ => {}
        }
    }

    let scan_data_start =
        scan_data_start.ok_or_else(|| "JPEG missing Start of Scan (SOS)".to_string())?;
    if width == 0 || height == 0 || components.is_empty() {
        return Err("JPEG missing SOF0 dimensions".into());
    }
    for c in &components {
        if !qt_present[c.qt_id] {
            return Err(format!("missing quantization table {}", c.qt_id));
        }
    }

    Ok(JpegFrameHeader {
        width,
        height,
        qt,
        dc_tables,
        ac_tables,
        components,
        restart_interval,
        scan_data_start,
    })
}
