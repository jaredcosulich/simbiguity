//! How long a room rings: absorption, Sabine and Eyring.
//!
//! When a sound stops, its echoes keep bouncing round the room. Each time
//! they hit a surface, a fraction α (the *absorption coefficient*) is soaked
//! up and the rest reflects. The **reverberation time** `T60` is how long the
//! sound takes to fade by 60 dB, to a millionth of its energy.
//!
//! Wallace Sabine measured lecture halls at Harvard in 1898 and found
//!
//! `T60 = 0.161 · V / A`
//!
//! with `V` the room's volume in m³ and `A = Σ Sᵢ·αᵢ` its total absorption
//! in m² ("metric sabins"): every surface's area times its α, added up. A
//! bigger room rings longer (echoes travel further between bounces); more
//! absorption rings shorter. The 0.161 s/m is `24·ln 10 / c` with the speed
//! of sound `c = 343 m/s`.
//!
//! Sabine assumes each bounce takes away only a little. In a very absorbent
//! room it overestimates: a room with α = 1 everywhere has no echoes at all,
//! yet Sabine still gives a finite T60. **Eyring** fixed this in 1930:
//!
//! `T60 = 0.161 · V / (−S · ln(1 − ᾱ))`
//!
//! with `S` the total surface area and `ᾱ = A/S` the mean absorption. For
//! small ᾱ, `−ln(1 − ᾱ) ≈ ᾱ` and the two agree; as ᾱ → 1, Eyring's T60 → 0.

use alloc::vec::Vec;
use simbiguity_math::float::ln;

use crate::error::{positive, within, AudioError};
use crate::materials;

/// Sabine's constant `24·ln(10)/c` for c = 343 m/s, in seconds per metre:
/// the 0.161 in `T60 = 0.161·V/A`.
pub const SABINE: f64 = 0.161;

/// One patch of surface: an area and how much of each octave band it
/// absorbs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surface {
    /// Area in m².
    pub area: f64,
    /// Absorption coefficient α (`0..=1`) at each of [`crate::BANDS_HZ`].
    pub absorption: [f64; 6],
}

impl Surface {
    /// A surface of `area` m² made of catalog material `id` (`"oak"`,
    /// `"wool-carpet"`, `"marble"`, …).
    pub fn of(id: &str, area: f64) -> Result<Surface, AudioError> {
        Surface::new(area, materials::absorption(id)?)
    }

    /// A surface with explicit absorption coefficients, for materials the
    /// catalog does not list (an audience, a bookcase, an open window: α = 1).
    pub fn new(area: f64, absorption: [f64; 6]) -> Result<Surface, AudioError> {
        let area = within(area, 0.0, f64::MAX, "surface area")?;
        for a in absorption {
            within(a, 0.0, 1.0, "absorption coefficient")?;
        }
        Ok(Surface { area, absorption })
    }

    /// The same absorption at every band.
    pub fn uniform(area: f64, alpha: f64) -> Result<Surface, AudioError> {
        Surface::new(area, [alpha; 6])
    }

    /// This surface's absorption area `S·α` at each band, in m² (sabins).
    pub fn sabins(&self) -> [f64; 6] {
        self.absorption.map(|a| a * self.area)
    }
}

/// A room as the acoustics sees it: a volume of air and the surfaces round
/// it.
#[derive(Debug, Clone, PartialEq)]
pub struct Room {
    volume: f64,
    surfaces: Vec<Surface>,
}

impl Room {
    /// A room of `volume` m³ bounded by `surfaces`.
    pub fn new(volume: f64, surfaces: Vec<Surface>) -> Result<Room, AudioError> {
        let volume = positive(volume, "room volume")?;
        Ok(Room { volume, surfaces })
    }

    /// A shoebox room `length × width × height` metres with a `floor`, a
    /// `ceiling` and four `walls` each made of one catalog material.
    pub fn shoebox(
        length: f64,
        width: f64,
        height: f64,
        floor: &str,
        walls: &str,
        ceiling: &str,
    ) -> Result<Room, AudioError> {
        let l = positive(length, "room length")?;
        let w = positive(width, "room width")?;
        let h = positive(height, "room height")?;
        Room::new(
            l * w * h,
            alloc::vec![
                Surface::of(floor, l * w)?,
                Surface::of(ceiling, l * w)?,
                Surface::of(walls, 2.0 * (l + w) * h)?,
            ],
        )
    }

