//! Self-contained RFC 1950 (zlib) and RFC 1951 (DEFLATE) inflater for
//! zero-dependency PNG decoding in `xtask`.

/// Inflates a zlib-wrapped DEFLATE stream (RFC 1950 + RFC 1951).
pub(crate) fn inflate_zlib(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 6 {
        return Err("zlib stream too short".into());
    }
    let cmf = data[0];
    let flg = data[1];
    if (cmf & 0x0f) != 8 {
        return Err(format!(
            "unsupported zlib compression method {}",
            cmf & 0x0f
        ));
    }
    if ((u16::from(cmf) << 8) | u16::from(flg)) % 31 != 0 {
        return Err("invalid zlib header checksum".into());
    }
    let mut start = 2usize;
    if (flg & 0x20) != 0 {
        start += 4;
    }
    if start > data.len() {
        return Err("truncated zlib header".into());
    }
    inflate_deflate(&data[start..])
}

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_buf: u64,
    bit_cnt: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_buf: 0,
            bit_cnt: 0,
        }
    }

    fn ensure(&mut self, bits: u32) {
        while self.bit_cnt < bits && self.byte_pos < self.data.len() {
            self.bit_buf |= u64::from(self.data[self.byte_pos]) << self.bit_cnt;
            self.byte_pos += 1;
            self.bit_cnt += 8;
        }
    }

    fn read_bits(&mut self, n: u32) -> Result<u32, String> {
        if n == 0 {
            return Ok(0);
        }
        self.ensure(n);
        if self.bit_cnt < n {
            return Err("unexpected EOF in deflate stream".into());
        }
        let val = (self.bit_buf & ((1u64 << n) - 1)) as u32;
        self.bit_buf >>= n;
        self.bit_cnt -= n;
        Ok(val)
    }

    fn align_byte(&mut self) {
        let drop = self.bit_cnt & 7;
        self.bit_buf >>= drop;
        self.bit_cnt -= drop;
    }

    fn read_u16_le(&mut self) -> Result<u16, String> {
        self.align_byte();
        let lo = self.read_bits(8)? as u16;
        let hi = self.read_bits(8)? as u16;
        Ok(lo | (hi << 8))
    }

    fn read_bytes(&mut self, n: usize, out: &mut Vec<u8>) -> Result<(), String> {
        self.align_byte();
        let mut remaining = n;
        while remaining > 0 && self.bit_cnt >= 8 {
            out.push((self.bit_buf & 0xff) as u8);
            self.bit_buf >>= 8;
            self.bit_cnt -= 8;
            remaining -= 1;
        }
        if self.byte_pos + remaining > self.data.len() {
            return Err("unexpected EOF in stored deflate block".into());
        }
        out.extend_from_slice(&self.data[self.byte_pos..self.byte_pos + remaining]);
        self.byte_pos += remaining;
        Ok(())
    }
}

struct HuffTable {
    max_bits: u32,
    /// Fast lookup indexed by bit-reversed `max_bits`-wide code: `(sym, len)`.
    table: Vec<(u16, u8)>,
}

impl HuffTable {
    fn from_lengths(lengths: &[u8]) -> Result<Self, String> {
        let max_bits = lengths.iter().copied().max().unwrap_or(0) as u32;
        if max_bits == 0 {
            return Ok(Self {
                max_bits: 1,
                table: vec![(0, 0); 2],
            });
        }
        if max_bits > 15 {
            return Err(format!("Huffman code too long: {max_bits}"));
        }
        let mut bl_count = [0u32; 16];
        for &l in lengths {
            if l > 0 {
                bl_count[usize::from(l)] += 1;
            }
        }
        let mut next_code = [0u32; 16];
        let mut code = 0u32;
        for bits in 1..=max_bits as usize {
            code = (code + bl_count[bits - 1]) << 1;
            next_code[bits] = code;
        }
        let size = 1usize << max_bits;
        let mut table = vec![(0u16, 0u8); size];
        for (sym, &len) in lengths.iter().enumerate() {
            if len == 0 {
                continue;
            }
            let c = next_code[usize::from(len)];
            next_code[usize::from(len)] += 1;
            let rev = reverse_bits(c, u32::from(len));
            let step = 1usize << len;
            let mut idx = rev as usize;
            while idx < size {
                table[idx] = (sym as u16, len);
                idx += step;
            }
        }
        Ok(Self { max_bits, table })
    }

