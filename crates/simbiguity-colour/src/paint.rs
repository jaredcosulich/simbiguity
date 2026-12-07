//! Paint: why blue and yellow make a *dull* green. The Kubelka–Munk model.
//!
//! Mixing lights adds them: red light plus green light is yellow. Mixing
//! paints does something else. Each pigment grain **absorbs** some
//! wavelengths and **scatters** the rest, and light bounces around many
//! grains before it leaves the paint. Kubelka and Munk (1931) treated a
//! paint layer as two streams of light, one going in and one coming out,
//! losing light to absorption `K` and turning round by scattering `S` at
//! each wavelength. For a layer too thick to see through, the light that
//! comes back depends only on the ratio `K/S`:
//!
//! ```text
//! K/S = (1 − R)² / 2R            R∞ = 1 + K/S − √((K/S)² + 2·K/S)
//! ```
//!
//! ([`k_over_s`], [`r_infinity`]). In a mixture, the grains' absorptions
//! add and their scatterings add, each in proportion to how much of the
//! pigment there is (the *two-constant* model):
//!
//! ```text
//! K_mix = Σ cᵢ·Kᵢ        S_mix = Σ cᵢ·Sᵢ
//! ```
//!
//! Blue absorbs red and yellow; yellow absorbs blue and violet. In the
//! mixture each wavelength is absorbed by *whichever* pigment absorbs it,
//! so only the narrow green band both let through comes back, and it
//! comes back dimmer than either paint: a dull green. Absorption adds
//! grain by grain, so even a little of a strongly absorbing pigment
//! darkens a white: its **tinting strength**.
//!
//! Here each pigment's `K/S` comes from its measured reflectance
//! ([`crate::pigments`]) and its `S` from an estimated scattering
//! strength, so `K = (K/S) · S`. A thinner layer lets the ground show
//! through ([`Paint::layer_over`]); fading bleaches the absorption
//! ([`Paint::faded`]); darkening moves a paint toward another
//! ([`Paint::aged_toward`]). [`match_mix`] solves the restorer's problem:
//! how much of each pigment matches a colour under a given light.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;

use crate::difference::{delta_e_2000, lab_under, Lab};
use crate::error::{fraction, positive, ColourError};
use crate::pigments::Pigment;
use crate::spectrum::{Spectrum, SAMPLES};

/// Reflectances are kept inside `[R_MIN, 1]` so `K/S` stays finite for a
/// measured black.
const R_MIN: f64 = 1e-4;

/// The Kubelka–Munk ratio `K/S = (1 − R)² / 2R` of a layer too thick to
/// see through with reflectance `r`. A perfect white (`R = 1`) has
/// `K/S = 0`; a reflectance of one half has `K/S = 0.25`.
pub fn k_over_s(r: f64) -> f64 {
    let r = if r.is_nan() {
        R_MIN
    } else {
        r.clamp(R_MIN, 1.0)
    };
    (1.0 - r) * (1.0 - r) / (2.0 * r)
}

/// The reflectance of a layer too thick to see through, from its `K/S`:
/// `R∞ = 1 + K/S − √((K/S)² + 2·K/S)`. The inverse of [`k_over_s`].
pub fn r_infinity(ks: f64) -> f64 {
    let q = if ks.is_nan() { 0.0 } else { ks.max(0.0) };
    1.0 + q - float::sqrt(q * q + 2.0 * q)
}

/// A paint as the two Kubelka–Munk spectra: how strongly it absorbs (`K`)
/// and scatters (`S`) light at each wavelength, per unit thickness.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paint {
    /// Absorption coefficient `K` at each wavelength.
    pub absorption: Spectrum,
    /// Scattering coefficient `S` at each wavelength.
    pub scattering: Spectrum,
}

impl Paint {
    /// The pure pigment in its binder: `S` its scattering strength at
    /// every wavelength, and `K = (K/S) · S` from its measured reflectance.
    pub fn from_pigment(pigment: &Pigment) -> Paint {
        let s = pigment.scattering;
        Paint {
            absorption: Spectrum::from_fn(|nm| k_over_s(pigment.reflectance.at(nm)) * s),
            scattering: Spectrum::constant(s),
        }
    }

