//! # Audio quickstart: Sabine and Eyring classroom reverberation time
//!
//! Builds the textbook `10 × 8 × 4 m` classroom (`V = 320 m³`, `S = 304 m²`)
//! with an `80 m²` ceiling (`α = 0.30`), `80 m²` floor (`α = 0.10`), `140 m²`
//! walls (`α = 0.05`), and `4 m²` door (`α = 0.40`):
//!
//! - total absorption: `A = 24 + 8 + 7 + 1.6 = 40.6 sabins`
//! - Sabine reverberation time: `T60 = 0.161 · V / A = 1.269 s`
//! - Eyring reverberation time: `T60 = 0.161 · V / (−S · ln(1 − ᾱ)) = 1.182 s`
//!
//! Reuses the worked-example classroom from `acoustics::tests`
//! (`sabine_rt60_example_room` and `eyring_is_a_little_shorter_than_sabine`).
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-audio --example audio_quickstart
//! ```

use simbiguity_audio::{AudioError, Room, Surface};

struct Quickstart {
    total_absorption_sabins: f64,
    sabine_t60_s: f64,
    eyring_t60_s: f64,
}

fn run() -> Result<Quickstart, AudioError> {
    let room = Room::new(
        320.0,
        vec![
            Surface::uniform(80.0, 0.30)?,
            Surface::uniform(80.0, 0.10)?,
            Surface::uniform(140.0, 0.05)?,
            Surface::uniform(4.0, 0.40)?,
        ],
    )?;

    Ok(Quickstart {
        total_absorption_sabins: room.absorption()[2],
        sabine_t60_s: room.rt60_sabine()?[2],
        eyring_t60_s: room.rt60_eyring()?[2],
    })
}

fn main() -> Result<(), AudioError> {
    let q = run()?;
    println!("Textbook classroom: 10 x 8 x 4 m (V = 320 m^3, S = 304 m^2)");
    println!(
        "  total absorption: {:.2} sabins (textbook 40.60 sabins)",
        q.total_absorption_sabins
    );
    println!(
        "  Sabine T60:       {:.3} s     (textbook 0.161 * 320 / 40.6 = 1.269 s)",
        q.sabine_t60_s
    );
    println!(
        "  Eyring T60:       {:.3} s     (textbook 1.182 s, shorter than Sabine)",
        q.eyring_t60_s
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 320 m^3 classroom has 40.6 sabins of absorption, giving a Sabine
    /// reverberation time of 1.269 s and a slightly shorter Eyring time of
    /// 1.182 s.
    #[test]
    fn classroom_sabine_and_eyring_rt60() {
        let q = run().expect("classroom room surfaces are valid");
        assert!(
            (q.total_absorption_sabins - 40.6).abs() < 1e-9,
            "absorption = {}",
            q.total_absorption_sabins
        );
        assert!(
            (q.sabine_t60_s - 0.161 * 320.0 / 40.6).abs() < 1e-12,
            "Sabine T60 = {}",
            q.sabine_t60_s
        );
        assert!(
            (q.eyring_t60_s - 1.1822).abs() < 1e-3,
            "Eyring T60 = {}",
            q.eyring_t60_s
        );
        assert!(q.eyring_t60_s < q.sabine_t60_s);
    }
}
