//! Flat `f64` serialisation and deserialisation for [`AcousticLayout`].

use alloc::vec::Vec;

use crate::GeometryError;

use super::{
    Absorber, AcousticLayout, Emitter, EmitterKind, FloorPatch, LayoutPortal, LayoutRoom,
    ACOUSTIC_LAYOUT_VERSION,
};

const HEADER_LEN: usize = 6;
const ROOM_STRIDE: usize = 9;
const PATCH_STRIDE: usize = 6;
const PORTAL_STRIDE: usize = 9;
const ABSORBER_STRIDE: usize = 3;
const EMITTER_STRIDE: usize = 5;

#[inline(never)]
fn push_slice(out: &mut Vec<f64>, xs: &[f64]) {
    out.extend_from_slice(xs);
}

impl AcousticLayout {
    /// Serialises borrowed layout slices into a flat versioned `Vec<f64>`
    /// without allocating intermediate `Vec`s in WASM scene bridges.
    #[inline(never)]
    pub fn encode_parts(
        rooms: &[LayoutRoom],
        patches: &[FloorPatch],
        portals: &[LayoutPortal],
        absorbers: &[Absorber],
        emitters: &[Emitter],
    ) -> Vec<f64> {
        let cap = HEADER_LEN
            + rooms.len() * ROOM_STRIDE
            + patches.len() * PATCH_STRIDE
            + portals.len() * PORTAL_STRIDE
            + absorbers.len() * ABSORBER_STRIDE
            + emitters.len() * EMITTER_STRIDE;
        let mut out = Vec::with_capacity(cap);
        push_slice(
            &mut out,
            &[
                ACOUSTIC_LAYOUT_VERSION,
                rooms.len() as f64,
                patches.len() as f64,
                portals.len() as f64,
                absorbers.len() as f64,
                emitters.len() as f64,
            ],
        );

        for r in rooms {
            push_slice(
                &mut out,
                &[
                    r.min[0],
                    r.min[1],
                    r.min[2],
                    r.max[0],
                    r.max[1],
                    r.max[2],
                    f64::from(r.floor),
                    f64::from(r.walls),
                    f64::from(r.ceiling),
                ],
            );
        }
        for p in patches {
            push_slice(
                &mut out,
                &[
                    f64::from(p.room),
                    p.min[0],
                    p.min[1],
                    p.max[0],
                    p.max[1],
                    f64::from(p.material),
                ],
            );
        }
        for portal in portals {
            push_slice(
                &mut out,
                &[
                    f64::from(portal.rooms[0]),
                    f64::from(portal.rooms[1]),
                    portal.centre[0],
                    portal.centre[1],
                    portal.centre[2],
                    portal.width,
                    portal.height,
                    f64::from(portal.leaf),
                    portal.open,
                ],
            );
        }
        for a in absorbers {
            push_slice(
                &mut out,
                &[f64::from(a.room), f64::from(a.material), a.area],
            );
        }
        for e in emitters {
            push_slice(
                &mut out,
                &[
                    f64::from(e.kind as u16),
                    f64::from(e.room),
                    e.position[0],
                    e.position[1],
                    e.position[2],
                ],
            );
        }
        out
    }

    /// Serialises this layout into a flat versioned `Vec<f64>` suitable for
    /// zero-dependency transfer across WASM bridges.
    pub fn encode(&self) -> Vec<f64> {
        AcousticLayout::encode_parts(
            &self.rooms,
            &self.patches,
            &self.portals,
            &self.absorbers,
            &self.emitters,
        )
    }