    /// Adds another patch of surface (a rug, a bookcase, a window). Its
    /// area is *added* to the room's surface, so to cover part of the floor,
    /// shrink the floor first or give the patch the difference in α.
    pub fn with(mut self, surface: Surface) -> Room {
        self.surfaces.push(surface);
        self
    }

    /// The volume in m³.
    pub fn volume(&self) -> f64 {
        self.volume
    }

    /// The surfaces round the room.
    pub fn surfaces(&self) -> &[Surface] {
        &self.surfaces
    }

    /// Total surface area `S` in m².
    pub fn surface_area(&self) -> f64 {
        self.surfaces.iter().map(|s| s.area).sum()
    }

    /// Total absorption `A = Σ Sᵢ·αᵢ` at each band, in m² (sabins).
    pub fn absorption(&self) -> [f64; 6] {
        let mut a = [0.0; 6];
        for s in &self.surfaces {
            for (t, x) in a.iter_mut().zip(s.sabins()) {
                *t += x;
            }
        }
        a
    }

    /// Mean absorption coefficient `ᾱ = A/S` at each band.
    pub fn mean_absorption(&self) -> [f64; 6] {
        let s = self.surface_area();
        self.absorption().map(|a| if s > 0.0 { a / s } else { 0.0 })
    }

    /// Reverberation time at each band by Sabine's formula, in seconds.
    pub fn rt60_sabine(&self) -> Result<[f64; 6], AudioError> {
        let a = self.absorption();
        let mut t = [0.0; 6];
        for (t, a) in t.iter_mut().zip(a) {
            *t = sabine_rt60(self.volume, a)?;
        }
        Ok(t)
    }

    /// Reverberation time at each band by Eyring's formula, in seconds.
    pub fn rt60_eyring(&self) -> Result<[f64; 6], AudioError> {
        let s = self.surface_area();
        let mut t = [0.0; 6];
        for (t, a) in t.iter_mut().zip(self.mean_absorption()) {
            *t = eyring_rt60(self.volume, s, a)?;
        }
        Ok(t)
    }

    /// The *room constant* `R = S·ᾱ / (1 − ᾱ)` at each band, in m². It sets
    /// how loud the reverberant sound is: a sound source of power `W` makes a
    /// reverberant intensity of `4W/R` everywhere in the room. A dead room
    /// (large R) has a quiet reverberant field; a live one a loud field.
    pub fn room_constant(&self) -> [f64; 6] {
        let s = self.surface_area();
        self.mean_absorption().map(|a| {
            if a >= 1.0 {
                f64::INFINITY
            } else {
                s * a / (1.0 - a)
            }
        })
    }
}

/// Sabine's reverberation time `T60 = 0.161·V/A` in seconds, for a room of
/// `volume` m³ with total absorption `absorption` m² (sabins).
///
/// A 10 × 8 × 4 m classroom (320 m³) with 40.6 sabins rings for
/// 0.161 × 320 / 40.6 ≈ 1.27 s.
pub fn sabine_rt60(volume: f64, absorption: f64) -> Result<f64, AudioError> {
    let v = positive(volume, "room volume")?;
    let a = within(absorption, 0.0, f64::MAX, "absorption")?;
    if a == 0.0 {
        return Err(AudioError::NoAbsorption);
    }
    Ok(SABINE * v / a)
}