    /// A mixture of pigments in proportion to their `weights` (any
    /// positive amounts: they are divided by their total). Absorptions and
    /// scatterings add in proportion. Fails if a weight is negative or not
    /// finite, or if nothing is in the mix.
    pub fn mix(parts: &[(&Pigment, f64)]) -> Result<Paint, ColourError> {
        let mut total = 0.0;
        for &(_, w) in parts {
            if !(w.is_finite() && w >= 0.0) {
                return Err(ColourError::InvalidParameter("pigment weight"));
            }
            total += w;
        }
        positive(total, "total pigment weight")?;
        let mut k = [0.0; SAMPLES];
        let mut s = [0.0; SAMPLES];
        for &(pigment, w) in parts {
            let paint = Paint::from_pigment(pigment);
            let c = w / total;
            for i in 0..SAMPLES {
                k[i] += c * paint.absorption.values[i];
                s[i] += c * paint.scattering.values[i];
            }
        }
        Ok(Paint {
            absorption: Spectrum::new(k),
            scattering: Spectrum::new(s),
        })
    }

    /// The reflectance of a layer thick enough to hide whatever is under
    /// it: [`r_infinity`] of `K/S` at each wavelength.
    pub fn reflectance(&self) -> Spectrum {
        let mut r = [0.0; SAMPLES];
        for (i, v) in r.iter_mut().enumerate() {
            let s = self.scattering.values[i];
            let k = self.absorption.values[i];
            *v = if s > 0.0 {
                r_infinity(k / s)
            } else if k > 0.0 {
                0.0
            } else {
                1.0
            };
        }
        Spectrum::new(r)
    }

    /// The reflectance of a layer `thickness` thick (in the units `K` and
    /// `S` are per: lead white has `S = 1`, so `thickness = 1` is a layer
    /// that scatters as much as a unit of lead white) painted over a ground
    /// of reflectance `ground`. Kubelka's formula (1948):
    ///
    /// ```text
    /// a = 1 + K/S,  b = √(a² − 1)
    /// R = (1 − R_g·(a − b·coth(b·S·X))) / (a − R_g + b·coth(b·S·X))
    /// ```
    ///
    /// A thin layer shows the ground; a thick one tends to
    /// [`Paint::reflectance`]. A glaze that does not scatter at all just
    /// filters: `R = R_g·e^(−2KX)`. Fails for a negative or non-finite
    /// thickness.
    pub fn layer_over(&self, thickness: f64, ground: &Spectrum) -> Result<Spectrum, ColourError> {
        if !(thickness.is_finite() && thickness >= 0.0) {
            return Err(ColourError::InvalidParameter("layer thickness"));
        }
        let mut r = [0.0; SAMPLES];
        for (i, v) in r.iter_mut().enumerate() {
            let k = self.absorption.values[i];
            let s = self.scattering.values[i];
            let rg = ground.values[i];
            *v = layer(k, s, thickness, rg);
        }
        Ok(Spectrum::new(r))
    }

    /// The paint after its colourant has bleached by `amount` (`0` as
    /// painted, `1` gone): its absorption shrinks to `1 − amount` of what
    /// it was while its scattering stays. This is how red lakes fade
    /// toward the colour of their white base. The reaction-rates engine
    /// supplies how much fades in a given light dose. Fails if `amount` is
    /// not in `0..=1`.
    pub fn faded(&self, amount: f64) -> Result<Paint, ColourError> {
        let amount = fraction(amount, "fading amount")?;
        Ok(Paint {
            absorption: self.absorption.scaled(1.0 - amount),
            scattering: self.scattering,
        })
    }

    /// The paint after `amount` (`0..=1`) of it has turned into `product`:
    /// absorption and scattering move in a straight line toward the
    /// product's. Vermilion that darkens in light (to black mercury
    /// sulfide) is `vermilion.aged_toward(amount, &black)`.
    pub fn aged_toward(&self, amount: f64, product: &Paint) -> Result<Paint, ColourError> {
        let t = fraction(amount, "ageing amount")?;
        let lerp = |a: &Spectrum, b: &Spectrum| {
            let mut v = a.values;
            for (x, y) in v.iter_mut().zip(b.values) {
                *x = *x * (1.0 - t) + y * t;
            }
            Spectrum::new(v)
        };
        Ok(Paint {
            absorption: lerp(&self.absorption, &product.absorption),
            scattering: lerp(&self.scattering, &product.scattering),
        })
    }
}

/// Kubelka's finite-layer reflectance at one wavelength.
fn layer(k: f64, s: f64, x: f64, rg: f64) -> f64 {
    if s <= 0.0 {
        // A pure filter: light goes down and back up through the layer.
        return rg * float::exp(-2.0 * k * x);
    }
    let sx = s * x;
    if k <= 1e-12 {
        // No absorption (a = 1, b = 0): the limit of the general formula.
        return (sx * (1.0 - rg) + rg) / (1.0 + sx * (1.0 - rg));
    }
    let a = 1.0 + k / s;
    let b = float::sqrt(a * a - 1.0);
    let t = b * sx;
    // coth(t) = (1 + e^(−2t)) / (1 − e^(−2t)), stable for large t.
    let e = float::exp(-2.0 * t);
    if 1.0 - e <= 0.0 {
        return rg;
    }
    let coth = (1.0 + e) / (1.0 - e);
    (1.0 - rg * (a - b * coth)) / (a - rg + b * coth)
}