    /// Decodes a flat `f64` buffer produced by [`Self::encode`] and validates
    /// every record. Refuses truncated, corrupt or out-of-bounds layouts with
    /// [`GeometryError::InvalidAcousticLayout`].
    #[inline(never)]
    pub fn decode(buf: &[f64]) -> Result<AcousticLayout, GeometryError> {
        if buf.len() < HEADER_LEN {
            return Err(GeometryError::InvalidAcousticLayout("truncated header"));
        }
        if buf[0] != ACOUSTIC_LAYOUT_VERSION {
            return Err(GeometryError::InvalidAcousticLayout("unsupported version"));
        }
        let n_rooms = parse_count(buf[1])?;
        let n_patches = parse_count(buf[2])?;
        let n_portals = parse_count(buf[3])?;
        let n_absorbers = parse_count(buf[4])?;
        let n_emitters = parse_count(buf[5])?;

        let expected = HEADER_LEN
            .checked_add(
                n_rooms
                    .checked_mul(ROOM_STRIDE)
                    .ok_or(GeometryError::InvalidAcousticLayout("length overflow"))?,
            )
            .and_then(|n| n.checked_add(n_patches.checked_mul(PATCH_STRIDE)?))
            .and_then(|n| n.checked_add(n_portals.checked_mul(PORTAL_STRIDE)?))
            .and_then(|n| n.checked_add(n_absorbers.checked_mul(ABSORBER_STRIDE)?))
            .and_then(|n| n.checked_add(n_emitters.checked_mul(EMITTER_STRIDE)?))
            .ok_or(GeometryError::InvalidAcousticLayout("length overflow"))?;

        if buf.len() != expected {
            return Err(GeometryError::InvalidAcousticLayout(
                "buffer length mismatch",
            ));
        }

        let mut it = buf[HEADER_LEN..].iter().copied();
        let mut next = || it.next().unwrap_or(0.0);

        let mut rooms = Vec::with_capacity(n_rooms);
        for _ in 0..n_rooms {
            let min = [next(), next(), next()];
            let max = [next(), next(), next()];
            let floor = parse_u16(next())?;
            let walls = parse_u16(next())?;
            let ceiling = parse_u16(next())?;
            rooms.push(LayoutRoom {
                min,
                max,
                floor,
                walls,
                ceiling,
            });
        }

        let mut patches = Vec::with_capacity(n_patches);
        for _ in 0..n_patches {
            let room = parse_u16(next())?;
            let min = [next(), next()];
            let max = [next(), next()];
            let material = parse_u16(next())?;
            patches.push(FloorPatch {
                room,
                min,
                max,
                material,
            });
        }

        let mut portals = Vec::with_capacity(n_portals);
        for _ in 0..n_portals {
            let r0 = parse_u16(next())?;
            let r1 = parse_u16(next())?;
            let centre = [next(), next(), next()];
            let width = next();
            let height = next();
            let leaf = parse_u16(next())?;
            let open = next();
            portals.push(LayoutPortal {
                rooms: [r0, r1],
                centre,
                width,
                height,
                leaf,
                open,
            });
        }

        let mut absorbers = Vec::with_capacity(n_absorbers);
        for _ in 0..n_absorbers {
            let room = parse_u16(next())?;
            let material = parse_u16(next())?;
            let area = next();
            absorbers.push(Absorber {
                room,
                material,
                area,
            });
        }

        let mut emitters = Vec::with_capacity(n_emitters);
        for _ in 0..n_emitters {
            let kind = EmitterKind::from_u16(parse_u16(next())?)?;
            let room = parse_u16(next())?;
            let position = [next(), next(), next()];
            emitters.push(Emitter {
                kind,
                room,
                position,
            });
        }

        let layout = AcousticLayout {
            rooms,
            patches,
            portals,
            absorbers,
            emitters,
        };
        layout.validate()?;
        Ok(layout)
    }
}

#[inline(never)]
fn parse_count(v: f64) -> Result<usize, GeometryError> {
    if !v.is_finite() || v < 0.0 || v > 65_535.0 {
        return Err(GeometryError::InvalidAcousticLayout("invalid record count"));
    }
    let n = v as usize;
    if (n as f64) != v {
        return Err(GeometryError::InvalidAcousticLayout(
            "non-integer record count",
        ));
    }
    Ok(n)
}

#[inline(never)]
fn parse_u16(v: f64) -> Result<u16, GeometryError> {
    if !v.is_finite() || v < 0.0 || v > f64::from(u16::MAX) {
        return Err(GeometryError::InvalidAcousticLayout("invalid u16 field"));
    }
    let n = v as u16;
    if f64::from(n) != v {
        return Err(GeometryError::InvalidAcousticLayout(
            "non-integer u16 field",
        ));
    }
    Ok(n)
}
