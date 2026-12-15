//! Seeded exact binomial random variate generator (`Binomial(n, p)`).
//!
//! Uses direct CDF inversion (BINV) when `n · min(p, 1 − p) < 10`, and
//! Kachitvichyanukul & Schmeiser's (1988) **BTPE** triangle-parallelogram-
//! exponential rejection algorithm for larger `n · min(p, 1 − p)`. Built solely
//! on [`simbiguity_core::Rng`] and [`simbiguity_math::float`] so draws are
//! bit-identical across native and WebAssembly targets.

use simbiguity_core::Rng;
use simbiguity_math::float::{floor, ln, sqrt};

/// Draws one exact `Binomial(n, p)` variate in `0..=n` using `rng`.
///
/// Out-of-range probabilities are clamped to `[0, 1]`. Returns `0` when
/// `n == 0` or `p <= 0`, and `n` when `p >= 1`.
pub fn sample_binomial(rng: &mut Rng, n: u32, p: f64) -> u32 {
    let mut sampler = BinomialSampler::new(n, p);
    sampler.sample(rng)
}

/// Precomputed exact `Binomial(n, p)` sampler reusable across multiple draws
/// with the same `(n, p)` (e.g. replicate Wright-Fisher lines sharing a copy
/// count).
#[derive(Debug, Clone, Copy)]
pub(crate) struct BinomialSampler {
    n: u32,
    flip: bool,
    kind: SamplerKind,
}

#[derive(Debug, Clone, Copy)]
enum SamplerKind {
    Zero,
    Full,
    Binv {
        r: f64,
        g: f64,
        q_pow_n: f64,
    },
    Btpe {
        n_i64: i64,
        m: i64,
        mf: f64,
        npq: f64,
        r: f64,
        g: f64,
        p1: f64,
        p2: f64,
        p3: f64,
        p4: f64,
        xm: f64,
        xl: f64,
        xr: f64,
        c: f64,
        lambda_l: f64,
        lambda_r: f64,
        exact_cache: Option<(f64, f64)>,
    },
}

impl BinomialSampler {
    /// Builds a reusable exact `Binomial(n, p)` sampler.
    pub(crate) fn new(n: u32, p: f64) -> Self {
        if n == 0 || !p.is_finite() || p <= 0.0 {
            return Self {
                n,
                flip: false,
                kind: SamplerKind::Zero,
            };
        }
        if p >= 1.0 {
            return Self {
                n,
                flip: false,
                kind: SamplerKind::Full,
            };
        }
        let (flip, p_eff) = if p > 0.5 { (true, 1.0 - p) } else { (false, p) };
        let nf = f64::from(n);
        let q = 1.0 - p_eff;
        let np = nf * p_eff;
        let r = p_eff / q;
        let g = (nf + 1.0) * r;

        if np < 10.0 {
            return Self {
                n,
                flip,
                kind: SamplerKind::Binv {
                    r,
                    g,
                    q_pow_n: pow_u32(q, n),
                },
            };
        }

        let npq = np * q;
        let fm = np + p_eff;
        let m = floor(fm) as i64;
        let mf = m as f64;
        let p1 = floor(2.195 * sqrt(npq) - 4.6 * q) + 0.5;
        let xm = mf + 0.5;
        let xl = xm - p1;
        let xr = xm + p1;
        let c = 0.134 + 20.5 / (15.3 + mf);
        let a_l = (fm - xl) / (fm - xl * p_eff);
        let lambda_l = a_l * (1.0 + 0.5 * a_l);
        let a_r = (xr - fm) / (xr * q);
        let lambda_r = a_r * (1.0 + 0.5 * a_r);
        let p2 = p1 * (1.0 + 2.0 * c);
        let p3 = p2 + c / lambda_l;
        let p4 = p3 + c / lambda_r;

        Self {
            n,
            flip,
            kind: SamplerKind::Btpe {
                n_i64: i64::from(n),
                m,
                mf,
                npq,
                r,
                g,
                p1,
                p2,
                p3,
                p4,
                xm,
                xl,
                xr,
                c,
                lambda_l,
                lambda_r,
                exact_cache: None,
            },
        }
    }

    /// Draws one variate from this precomputed distribution.
    #[inline]
    pub(crate) fn sample(&mut self, rng: &mut Rng) -> u32 {
        let raw = match &mut self.kind {
            SamplerKind::Zero => return 0,
            SamplerKind::Full => return self.n,
            SamplerKind::Binv { r, g, q_pow_n } => {
                sample_binv_prepared(rng, self.n, *r, *g, *q_pow_n)
            }
            SamplerKind::Btpe {
                n_i64,
                m,
                mf,
                npq,
                r,
                g,
                p1,
                p2,
                p3,
                p4,
                xm,
                xl,
                xr,
                c,
                lambda_l,
                lambda_r,
                exact_cache,
            } => sample_btpe_prepared(
                rng,
                *n_i64,
                *m,
                *mf,
                *npq,
                *r,
                *g,
                *p1,
                *p2,
                *p3,
                *p4,
                *xm,
                *xl,
                *xr,
                *c,
                *lambda_l,
                *lambda_r,
                exact_cache,
            ),
        };
        if self.flip {
            self.n - raw
        } else {
            raw
        }
    }
}