/// The proportions of `pigments` whose thick layer looks the same as a
/// surface of reflectance `target` under `light` (ΔE₀₀ below 0.5).
///
/// This is colour matching as a restorer or a paint shop does it, solved
/// by the Gauss–Newton method on the logarithms of the weights (so they
/// stay positive). Three numbers must match (L*, a*, b*) and one weight
/// is fixed to set the scale, so use **four** pigments for an exact match
/// in general.
///
/// The returned weights sum to 1, in the order of `pigments`. Because the
/// match is made under one light, the two surfaces may not match under
/// another: that is metamerism. Fails with [`ColourError::NoMatch`] (the
/// closest ΔE₀₀ found) when the pigments cannot reach the colour.
pub fn match_mix(
    target: &Spectrum,
    light: &Spectrum,
    pigments: &[&Pigment],
) -> Result<Vec<f64>, ColourError> {
    if pigments.len() < 2 {
        return Err(ColourError::InvalidParameter("need at least two pigments"));
    }
    let goal = lab_under(target, light)?;
    let n = pigments.len() - 1;
    let lab_of = |u: &[f64]| -> Result<Lab, ColourError> {
        let mut parts: Vec<(&Pigment, f64)> = vec![(pigments[0], 1.0)];
        for (p, x) in pigments[1..].iter().zip(u) {
            parts.push((p, float::exp(*x)));
        }
        lab_under(&Paint::mix(&parts)?.reflectance(), light)
    };
    let residual = |lab: Lab| [lab.l - goal.l, lab.a - goal.a, lab.b - goal.b];
    let norm2 = |r: [f64; 3]| r[0] * r[0] + r[1] * r[1] + r[2] * r[2];

    let mut u = vec![0.0; n];
    let mut r = residual(lab_of(&u)?);
    for _ in 0..60 {
        if norm2(r) < 1e-12 {
            break;
        }
        // Jacobian by forward differences: column j is d(residual)/d(u_j).
        let h = 1e-5;
        let mut jac = vec![[0.0; 3]; n];
        for j in 0..n {
            let mut v = u.clone();
            v[j] += h;
            let rj = residual(lab_of(&v)?);
            for k in 0..3 {
                jac[j][k] = (rj[k] - r[k]) / h;
            }
        }
        // Normal equations (JᵀJ + λI) du = −Jᵀr, with a tiny damping λ.
        let mut m = vec![vec![0.0; n + 1]; n];
        for a in 0..n {
            for b in 0..n {
                m[a][b] = (0..3).map(|k| jac[a][k] * jac[b][k]).sum::<f64>();
            }
            m[a][a] += 1e-6;
            m[a][n] = -(0..3).map(|k| jac[a][k] * r[k]).sum::<f64>();
        }
        let Some(du) = solve(m) else { break };
        // Halve the step until the miss shrinks.
        let mut step = 1.0;
        let mut improved = false;
        while step > 1e-3 {
            let v: Vec<f64> = u
                .iter()
                .zip(&du)
                .map(|(x, d)| (x + step * d).clamp(-12.0, 12.0))
                .collect();
            let rv = residual(lab_of(&v)?);
            if norm2(rv) < norm2(r) {
                u = v;
                r = rv;
                improved = true;
                break;
            }
            step /= 2.0;
        }
        if !improved {
            break;
        }
    }
    let got = lab_of(&u)?;
    let de = delta_e_2000(got, goal);
    if de > 0.5 {
        return Err(ColourError::NoMatch(de));
    }
    let mut weights = vec![1.0];
    weights.extend(u.iter().map(|x| float::exp(*x)));
    let total: f64 = weights.iter().sum();
    Ok(weights.into_iter().map(|w| w / total).collect())
}