    #[inline]
    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, String> {
        br.ensure(self.max_bits);
        let mask = (1u64 << self.max_bits) - 1;
        let idx = (br.bit_buf & mask) as usize;
        let (sym, len) = self.table[idx];
        if len == 0 || u32::from(len) > br.bit_cnt {
            return Err("invalid Huffman code in deflate stream".into());
        }
        br.bit_buf >>= len;
        br.bit_cnt -= u32::from(len);
        Ok(sym)
    }
}

fn reverse_bits(mut v: u32, bits: u32) -> u32 {
    let mut r = 0u32;
    for _ in 0..bits {
        r = (r << 1) | (v & 1);
        v >>= 1;
    }
    r
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u32; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn fixed_tables() -> Result<(HuffTable, HuffTable), String> {
    let mut lit = [0u8; 288];
    for l in &mut lit[0..=143] {
        *l = 8;
    }
    for l in &mut lit[144..=255] {
        *l = 9;
    }
    for l in &mut lit[256..=279] {
        *l = 7;
    }
    for l in &mut lit[280..=287] {
        *l = 8;
    }
    let dist = [5u8; 32];
    Ok((
        HuffTable::from_lengths(&lit)?,
        HuffTable::from_lengths(&dist)?,
    ))
}

fn dynamic_tables(br: &mut BitReader<'_>) -> Result<(HuffTable, HuffTable), String> {
    let hlit = br.read_bits(5)? as usize + 257;
    let hdist = br.read_bits(5)? as usize + 1;
    let hclen = br.read_bits(4)? as usize + 4;
    let mut cl_lens = [0u8; 19];
    for i in 0..hclen {
        cl_lens[CL_ORDER[i]] = br.read_bits(3)? as u8;
    }
    let cl_table = HuffTable::from_lengths(&cl_lens)?;
    let total = hlit + hdist;
    let mut lens = Vec::with_capacity(total);
    while lens.len() < total {
        let sym = cl_table.decode(br)?;
        match sym {
            0..=15 => lens.push(sym as u8),
            16 => {
                let prev = *lens
                    .last()
                    .ok_or_else(|| "repeat symbol 16 with no previous length".to_string())?;
                let rep = br.read_bits(2)? as usize + 3;
                for _ in 0..rep {
                    lens.push(prev);
                }
            }
            17 => {
                let rep = br.read_bits(3)? as usize + 3;
                lens.resize(lens.len() + rep, 0);
            }
            18 => {
                let rep = br.read_bits(7)? as usize + 11;
                lens.resize(lens.len() + rep, 0);
            }
            _ => return Err(format!("invalid code-length symbol {sym}")),
        }
    }
    if lens.len() != total {
        return Err("overshot Huffman code-length table".into());
    }
    Ok((
        HuffTable::from_lengths(&lens[..hlit])?,
        HuffTable::from_lengths(&lens[hlit..])?,
    ))
}

fn decode_huffman_block(
    br: &mut BitReader<'_>,
    lit_tbl: &HuffTable,
    dist_tbl: &HuffTable,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    loop {
        let sym = lit_tbl.decode(br)?;
        match sym {
            0..=255 => out.push(sym as u8),
            256 => break,
            257..=285 => {
                let li = usize::from(sym - 257);
                let length = usize::from(LEN_BASE[li]) + br.read_bits(LEN_EXTRA[li])? as usize;
                let dsym = dist_tbl.decode(br)? as usize;
                if dsym >= 30 {
                    return Err(format!("invalid distance symbol {dsym}"));
                }
                let dist = usize::from(DIST_BASE[dsym]) + br.read_bits(DIST_EXTRA[dsym])? as usize;
                if dist == 0 || dist > out.len() {
                    return Err(format!("invalid back-reference distance {dist}"));
                }
                let start = out.len() - dist;
                for i in 0..length {
                    let b = out[start + i];
                    out.push(b);
                }
            }
            _ => return Err(format!("invalid literal/length symbol {sym}")),
        }
    }
    Ok(())
}

fn inflate_deflate(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut br = BitReader::new(data);
    let mut out = Vec::new();
    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                let len = br.read_u16_le()?;
                let nlen = br.read_u16_le()?;
                if len != !nlen {
                    return Err("stored block LEN/NLEN mismatch".into());
                }
                br.read_bytes(usize::from(len), &mut out)?;
            }
            1 | 2 => {
                let (lit_tbl, dist_tbl) = if btype == 1 {
                    fixed_tables()?
                } else {
                    dynamic_tables(&mut br)?
                };
                decode_huffman_block(&mut br, &lit_tbl, &dist_tbl, &mut out)?;
            }
            _ => return Err(format!("invalid deflate block type {btype}")),
        }
        if bfinal != 0 {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zlib_stored(payload: &[u8]) -> Vec<u8> {
        let mut out = vec![0x78, 0x01];
        out.push(0x01); // BFINAL=1, BTYPE=00 (stored)
        let len = payload.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(payload);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out
    }

    /// Inflates a stored zlib block cleanly and rejects corrupted headers,
    /// invalid compression methods, and LEN/NLEN mismatches.
    #[test]
    fn inflate_zlib_stored_and_error_checks() {
        let payload = b"simbiguity procedural material calibration";
        let z = zlib_stored(payload);
        assert_eq!(inflate_zlib(&z).expect("stored inflate"), payload);

        assert!(inflate_zlib(&[0x78, 0x01]).is_err());
        assert!(inflate_zlib(&[0x79, 0x00, 0, 0, 0, 0]).is_err());
        assert!(inflate_zlib(&[0x78, 0x02, 0, 0, 0, 0]).is_err());

        let mut bad_nlen = z;
        bad_nlen[5] ^= 0xff;
        assert!(inflate_zlib(&bad_nlen).is_err());
    }

    /// Inflates a fixed-Huffman DEFLATE block containing literal bytes and a
    /// back-reference run (RLE overlap where `length > distance`).
    #[test]
    fn inflate_zlib_fixed_huffman_with_backreference() {
        // Standard zlib bytes for "AAAAA" via fixed Huffman (literal 'A' + back-reference):
        let fixed_aaaaa = [
            0x78, 0x9c, 0x73, 0x74, 0x04, 0x02, 0x00, 0x03, 0xd4, 0x01, 0x46,
        ];
        assert_eq!(inflate_zlib(&fixed_aaaaa).expect("fixed inflate"), b"AAAAA");
    }

    /// Inflates a dynamic-Huffman DEFLATE block (BTYPE = 2), the kind real
    /// PNG and zlib encoders write once data is long enough to be worth a
    /// custom code. A 100-letter DNA strand uses only A, C, G and T, so zlib
    /// level 9 sends its own code-length table instead of the fixed code and
    /// squeezes it to 59 bytes. Reading that table (including its run-length
    /// repeat symbols) and decoding with it must give back the exact strand.
    #[test]
    fn inflate_zlib_dynamic_huffman_dna_strand() {
        let strand = b"AACGTCCGGCATGTTACACATCTACAAACGTGATGGTTGTACCGCATACCACCC\
TGGGGTACCCTAAGCAATGGGTTGCAACCGCTAGTAAATGGCAACG";
        let z = [
            0x78, 0xda, 0x1d, 0xca, 0xc1, 0x09, 0x00, 0x40, 0x0c, 0x02, 0xc1, 0xda, 0xc4, 0x87,
            0x0d, 0xd8, 0x7f, 0x2d, 0x59, 0xc3, 0x1d, 0x24, 0x4c, 0x56, 0x72, 0x6a, 0x27, 0x56,
            0xd3, 0xca, 0xbc, 0x7a, 0x53, 0xbb, 0x04, 0x85, 0x03, 0x78, 0x09, 0x83, 0x6f, 0x30,
            0x6f, 0x94, 0xc2, 0x57, 0x2d, 0x63, 0x5b, 0x57, 0x71, 0x7c, 0x1c, 0xe4, 0x00, 0x7c,
            0x12, 0x1b, 0xba,
        ];
        assert_eq!((z[2] >> 1) & 3, 2, "first block must be dynamic Huffman");
        assert_eq!(inflate_zlib(&z).expect("dynamic inflate"), strand);
    }

    /// `reverse_bits` mirrors low bit sequences cleanly for Huffman table indexing.
    #[test]
    fn reverse_bits_mirrors_expected_widths() {
        assert_eq!(reverse_bits(0b10110, 5), 0b01101);
        assert_eq!(reverse_bits(0b1000, 4), 0b0001);
        assert_eq!(reverse_bits(0, 8), 0);
    }
}