/// Fast exact integer power `base^exp` via binary exponentiation.
#[inline]
fn pow_u32(mut base: f64, mut exp: u32) -> f64 {
    let mut acc = 1.0;
    while exp > 0 {
        if (exp & 1) != 0 {
            acc *= base;
        }
        base *= base;
        exp >>= 1;
    }
    acc
}

/// Direct CDF inversion (BINV) for small `n · p < 10`.
fn sample_binv_prepared(rng: &mut Rng, n: u32, r: f64, g: f64, q_pow_n: f64) -> u32 {
    let mut u = rng.next_f64();
    let mut prob = q_pow_n;
    let mut k: u32 = 0;

    while u > prob && k < n {
        u -= prob;
        k += 1;
        prob *= g / f64::from(k) - r;
        if prob <= 0.0 {
            break;
        }
    }
    k
}

/// Kachitvichyanukul & Schmeiser (1988) Algorithm BTPE inner rejection loop.
#[allow(clippy::too_many_arguments)]
fn sample_btpe_prepared(
    rng: &mut Rng,
    n_i64: i64,
    m: i64,
    mf: f64,
    npq: f64,
    r: f64,
    g: f64,
    p1: f64,
    p2: f64,
    p3: f64,
    p4: f64,
    xm: f64,
    xl: f64,
    xr: f64,
    c: f64,
    lambda_l: f64,
    lambda_r: f64,
    exact_cache: &mut Option<(f64, f64)>,
) -> u32 {
    loop {
        let u = rng.next_f64() * p4;
        let mut v = rng.next_f64();

        let y: i64;
        if u <= p1 {
            // Triangular region: immediate acceptance.
            let x = xm - p1 * v + u;
            let yi = if x >= 0.0 { x as i64 } else { floor(x) as i64 };
            return yi.clamp(0, n_i64) as u32;
        } else if u <= p2 {
            // Parallelogram region.
            let x = xl + (u - p1) / c;
            v = v * c + 1.0 - (mf - x + 0.5).abs() / p1;
            if v > 1.0 || v <= 0.0 {
                continue;
            }
            y = if x >= 0.0 { x as i64 } else { floor(x) as i64 };
        } else if u <= p3 {
            // Left exponential tail.
            if v <= 0.0 {
                continue;
            }
            y = floor(xl + ln(v) / lambda_l) as i64;
            if y < 0 {
                continue;
            }
            v *= (u - p2) * lambda_l;
        } else {
            // Right exponential tail.
            if v <= 0.0 {
                continue;
            }
            y = floor(xr - ln(v) / lambda_r) as i64;
            if y > n_i64 {
                continue;
            }
            v *= (u - p3) * lambda_r;
        }

        let k = (y - m).abs();
        if k <= 20 {
            let mut f = 1.0;
            if m < y {
                for i in (m + 1)..=y {
                    f *= g / (i as f64) - r;
                }
            } else if m > y {
                for i in (y + 1)..=m {
                    f /= g / (i as f64) - r;
                }
            }
            if v <= f {
                return y as u32;
            }
            continue;
        }

        if v <= 0.0 {
            return y as u32;
        }
        let v_ln = ln(v);
        let kf = k as f64;
        if kf < 0.5 * npq - 1.0 {
            let a_max = (kf / npq) * ((kf * (kf / 3.0 + 0.625) + 1.0 / 6.0) / npq + 0.5);
            let t = -kf * kf / (2.0 * npq);
            if v_ln < t - a_max {
                return y as u32;
            }
            if v_ln > t + a_max {
                continue;
            }
        }

        let (ln_mode_sum, log_r) = *exact_cache
            .get_or_insert_with(|| (ln_factorial(mf) + ln_factorial((n_i64 - m) as f64), ln(r)));
        let log_f = ln_mode_sum - ln_factorial(y as f64) - ln_factorial((n_i64 - y) as f64)
            + ((y - m) as f64) * log_r;
        if v_ln <= log_f {
            return y as u32;
        }
    }
}

/// Computes `ln(x!) = ln Γ(x + 1)` using a 9-term Lanczos approximation
/// (accurate to `~1e-15` for all `x >= 0`).
pub(crate) fn ln_factorial(x: f64) -> f64 {
    if x <= 1.0 {
        return 0.0;
    }
    // Lanczos g = 7, n = 9 coefficients (Paul Godfrey).
    const COEFFS: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    const LN_SQRT_2PI: f64 = 0.918_938_533_204_672_7;

    let mut sum = COEFFS[0];
    for (i, &c) in COEFFS.iter().enumerate().skip(1) {
        sum += c / (x + i as f64);
    }
    let t = x + 7.5;
    LN_SQRT_2PI + (x + 0.5) * ln(t) - t + ln(sum)
}