/// Solves the square system in augmented matrix `m` (`n` rows of `n + 1`)
/// by Gaussian elimination with partial pivoting; `None` if singular.
fn solve(mut m: Vec<Vec<f64>>) -> Option<Vec<f64>> {
    let n = m.len();
    for c in 0..n {
        let mut p = c;
        for q in c + 1..n {
            if float::abs(m[q][c]) > float::abs(m[p][c]) {
                p = q;
            }
        }
        m.swap(c, p);
        let pivot = m[c][c];
        if float::abs(pivot) < 1e-15 {
            return None;
        }
        let pivot_row = m[c].clone();
        for (q, row) in m.iter_mut().enumerate() {
            if q != c {
                let f = row[c] / pivot;
                for (x, p) in row.iter_mut().zip(&pivot_row).skip(c) {
                    *x -= f * p;
                }
            }
        }
    }
    Some((0..n).map(|a| m[a][n] / m[a][a]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::difference::delta_e_2000;
    use crate::pigments::pigment_by_id;

    fn p(id: &str) -> &'static Pigment {
        pigment_by_id(id).unwrap()
    }

    /// The textbook number: a thick layer reflecting half the light has
    /// K/S = (1 − 0.5)² / (2 × 0.5) = 0.25 (to 1e-12).
    #[test]
    fn kubelka_munk_k_over_s_at_half_reflectance() {
        assert!((k_over_s(0.5) - 0.25).abs() < 1e-12);
    }

    /// `r_infinity` undoes `k_over_s` for any reflectance from nearly
    /// black to white, and a perfect white has K/S = 0.
    #[test]
    fn r_infinity_inverts_k_over_s() {
        for r in [0.01, 0.1, 0.5, 0.9, 1.0] {
            assert!((r_infinity(k_over_s(r)) - r).abs() < 1e-12, "{r}");
        }
        assert_eq!(k_over_s(1.0), 0.0);
        assert!(k_over_s(0.0).is_finite());
    }

    /// A thick layer of the pure pigment gives back exactly the
    /// reflectance it was measured with.
    #[test]
    fn a_pure_paint_reproduces_its_measurement() {
        let v = p("vermilion");
        let r = Paint::mix(&[(v, 1.0)]).unwrap().reflectance();
        for i in 0..SAMPLES {
            assert!((r.values[i] - v.reflectance.values[i]).abs() < 1e-9);
        }
    }

    /// Blue plus yellow paint gives green, and a dull one. Ultramarine
    /// tints strongly, so the green appears with about nine parts of
    /// lead-tin yellow to one of blue: there a* is below −5 (green), and
    /// the mix's chroma is lower than either paint's own. Each pigment
    /// absorbs what the other reflects, so only a weakened green band
    /// survives: subtractive, not additive, mixing.
    #[test]
    fn blue_and_yellow_make_a_dull_green() {
        let blue = p("ultramarine");
        let yellow = p("lead_tin_yellow");
        let d65 = Spectrum::d65();
        let mix = Paint::mix(&[(blue, 1.0), (yellow, 9.0)])
            .unwrap()
            .reflectance();
        let lab = lab_under(&mix, &d65).unwrap();
        assert!(lab.a < -5.0, "green means negative a*: {lab:?}");
        let blue_c = lab_under(&blue.reflectance, &d65).unwrap().chroma();
        let yellow_c = lab_under(&yellow.reflectance, &d65).unwrap().chroma();
        assert!(lab.chroma() < blue_c && lab.chroma() < yellow_c, "{lab:?}");
    }

    /// Tinting: stirring Prussian blue into lead white deepens the tint
    /// step by step. 5 %, 10 % and 20 % blue give lightness L* that falls
    /// each time, and even 5 % pulls the white well down (more than 10 L*
    /// below the white itself), because absorption adds grain by grain.
    #[test]
    fn more_blue_makes_a_deeper_tint() {
        let white = p("lead_white");
        let d65 = Spectrum::d65();
        let tint = |blue: f64| {
            let r = Paint::mix(&[(white, 1.0 - blue), (p("prussian_blue"), blue)])
                .unwrap()
                .reflectance();
            lab_under(&r, &d65).unwrap().l
        };
        let (w, t5, t10, t20) = (tint(0.0), tint(0.05), tint(0.1), tint(0.2));
        assert!(t5 + 10.0 < w, "white {w}, 5 % {t5}");
        assert!(t10 < t5 && t20 < t10, "{t5} {t10} {t20}");
    }

    /// A thin layer shows the ground and a thick one hides it: vermilion
    /// over a black ground climbs toward its thick-layer reflectance as the
    /// layer thickens, and a layer of zero thickness *is* the ground.
    #[test]
    fn layers_hide_the_ground_as_they_thicken() {
        let paint = Paint::from_pigment(p("vermilion"));
        let black = Spectrum::constant(0.02);
        let thick = paint.reflectance().at(650.0);
        let mut last = 0.0;
        for x in [0.0, 0.5, 2.0, 10.0, 100.0] {
            let r = paint.layer_over(x, &black).unwrap().at(650.0);
            assert!(r >= last - 1e-12, "{x}: {r}");
            last = r;
        }
        assert!((paint.layer_over(0.0, &black).unwrap().at(650.0) - 0.02).abs() < 1e-12);
        assert!((last - thick).abs() < 1e-3, "{last} vs {thick}");
        assert!(paint.layer_over(-1.0, &black).is_err());
    }

    /// A glaze that only absorbs, with no scattering, is a filter: a layer
    /// with K = 0.5 and thickness 1 passes e^(−2 × 0.5) = 36.8 % of the
    /// ground's light (the light crosses it twice).
    #[test]
    fn a_non_scattering_glaze_filters_the_ground() {
        let glaze = Paint {
            absorption: Spectrum::constant(0.5),
            scattering: Spectrum::constant(0.0),
        };
        let r = glaze.layer_over(1.0, &Spectrum::constant(1.0)).unwrap();
        assert!((r.values[0] - float::exp(-1.0)).abs() < 1e-12);
    }

    /// A vermilion swatch darkened by a fading fraction: as it turns
    /// toward black (the darkening vermilion is known for), it loses
    /// lightness steadily, and half-darkened it is clearly different
    /// from new (ΔE₀₀ > 10).
    #[test]
    fn vermilion_darkens_toward_black() {
        let new = Paint::from_pigment(p("vermilion"));
        let black = Paint::from_pigment(p("bone_black"));
        let d65 = Spectrum::d65();
        let lab = |amount: f64| {
            let aged = new.aged_toward(amount, &black).unwrap();
            lab_under(&aged.reflectance(), &d65).unwrap()
        };
        let mut last = f64::INFINITY;
        for amount in [0.0, 0.1, 0.25, 0.5, 1.0] {
            let l = lab(amount).l;
            assert!(l < last, "{amount}: {l}");
            last = l;
        }
        assert!(delta_e_2000(lab(0.0), lab(0.5)) > 10.0);
        assert!(new.aged_toward(1.5, &black).is_err());
    }

    /// A red lake fading in light bleaches toward its white base: fully
    /// faded it reflects at least as much as new at every wavelength, and
    /// fading by 0 changes nothing.
    #[test]
    fn faded_lake_gets_lighter() {
        let lake = Paint::from_pigment(p("carmine_lake"));
        assert_eq!(lake.faded(0.0).unwrap(), lake);
        let gone = lake.faded(1.0).unwrap().reflectance();
        let new = lake.reflectance();
        for i in 0..SAMPLES {
            assert!(gone.values[i] >= new.values[i]);
        }
        assert!(lake.faded(-0.1).is_err());
    }

    /// Mixing refuses negative or NaN weights and an empty mix.
    #[test]
    fn mix_refuses_nonsense_weights() {
        let v = p("vermilion");
        assert!(Paint::mix(&[(v, -1.0)]).is_err());
        assert!(Paint::mix(&[(v, f64::NAN)]).is_err());
        assert!(Paint::mix(&[(v, 0.0)]).is_err());
        assert!(Paint::mix(&[]).is_err());
    }

    /// The matcher finds a recipe it already knows: a 1 : 2 : 1 mix of
    /// ultramarine, lead-tin yellow and lead white is recovered (to 0.01)
    /// from its colour under daylight.
    #[test]
    fn match_mix_recovers_a_known_recipe() {
        let pigs = [p("ultramarine"), p("lead_tin_yellow"), p("lead_white")];
        let target = Paint::mix(&[(pigs[0], 1.0), (pigs[1], 2.0), (pigs[2], 1.0)])
            .unwrap()
            .reflectance();
        let w = match_mix(&target, &Spectrum::d65(), &pigs).unwrap();
        for (got, want) in w.iter().zip([0.25, 0.5, 0.25]) {
            assert!((got - want).abs() < 0.01, "{w:?}");
        }
    }

    /// Asking black and white to match a vivid red cannot work: the
    /// matcher says how close it got instead of returning a wrong recipe.
    #[test]
    fn match_mix_reports_an_impossible_colour() {
        let target = p("vermilion").reflectance;
        let got = match_mix(
            &target,
            &Spectrum::d65(),
            &[p("lead_white"), p("bone_black")],
        );
        assert!(
            matches!(got, Err(ColourError::NoMatch(de)) if de > 10.0),
            "{got:?}"
        );
        assert!(match_mix(&target, &Spectrum::d65(), &[p("lead_white")]).is_err());
    }
}
