//! Determinism probe, snapshot-replay verification, and state fingerprinting
//! for `simbiguity-moisture-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_math::Vec2;
use simbiguity_moisture::{Sheet, SheetMaterial};

const DT: Seconds = Seconds(2.0);

fn build_sim(scenario: u32, seed: u32) -> Option<Sheet> {
    let sorptivity = if scenario == 0 { 0.1e-3 } else { 0.2e-3 };
    let mat = SheetMaterial::porous(0.40, sorptivity, 0.35, 1.0e-3).ok()?;
    let mut sheet = Sheet::new(12, 12, 2.0e-3, mat).ok()?;
    let offset = 0.0002 * f64::from(seed % 5);
    sheet
        .drip_solute(Vec2::new(0.012 + offset, 0.012), 2.5e-9, 1.0, 4.0e-3)
        .ok()?;
    Some(sheet)
}

pub(crate) fn mix_sheet(fp: &mut Fingerprint, sheet: &Sheet) {
    fp.f64(sheet.time_s())
        .f64s(sheet.moisture_grid())
        .f64s(sheet.surface_water_grid())
        .f64s(sheet.mobile_solute_grid())
        .f64s(sheet.surface_solute_grid())
        .f64s(sheet.stain_grid());
}

fn fingerprint_sim(sheet: &Sheet) -> u64 {
    let mut fp = Fingerprint::new();
    mix_sheet(&mut fp, sheet);
    fp.finish()
}

pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    replay_check(&mut sim, DT, k, fingerprint_sim).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use crate::{MoistureView, SceneKind};
    use simbiguity_core::Fingerprint;

    fn hash_first_frame(view: &mut MoistureView) -> (usize, u64, usize, u64, u64) {
        let state_fp = view.fingerprint();
        let mut tex_fp = Fingerprint::new();
        let mut tex_bytes = 0usize;
        tex_fp.usize(view.scene.textures.len());
        for tex in &view.scene.textures {
            tex_fp
                .u32(tex.width)
                .u32(tex.height)
                .u8(u8::from(tex.srgb))
                .usize(tex.pixels.len())
                .bytes(&tex.pixels);
            tex_bytes += tex.pixels.len();
        }
        let words = view.encode(1440, 900);
        let mut cmd_fp = Fingerprint::new();
        cmd_fp.usize(words.len());
        for &w in words {
            cmd_fp.u32(w);
        }
        (
            words.len(),
            cmd_fp.finish(),
            tex_bytes,
            tex_fp.finish(),
            state_fp,
        )
    }

    /// Native probe and snapshot-replay outputs match the committed golden
    /// fingerprints in `determinism.toml`.
    #[test]
    fn determinism_golden_matches() {
        simbiguity_core::determinism::check_golden(
            include_str!("../determinism.toml"),
            super::probe,
            super::replay,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }

    /// Target acceptance test `moisture_first_frame_matches_golden`: verifies
    /// across all four scenes (paper, cloth, glass, plaster) that the first
    /// encoded command buffer, baked RGBA texture bytes, and `MoistureView::fingerprint`
    /// match the pre-change golden values with 0 differing words or bytes.
    #[test]
    fn moisture_first_frame_matches_golden() {
        let golden: [(SceneKind, usize, u64, usize, u64, u64); 4] = [
            (
                SceneKind::Paper,
                8_382,
                9_760_719_956_648_648_575,
                10_952,
                15_930_103_219_032_659_278,
                2_997_238_556_515_964_891,
            ),
            (
                SceneKind::Cloth,
                8_382,
                9_760_719_956_648_648_575,
                10_952,
                11_837_405_414_512_843_943,
                12_777_443_771_849_995_181,
            ),
            (
                SceneKind::Glass,
                8_382,
                5_682_413_769_819_768_503,
                10_952,
                17_057_564_619_598_321_126,
                8_727_321_466_457_263_348,
            ),
            (
                SceneKind::Plaster,
                8_730,
                2_313_988_495_307_037_108,
                21_904,
                9_180_937_242_361_675_393,
                10_845_435_504_270_980_272,
            ),
        ];

        for &(kind, exp_words, exp_cmd_fp, exp_tex_bytes, exp_tex_fp, exp_state_fp) in &golden {
            let mut a = MoistureView::new(kind).expect("scene a builds");
            let mut b = MoistureView::new(kind).expect("scene b builds");

            let differing_bytes: usize = a
                .scene
                .textures
                .iter()
                .zip(b.scene.textures.iter())
                .map(|(ta, tb)| {
                    ta.pixels
                        .iter()
                        .zip(tb.pixels.iter())
                        .filter(|(x, y)| x != y)
                        .count()
                        + ta.pixels.len().abs_diff(tb.pixels.len())
                })
                .sum();
            assert_eq!(
                differing_bytes,
                0,
                "{}: texture bytes non-deterministic",
                kind.slug()
            );

            let words_a = a.encode(1440, 900).to_vec();
            let words_b = b.encode(1440, 900).to_vec();
            let differing_words = words_a
                .iter()
                .zip(words_b.iter())
                .filter(|(x, y)| x != y)
                .count()
                + words_a.len().abs_diff(words_b.len());
            assert_eq!(
                differing_words,
                0,
                "{}: command words non-deterministic",
                kind.slug()
            );

            let mut fresh = MoistureView::new(kind).expect("fresh scene builds");
            let got = hash_first_frame(&mut fresh);
            assert_eq!(
                got.0,
                exp_words,
                "{}: first-frame word count changed",
                kind.slug()
            );
            assert_eq!(
                got.1,
                exp_cmd_fp,
                "{}: first-frame command words changed",
                kind.slug()
            );
            assert_eq!(
                got.2,
                exp_tex_bytes,
                "{}: texture byte length changed",
                kind.slug()
            );
            assert_eq!(
                got.3,
                exp_tex_fp,
                "{}: baked texture bytes changed",
                kind.slug()
            );
            assert_eq!(
                got.4,
                exp_state_fp,
                "{}: MoistureView::fingerprint changed",
                kind.slug()
            );
        }
    }
}
