//! Share codes: turning a board into a short, URL-safe text string and back.
//!
//! A board is packed into bytes (a version byte, the wires and parts, then a
//! CRC-32 checksum) and written in URL-safe base64, so a player can paste a
//! link and a friend sees exactly the same circuit.

use crate::PuzzleSession;
use alloc::string::String;
use alloc::vec::Vec;

/// Why a share code could not be read back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShareError {
    /// The text contains a character that is not in the URL-safe base64 alphabet.
    BadCharacter,
    /// The decoded bytes are too few to hold a version byte and a checksum.
    TooShort,
    /// The first byte names a format version this code does not understand.
    UnknownVersion,
    /// The CRC-32 checksum does not match the data, so the code was mistyped or damaged.
    CrcMismatch,
    /// The code is for a different level than expected (or its level id is unterminated).
    LevelMismatch,
}

/// A decoded version-1 puzzle share code: which level it is for, plus the raw wire bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    /// The id of the level the attempt was made on (for example `"level_1"`).
    pub level_id: String,
    /// The encoded wires: `(x, y)` byte pairs, each wire ended by a `255` byte.
    pub data: Vec<u8>,
}

/// The standard CRC-32 checksum (the one used by zip and PNG) of `data`.
///
/// A share code carries this number so a mistyped or truncated code is caught
/// instead of silently loading the wrong board.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFFFFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB88320;
            } else {
                crc >>= 1;
            }
        }
    }
    crc ^ 0xFFFFFFFFu32
}

const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Writes bytes as URL-safe base64 (`-` and `_` instead of `+` and `/`, no `=` padding),
/// so the result can sit in a link without escaping.
pub fn encode_b64(data: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < data.len() {
        let b0 = data[i];
        let b1 = if i + 1 < data.len() { data[i + 1] } else { 0 };
        let b2 = if i + 2 < data.len() { data[i + 2] } else { 0 };

        let n = ((b0 as u32) << 16) | ((b1 as u32) << 8) | (b2 as u32);

        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        if i + 1 < data.len() {
            out.push(B64[(n >> 6) as usize & 63] as char);
        }
        if i + 2 < data.len() {
            out.push(B64[n as usize & 63] as char);
        }
        i += 3;
    }
    out
}