/// Eyring's reverberation time `T60 = 0.161·V / (−S·ln(1 − ᾱ))` in seconds,
/// for a room of `volume` m³, total surface `surface` m² and mean absorption
/// coefficient `mean_alpha`. A room with ᾱ = 1 (open windows everywhere)
/// does not ring at all: 0 s.
pub fn eyring_rt60(volume: f64, surface: f64, mean_alpha: f64) -> Result<f64, AudioError> {
    let v = positive(volume, "room volume")?;
    let s = positive(surface, "surface area")?;
    let a = within(mean_alpha, 0.0, 1.0, "mean absorption")?;
    if a == 0.0 {
        return Err(AudioError::NoAbsorption);
    }
    if a == 1.0 {
        return Ok(0.0);
    }
    Ok(SABINE * v / (-s * ln(1.0 - a)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The textbook classroom: 10 × 8 × 4 m (320 m³) with a 80 m² ceiling at
    /// α 0.30, an 80 m² floor at 0.10, 140 m² of walls at 0.05 and a 4 m²
    /// door at 0.40. Its absorption adds up to 24 + 8 + 7 + 1.6 = 40.6 sabins.
    fn classroom() -> Room {
        Room::new(
            320.0,
            alloc::vec![
                Surface::uniform(80.0, 0.30).unwrap(),
                Surface::uniform(80.0, 0.10).unwrap(),
                Surface::uniform(140.0, 0.05).unwrap(),
                Surface::uniform(4.0, 0.40).unwrap(),
            ],
        )
        .unwrap()
    }

    /// Sabine's formula on the 10 × 8 × 4 m classroom: T60 = 0.161 × 320 /
    /// 40.6 = 1.269 s. This is the plan's required acceptance value (±1%),
    /// worked by hand so a learner can check every digit.
    #[test]
    fn sabine_rt60_example_room() {
        let room = classroom();
        assert!((room.absorption()[2] - 40.6).abs() < 1e-9);
        let t = room.rt60_sabine().unwrap()[2];
        assert!((t - 1.27).abs() / 1.27 < 0.01, "T60 {t}");
        assert!((t - 0.161 * 320.0 / 40.6).abs() < 1e-12);
    }

    /// Eyring's formula on the same classroom: S = 304 m², ᾱ = 40.6/304 =
    /// 0.1336, −ln(1 − ᾱ) = 0.1434, so T60 = 51.52 / (304 × 0.1434) = 1.182 s.
    /// Eyring is always a little shorter than Sabine, because Sabine assumes
    /// each bounce loses less than it really does.
    #[test]
    fn eyring_is_a_little_shorter_than_sabine() {
        let room = classroom();
        let e = room.rt60_eyring().unwrap()[2];
        assert!((e - 1.1822).abs() < 1e-3, "Eyring {e}");
        assert!(e < room.rt60_sabine().unwrap()[2]);
    }

    /// When the walls absorb almost nothing, `−ln(1 − ᾱ) ≈ ᾱ`, so Eyring and
    /// Sabine agree. Here ᾱ = 0.01 and the two differ by only half a percent.
    #[test]
    fn eyring_matches_sabine_in_a_live_room() {
        let s = sabine_rt60(100.0, 1.0).unwrap();
        let e = eyring_rt60(100.0, 100.0, 0.01).unwrap();
        assert!((s - e).abs() / s < 0.006, "Sabine {s}, Eyring {e}");
    }

    /// A room with every surface fully absorbing (all windows open) has no
    /// echoes at all. Eyring gets this right, 0 s; Sabine would still give
    /// 0.161·V/S, which is why Eyring is preferred for very dead rooms.
    #[test]
    fn eyring_gives_zero_for_total_absorption() {
        assert_eq!(eyring_rt60(100.0, 130.0, 1.0).unwrap(), 0.0);
        assert!(sabine_rt60(100.0, 130.0).unwrap() > 0.0);
    }

    /// A room that absorbs nothing would ring for ever, so its T60 is
    /// undefined. Both formulas refuse rather than return infinity.
    #[test]
    fn a_room_that_absorbs_nothing_is_refused() {
        assert_eq!(sabine_rt60(100.0, 0.0), Err(AudioError::NoAbsorption));
        assert_eq!(
            eyring_rt60(100.0, 130.0, 0.0),
            Err(AudioError::NoAbsorption)
        );
    }

    /// Volumes, areas and coefficients must be physical: a negative volume,
    /// a NaN area or an α above 1 (a wall cannot absorb more than arrives) are
    /// all refused with the parameter named.
    #[test]
    fn unphysical_inputs_are_refused() {
        assert_eq!(
            sabine_rt60(-1.0, 10.0),
            Err(AudioError::InvalidParameter("room volume"))
        );
        assert!(Surface::uniform(f64::NAN, 0.1).is_err());
        assert_eq!(
            Surface::uniform(10.0, 1.5),
            Err(AudioError::InvalidParameter("absorption coefficient"))
        );
        assert!(Room::new(0.0, Vec::new()).is_err());
    }

    /// Doubling a room's size in every direction makes the volume 8× and
    /// the surface 4×, so Sabine's T60 doubles: bigger rooms ring longer.
    #[test]
    fn a_bigger_room_rings_longer() {
        let small = Room::shoebox(5.0, 4.0, 3.0, "brick", "brick", "brick").unwrap();
        let big = Room::shoebox(10.0, 8.0, 6.0, "brick", "brick", "brick").unwrap();
        let ratio = big.rt60_sabine().unwrap()[2] / small.rt60_sabine().unwrap()[2];
        assert!((ratio - 2.0).abs() < 1e-9, "ratio {ratio}");
    }

    /// A shoebox room has a floor and a ceiling of L·W each and four walls of
    /// 2(L + W)·H. For 10 × 8 × 4 m that is 80 + 80 + 144 = 304 m².
    #[test]
    fn shoebox_adds_up_its_surfaces() {
        let room = Room::shoebox(10.0, 8.0, 4.0, "oak", "brick", "lime-plaster").unwrap();
        assert_eq!(room.volume(), 320.0);
        assert_eq!(room.surfaces().len(), 3);
        assert!((room.surface_area() - 304.0).abs() < 1e-9);
    }

    /// Swapping a slate floor for wool carpet soaks up far more sound, so the
    /// same hall rings for a shorter time. The numbers come from the shared
    /// material catalog, so what the room looks like is what it sounds like.
    #[test]
    fn carpet_makes_a_room_drier() {
        let stone = Room::shoebox(10.0, 8.0, 5.0, "slate", "brick", "oak").unwrap();
        let carpet = Room::shoebox(10.0, 8.0, 5.0, "wool-carpet", "brick", "oak").unwrap();
        assert!(carpet.rt60_sabine().unwrap()[2] < stone.rt60_sabine().unwrap()[2]);
    }

    /// Adding a 20 m² patch with α = 1 (an open window) adds exactly 20
    /// sabins at every band.
    #[test]
    fn with_adds_a_patch_of_absorption() {
        let before = classroom().absorption();
        let after = classroom()
            .with(Surface::uniform(20.0, 1.0).unwrap())
            .absorption();
        for (b, a) in before.iter().zip(after) {
            assert!((a - b - 20.0).abs() < 1e-9);
        }
    }

    /// The room constant R = S·ᾱ/(1 − ᾱ). For the classroom: 304 × 0.13355 /
    /// 0.86645 = 46.86 m². A fully absorbing room has R = ∞: no reverberant
    /// sound at all.
    #[test]
    fn room_constant_of_the_classroom() {
        let r = classroom().room_constant()[2];
        assert!((r - 40.6 / (1.0 - 40.6 / 304.0)).abs() < 1e-9, "R {r}");
        let open = Room::new(10.0, alloc::vec![Surface::uniform(30.0, 1.0).unwrap()]).unwrap();
        assert!(open.room_constant()[0].is_infinite());
    }

    /// The mean absorption ᾱ = A/S is the classroom's 40.6 sabins spread over
    /// its 304 m² of surface: 0.1336, so on average a bounce loses about an
    /// eighth of the sound. A room with no surfaces has ᾱ = 0, not NaN.
    #[test]
    fn mean_absorption_spreads_sabins_over_the_surface() {
        let a = classroom().mean_absorption()[2];
        assert!((a - 40.6 / 304.0).abs() < 1e-12, "ᾱ {a}");
        assert_eq!(
            Room::new(10.0, Vec::new()).unwrap().mean_absorption(),
            [0.0; 6]
        );
    }

    /// An unknown material id is refused instead of quietly using zero.
    #[test]
    fn unknown_material_is_refused() {
        assert!(matches!(
            Surface::of("unobtainium", 1.0),
            Err(AudioError::Material(_))
        ));
    }
}