/// Reads URL-safe base64 text back into bytes; the reverse of [`encode_b64`].
///
/// Any `=` padding is ignored; any other character outside the alphabet gives
/// [`ShareError::BadCharacter`].
pub fn decode_b64(s: &str) -> Result<Vec<u8>, ShareError> {
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0;
    for c in s.chars() {
        if c == '=' {
            continue;
        }
        let v = match c {
            'A'..='Z' => c as u32 - 'A' as u32,
            'a'..='z' => c as u32 - 'a' as u32 + 26,
            '0'..='9' => c as u32 - '0' as u32 + 52,
            '-' => 62,
            '_' => 63,
            _ => return Err(ShareError::BadCharacter),
        };
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Ok(out)
}

/// Packs a puzzle attempt into a version-1 share code: the level id and the
/// player's wires, followed by a CRC-32 checksum, as URL-safe base64.
pub fn encode_solution(session: &PuzzleSession) -> String {
    let mut data = Vec::new();
    data.push(1);
    data.extend_from_slice(session.level.id.as_bytes());
    data.push(0);

    for w in &session.edits.wires {
        for &(x, y) in &w.points {
            data.push(x as u8);
            data.push(y as u8);
        }
        data.push(255);
    }

    let crc = crc32(&data);
    data.extend_from_slice(&crc.to_be_bytes());
    encode_b64(&data)
}

/// Reads a version-1 share code made by [`encode_solution`], checking its checksum
/// and that it belongs to `expected_level` (pass `""` to accept any level).
pub fn decode_solution(sol: &str, expected_level: &str) -> Result<Attempt, ShareError> {
    let data = decode_b64(sol)?;
    if data.len() < 6 {
        return Err(ShareError::TooShort);
    }
    let crc_given = u32::from_be_bytes(data[data.len() - 4..].try_into().unwrap_or([0, 0, 0, 0]));
    let crc_actual = crc32(&data[..data.len() - 4]);
    if crc_given != crc_actual {
        return Err(ShareError::CrcMismatch);
    }
    if data[0] != 1 {
        return Err(ShareError::UnknownVersion);
    }

    let mut level_id = String::new();
    let mut i = 1;
    while i < data.len() - 4 && data[i] != 0 {
        level_id.push(data[i] as char);
        i += 1;
    }
    if i == data.len() - 4 {
        return Err(ShareError::LevelMismatch);
    }
    if level_id != expected_level && !expected_level.is_empty() {
        return Err(ShareError::LevelMismatch);
    }
    i += 1;

    let attempt_data = data[i..data.len() - 4].to_vec();
    Ok(Attempt {
        level_id,
        data: attempt_data,
    })
}

use crate::SandboxSession;

/// The one-byte code a part kind is stored as in a share code
/// (battery 1, switch 2, bulb 3, wire 4, resistor 5, capacitor 6, inductor 7).
pub fn part_kind_to_u8(kind: crate::PartKind) -> u8 {
    match kind {
        crate::PartKind::Battery => 1,
        crate::PartKind::Switch => 2,
        crate::PartKind::Bulb => 3,
        crate::PartKind::Wire => 4,
        crate::PartKind::Resistor => 5,
        crate::PartKind::Capacitor => 6,
        crate::PartKind::Inductor => 7,
    }
}

/// The part kind for a one-byte share-code value; the reverse of [`part_kind_to_u8`].
/// Returns `None` for an unknown code.
pub fn u8_to_part_kind(k: u8) -> Option<crate::PartKind> {
    match k {
        1 => Some(crate::PartKind::Battery),
        2 => Some(crate::PartKind::Switch),
        3 => Some(crate::PartKind::Bulb),
        4 => Some(crate::PartKind::Wire),
        5 => Some(crate::PartKind::Resistor),
        6 => Some(crate::PartKind::Capacitor),
        7 => Some(crate::PartKind::Inductor),
        _ => None,
    }
}

/// Packs a sandbox board into a version-2 share code: its wires, then each part's
/// kind, grid position, rotation and value (as an 8-byte float), then a CRC-32 checksum.
pub fn encode_share_v2(session: &SandboxSession) -> String {
    let mut data = Vec::new();
    data.push(2); // version 2

    // wires
    for w in &session.edits.wires {
        for &(x, y) in &w.points {
            data.push(x as u8);
            data.push(y as u8);
        }
        data.push(255);
    }
    data.push(254); // separator

    // parts
    for p in &session.edits.parts {
        data.push(part_kind_to_u8(p.kind));
        data.push(p.x as u8);
        data.push(p.y as u8);

        let rot_code = match p.rot {
            0 => 0,
            90 => 1,
            180 => 2,
            270 => 3,
            _ => 0,
        };
        data.push(rot_code);
        let v1_bytes = p.v1.to_be_bytes();
        data.extend_from_slice(&v1_bytes);
    }

    let crc = crc32(&data);
    data.extend_from_slice(&crc.to_be_bytes());
    encode_b64(&data)
}

/// Rebuilds a sandbox board from a share code made by [`encode_share_v2`].
///
/// A version-1 puzzle code is also accepted; only its wires are loaded.
pub fn decode_share_v2(sol: &str) -> Result<SandboxSession, ShareError> {
    let data = decode_b64(sol)?;
    if data.len() < 5 {
        return Err(ShareError::TooShort);
    }
    let crc_given = u32::from_be_bytes(data[data.len() - 4..].try_into().unwrap_or([0, 0, 0, 0]));
    let crc_actual = crc32(&data[..data.len() - 4]);
    if crc_given != crc_actual {
        return Err(ShareError::CrcMismatch);
    }

    if data[0] == 1 {
        let mut i = 1;
        while i < data.len() - 4 && data[i] != 0 {
            i += 1;
        }
        if i == data.len() - 4 {
            return Err(ShareError::LevelMismatch);
        }
        i += 1;

        let mut session = SandboxSession::new();
        while i < data.len() - 4 {
            let mut w = crate::level_format::LevelSolutionWire { points: Vec::new() };
            while i < data.len() - 4 && data[i] != 255 {
                if i + 1 < data.len() - 4 {
                    w.points.push((data[i] as i32, data[i + 1] as i32));
                }
                i += 2;
            }
            if !w.points.is_empty() {
                session.edits.wires.push(w);
            }
            i += 1;
        }
        return Ok(session);
    }

    if data[0] != 2 {
        return Err(ShareError::UnknownVersion);
    }

    let mut session = SandboxSession::new();
    let mut i = 1;

    while i < data.len() - 4 && data[i] != 254 {
        let mut w = crate::level_format::LevelSolutionWire { points: Vec::new() };
        while i < data.len() - 4 && data[i] != 255 && data[i] != 254 {
            if i + 1 < data.len() - 4 {
                w.points.push((data[i] as i32, data[i + 1] as i32));
            }
            i += 2;
        }
        if !w.points.is_empty() {
            session.edits.wires.push(w);
        }
        if i < data.len() - 4 && data[i] == 255 {
            i += 1;
        }
    }

    if i < data.len() - 4 && data[i] == 254 {
        i += 1;
    }

    while i + 12 <= data.len() - 4 {
        // 1(kind) + 1(x) + 1(y) + 1(rot) + 8(f64) = 12
        let kind = u8_to_part_kind(data[i]).unwrap_or(crate::PartKind::Wire);
        let x = data[i + 1] as i32;
        let y = data[i + 2] as i32;
        let rot_code = data[i + 3];
        let rot = match rot_code {
            0 => 0,
            1 => 90,
            2 => 180,
            3 => 270,
            _ => 0,
        };
        let mut v1_bytes = [0u8; 8];
        v1_bytes.copy_from_slice(&data[i + 4..i + 12]);
        let v1 = f64::from_be_bytes(v1_bytes);

        session
            .edits
            .parts
            .push(crate::level_format::LevelSolutionPart {
                kind,
                x,
                y,
                rot,
                v1,
                cell: None,
            });
        i += 12;
    }

    Ok(session)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level_format::Level;

    /// Verifies the CRC32 function against a known good value.
    #[test]
    fn crc32_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF43926);
    }

    /// Verifies Base64 encoding.
    #[test]
    fn base64_encode_test() {
        assert_eq!(encode_b64(b"hello"), "aGVsbG8");
    }

    /// Verifies Base64 decoding.
    #[test]
    fn base64_decode_test() {
        assert_eq!(decode_b64("aGVsbG8").unwrap(), b"hello");
    }

    /// Verifies invalid Base64 decoding.
    #[test]
    fn base64_decode_invalid() {
        assert_eq!(decode_b64("invalid!"), Err(ShareError::BadCharacter));
    }

    /// Verifies that an encoded solution round-trips correctly.
    #[test]
    fn encoded_solution_round_trips() {
        let mut session = PuzzleSession::new(Level {
            id: "level_1".into(),
            title: "".into(),
            hint: "".into(),
            grid: (10, 10),
            fixed_parts: alloc::vec![],
            palette: alloc::vec![],
            palette_cells: alloc::vec![],
            goals: alloc::vec![],
            solution_wires: alloc::vec![],
            solution_parts: alloc::vec![],
        });
        session.place(crate::level_format::LevelSolutionWire {
            points: alloc::vec![(0, 0), (1, 0)],
        });
        let encoded = encode_solution(&session);
        let attempt = decode_solution(&encoded, "level_1").unwrap();
        assert_eq!(attempt.level_id, "level_1");
    }

    /// Verifies various share error conditions.
    #[test]
    fn share_error_tests() {
        let session = PuzzleSession::new(Level {
            id: "level_1".into(),
            title: "".into(),
            hint: "".into(),
            grid: (10, 10),
            fixed_parts: alloc::vec![],
            palette: alloc::vec![],
            palette_cells: alloc::vec![],
            goals: alloc::vec![],
            solution_wires: alloc::vec![],
            solution_parts: alloc::vec![],
        });
        let encoded = encode_solution(&session);

        // bad character
        let mut bad_char = encoded.clone();
        bad_char.push('!');
        assert_eq!(
            decode_solution(&bad_char, "level_1"),
            Err(ShareError::BadCharacter)
        );

        // too short
        assert_eq!(decode_solution("AA", "level_1"), Err(ShareError::TooShort));

        // unknown version
        let mut data = decode_b64(&encoded).unwrap();
        data[0] = 99;
        let crc = crc32(&data[..data.len() - 4]);
        let data_len = data.len();
        data[data_len - 4..].copy_from_slice(&crc.to_be_bytes());
        assert_eq!(
            decode_solution(&encode_b64(&data), "level_1"),
            Err(ShareError::UnknownVersion)
        );

        // crc mismatch
        let mut bad_crc = decode_b64(&encoded).unwrap();
        let last = bad_crc.len() - 1;
        bad_crc[last] ^= 1;
        assert_eq!(
            decode_solution(&encode_b64(&bad_crc), "level_1"),
            Err(ShareError::CrcMismatch)
        );

        // level mismatch
        assert_eq!(
            decode_solution(&encoded, "level_5"),
            Err(ShareError::LevelMismatch)
        );

        // too short
        let too_short = alloc::vec![1, 2, 3];
        assert_eq!(
            decode_solution(&encode_b64(&too_short), "level_1"),
            Err(ShareError::TooShort)
        );

        // bad character
        assert_eq!(
            decode_solution("invalid chars !!", "level_1"),
            Err(ShareError::BadCharacter)
        );
    }

    /// Verifies that every `PartKind` round-trips through its single-byte
    /// share-code tag and unknown bytes return `None`.
    #[test]
    fn share_part_kind_byte_round_trip() {
        let kinds = [
            crate::PartKind::Battery,
            crate::PartKind::Switch,
            crate::PartKind::Bulb,
            crate::PartKind::Wire,
            crate::PartKind::Resistor,
            crate::PartKind::Capacitor,
            crate::PartKind::Inductor,
        ];
        for kind in kinds {
            assert_eq!(u8_to_part_kind(part_kind_to_u8(kind)), Some(kind));
        }
        assert_eq!(u8_to_part_kind(0), None);
        assert_eq!(u8_to_part_kind(99), None);
        // Base64 decoder ignores `=` padding.
        assert_eq!(decode_b64("aGVsbG8==").unwrap(), b"hello");
    }

    /// Verifies version-2 sandbox share codes round-trip wires, parts, and
    /// rotations, accept version-1 wire payloads, and reject malformed codes.
    #[test]
    fn share_v2_round_trip_and_errors() {
        let mut session = SandboxSession::new();
        session.place(crate::level_format::LevelSolutionWire {
            points: alloc::vec![(0, 0), (2, 0), (2, 1)],
        });
        for (idx, rot) in [0, 90, 180, 270].iter().enumerate() {
            session.place_part(crate::level_format::LevelSolutionPart {
                kind: crate::PartKind::Resistor,
                x: idx as i32,
                y: 1,
                rot: *rot,
                v1: 10.0 + idx as f64,
                cell: None,
            });
        }
        let code = encode_share_v2(&session);
        let decoded = decode_share_v2(&code).unwrap();
        assert_eq!(decoded.edits.wires.len(), 1);
        assert_eq!(decoded.edits.parts.len(), 4);
        assert_eq!(decoded.edits.parts[2].rot, 180);
        assert_eq!(decoded.edits.parts[3].v1, 13.0);

        // Version-1 share code decoded via decode_share_v2 loads its wires.
        let mut puzzle = PuzzleSession::new(Level {
            id: "level_1".into(),
            title: "".into(),
            hint: "".into(),
            grid: (10, 10),
            fixed_parts: alloc::vec![],
            palette: alloc::vec![],
            palette_cells: alloc::vec![],
            goals: alloc::vec![],
            solution_wires: alloc::vec![],
            solution_parts: alloc::vec![],
        });
        puzzle.place(crate::level_format::LevelSolutionWire {
            points: alloc::vec![(0, 0), (1, 0)],
        });
        let v1_code = encode_solution(&puzzle);
        let decoded_v1 = decode_share_v2(&v1_code).unwrap();
        assert_eq!(decoded_v1.edits.wires.len(), 1);

        // Error branches for decode_share_v2.
        assert_eq!(
            decode_share_v2("bad!").err(),
            Some(ShareError::BadCharacter)
        );
        assert_eq!(decode_share_v2("AA").err(), Some(ShareError::TooShort));

        let mut bad_crc = decode_b64(&code).unwrap();
        let last = bad_crc.len() - 1;
        bad_crc[last] ^= 1;
        assert_eq!(
            decode_share_v2(&encode_b64(&bad_crc)).err(),
            Some(ShareError::CrcMismatch)
        );

        let mut bad_ver = decode_b64(&code).unwrap();
        bad_ver[0] = 77;
        let len = bad_ver.len();
        let crc = crc32(&bad_ver[..len - 4]);
        bad_ver[len - 4..].copy_from_slice(&crc.to_be_bytes());
        assert_eq!(
            decode_share_v2(&encode_b64(&bad_ver)).err(),
            Some(ShareError::UnknownVersion)
        );

        // Version-1 payload without NUL terminator after level id returns LevelMismatch.
        let mut unterminated_v1 = alloc::vec![1, b'a', b'b'];
        let crc = crc32(&unterminated_v1);
        unterminated_v1.extend_from_slice(&crc.to_be_bytes());
        assert_eq!(
            decode_share_v2(&encode_b64(&unterminated_v1)).err(),
            Some(ShareError::LevelMismatch)
        );
    }
}
