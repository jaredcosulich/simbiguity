//! Reflectance-safe linear-sRGB spectral uplift, hero-wavelength sampling
//! (Wilkie et al. 2014), and CIE 1931 observer sRGB conversion weights.
//!
//! Scenes are authored in linear sRGB. Three smooth basis functions
//! `b_r(λ), b_g(λ), b_b(λ)` at the crate's 81 wavelengths (380–780 nm, 5 nm)
//! satisfy `0 ≤ b_c(λ) ≤ 1` and `b_r(λ) + b_g(λ) + b_b(λ) = 1` at every
//! sample, in the style of Mallett & Yuksel (2019), so any linear sRGB albedo
//! in `[0, 1]³` lifts to a physically bounded reflectance in `[0, 1]` and
//! neutral white stays `1.0` at every wavelength.
//!
//! Emissions and sky radiances are lifted with the CIE D65 illuminant divided
//! by [`EMISSION_NORM_K`] so that an RGB `(1, 1, 1)` light on a white surface
//! integrates back to linear sRGB `(1, 1, 1)` through [`observer_srgb_weight`].

use simbiguity_math::float;

#[cfg(not(target_arch = "wasm32"))]
use crate::cie::colour_matching;
use crate::cie::{cmf_at, Xyz};
use crate::spectrum::{SAMPLES, START_NM, STEP_NM};
use crate::tables;

/// Total visible wavelength span covered by hero sampling (`780 − 380 = 400 nm`).
pub const VISIBLE_RANGE_NM: f64 = (SAMPLES - 1) as f64 * STEP_NM;

/// Trapezoidal integral `∫ ȳ(λ) dλ` over `380..=780 nm` for the piecewise-linear
/// CIE 1931 2° observer (`≈ 106.8565 nm`).
pub const Y_CMF_INTEGRAL: f64 = 106.856_503_975_000_01;

/// D65 luminance normalisation factor `k = ∫ D65(λ) ȳ(λ) dλ / ∫ ȳ(λ) dλ`
/// (`≈ 98.8881`) so `D65(λ) / k` integrates to unit luminance `Y = 1`.
pub const EMISSION_NORM_K: f64 = 98.888_085_978_029_6;

/// Committed reflectance-safe linear-sRGB spectral basis `[b_r, b_g, b_b]` at
/// the 81 wavelengths `380..=780 nm` (5 nm step), generated bit-for-bit by
/// [`fit_reflectance_basis`].
pub const SRGB_REFLECTANCE_BASIS: [[f64; 3]; SAMPLES] = [
    [0.35165941948917, 0.34248641977274746, 0.30585416073808247], // 380 nm
    [0.3266138873679337, 0.3025126901961628, 0.3708734224359035], // 385 nm
    [0.3007245261792736, 0.2614408627285119, 0.43783461109221444], // 390 nm
    [0.27347448071922675, 0.2190073408477906, 0.5075181784329827], // 395 nm
    [0.24460713022696318, 0.17574667417984077, 0.5796461955931961], // 400 nm
    [0.2140808410952684, 0.13294307530909544, 0.6529760835956363], // 405 nm
    [0.18205884017070098, 0.09252483882769755, 0.7254163210016015], // 410 nm
    [0.14890683040975033, 0.05691234807535819, 0.7941808215148914], // 415 nm
    [0.11526156555065269, 0.028657112832377332, 0.85608132161697], // 420 nm
    [0.08216425994752244, 0.00982685121783164, 0.9080088888346459], // 425 nm
    [0.05133447015549112, 0.000959730905687915, 0.947705798938821], // 430 nm
    [
        0.025264997713740914,
        0.00017362856804671643,
        0.9745613737182124,
    ], // 435 nm
    [
        0.00829003899568457,
        0.00028697961639817516,
        0.9914229813879173,
    ], // 440 nm
    [
        0.0002457546659775645,
        0.0004370362310451113,
        0.9993172091029774,
    ], // 445 nm
    [
        2.0644062230611048e-17,
        5.3406274535254756e-5,
        0.9999465937254648,
    ], // 450 nm
    [
        7.63790721379592e-18,
        3.395939543897346e-5,
        0.9999660406045611,
    ], // 455 nm
    [0.0, 0.011081150146618162, 0.9889188498533819],              // 460 nm
    [0.0, 0.04221740416495646, 0.9577825958350435],               // 465 nm
    [0.0, 0.09630310024968834, 0.9036968997503116],               // 470 nm
    [
        4.5211555794112725e-17,
        0.17271255620957046,
        0.8272874437904295,
    ], // 475 nm
    [
        1.9041563616110237e-17,
        0.26796258884483476,
        0.7320374111551652,
    ], // 480 nm
    [0.0, 0.37664068419378866, 0.6233593158062113],               // 485 nm
    [0.0, 0.4922203894673744, 0.5077796105326255],                // 490 nm
    [
        2.8945402812801686e-17,
        0.6077780365144461,
        0.3922219634855539,
    ], // 495 nm
    [9.43890144595035e-19, 0.7165465708727721, 0.2834534291272279], // 500 nm
    [
        9.170537977299986e-17,
        0.812398730603608,
        0.18760126939639188,
    ], // 505 nm
    [4.72430186100781e-17, 0.89036887842441, 0.10963112157558999], // 510 nm
    [0.0, 0.9472496828480272, 0.0527503171519727],                // 515 nm
    [0.0, 0.9822706084912066, 0.0177293915087934],                // 520 nm
    [0.0, 0.9978202178058135, 0.0021797821941864476],             // 525 nm
    [0.0, 0.9997935199837503, 0.00020648001624971516],            // 530 nm
    [
        3.3242926489749856e-17,
        0.9998415800292823,
        0.00015841997071772387,
    ], // 535 nm
    [0.0, 0.9998983157444297, 0.00010168425557037148],            // 540 nm
    [0.0, 0.9999617418723713, 3.825812762872275e-5],              // 545 nm
    [0.0, 0.9999999999999999, 1.6177603175680496e-16],            // 550 nm
    [
        1.0341240504976795e-17,
        0.9999999999999999,
        1.5440831860594149e-16,
    ], // 555 nm
    [
        3.3908161280532396e-18,
        0.9962309087720946,
        0.003769091227905404,
    ], // 560 nm
    [
        4.628243714599925e-18,
        0.9814416209920392,
        0.018558379007960764,
    ], // 565 nm
    [
        0.016460696354048808,
        0.9450621257809498,
        0.038477177865001363,
    ], // 570 nm
    [0.08605786539483534, 0.8686576753422776, 0.04528445926288717], // 575 nm
    [0.1952627804103288, 0.760929123996823, 0.04380809559284814], // 580 nm
    [0.3345860333003425, 0.6300139223266153, 0.03540004437304226], // 585 nm
    [
        0.48897553516965375,
        0.48777853100939605,
        0.023245933820950162,
    ], // 590 nm
    [0.6417549059673472, 0.347298340249192, 0.010946753783460775], // 595 nm
    [
        0.7774177472454451,
        0.22096999420214897,
        0.001612258552405926,
    ], // 600 nm
    [
        0.8825969855615231,
        0.11740301443847646,
        4.265848632899042e-16,
    ], // 605 nm
    [0.9540640870971048, 0.04593591290289525, 0.0],               // 610 nm
    [
        0.9924025202272945,
        0.007597479772705496,
        1.36448528733805e-17,
    ], // 615 nm
    [1.0, 8.965318396413751e-17, 4.536566167913845e-17],          // 620 nm
    [1.0, 8.163409816849737e-17, 4.4897944488806757e-17],         // 625 nm
    [1.0, 7.146111409488314e-17, 4.1564434153464655e-17],         // 630 nm
    [1.0, 4.892244378826243e-17, 3.909284673406475e-18],          // 635 nm
    [1.0, 1.0911368556774207e-16, 6.233604929108119e-17],         // 640 nm
    [
        0.9937763036006632,
        0.0005284716666429163,
        0.005695224732693889,
    ], // 645 nm
    [
        0.9710983400439183,
        0.008849192186321237,
        0.02005246776976061,
    ], // 650 nm
    [
        0.9338779637778253,
        0.025065399276052835,
        0.04105663694612195,
    ], // 655 nm
    [0.8834667178806535, 0.04893937959281288, 0.06759390252653352], // 660 nm
    [0.8228811961334106, 0.07901635584150288, 0.09810244802508654], // 665 nm
    [0.755941936002936, 0.11320815813967744, 0.13084990585738665], // 670 nm
    [0.6866410420885783, 0.1492295057691646, 0.16412945214225705], // 675 nm
    [0.6186775581413796, 0.18491734211106775, 0.19640509974755258], // 680 nm
    [0.5551157178323597, 0.21845731048265635, 0.226426971684984], // 685 nm
    [0.4982706443284132, 0.24847654243344736, 0.25325281323813936], // 690 nm
    [0.4496037214332892, 0.27410730121081883, 0.27628897735589203], // 695 nm
    [0.40974045654065244, 0.294975715006845, 0.29528382845250256], // 700 nm
    [0.3786090635944239, 0.3111204746897824, 0.3102704617157938], // 705 nm
    [0.3555925835794866, 0.32289741853675885, 0.32150999788375456], // 710 nm
    [0.3396932880219644, 0.33087758133954365, 0.32942913063849205], // 715 nm
    [0.3297001630870186, 0.33574690568848986, 0.3345529312244916], // 720 nm
    [
        0.32432322236277494,
        0.33822598919479446,
        0.33745078844243065,
    ], // 725 nm
    [0.3223096390626608, 0.3390035528139769, 0.3386868081233623], // 730 nm
    [0.3225393430455036, 0.3386845168073008, 0.33877614014719565], // 735 nm
    [0.32408042229793366, 0.3377614059418371, 0.3381581717602293], // 740 nm
    [
        0.32621405040204426,
        0.33660394618871764,
        0.33718200340923815,
    ], // 745 nm
    [0.3284356706488987, 0.33546239101681274, 0.33610193833428864], // 750 nm
    [0.3304352020373475, 0.334481882496599, 0.3350829154660536],  // 755 nm
    [
        0.33206623090820175,
        0.33372214912322784,
        0.33421161996857046,
    ], // 760 nm
    [0.3333079856545682, 0.33317994903105996, 0.3335120653143719], // 765 nm
    [0.33422492574589613, 0.3328116087658992, 0.33296346548820466], // 770 nm
    [0.33492811409584616, 0.33255367585962536, 0.3325182100445285], // 775 nm
    [0.33553773641439605, 0.332342186451068, 0.33212007713453595], // 780 nm
];

fn grid_lerp(nm: f64) -> (usize, usize, f64) {
    let t = (nm - START_NM) / STEP_NM;
    if t.is_nan() || t <= 0.0 {
        return (0, 0, 0.0);
    }
    let last = SAMPLES - 1;
    if t >= last as f64 {
        return (last, last, 0.0);
    }
    let i = float::floor(t) as usize;
    (i, i + 1, t - i as f64)
}

#[cfg(target_arch = "wasm32")]
const COMPACT_BASIS_D65: [[u16; 3]; SAMPLES] = {
    let mut out = [[0u16; 3]; SAMPLES];
    let mut i = 0;
    while i < SAMPLES {
        out[i] = [
            (SRGB_REFLECTANCE_BASIS[i][0] * 65535.0 + 0.5) as u16,
            (SRGB_REFLECTANCE_BASIS[i][1] * 65535.0 + 0.5) as u16,
            ((tables::D65[i] / EMISSION_NORM_K) * 32768.0 + 0.5) as u16,
        ];
        i += 1;
    }
    out
};

/// Returns `[b_r(λ_i), b_g(λ_i), b_b(λ_i)]` at discrete 5 nm sample index `i`
/// (`0..81`), using compact `u16` fixed-point storage on `wasm32`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
pub fn basis_sample(i: usize) -> [f64; 3] {
    let idx = i.min(SAMPLES - 1);
    #[cfg(target_arch = "wasm32")]
    {
        const INV: f64 = 1.0 / 65535.0;
        let r = f64::from(COMPACT_BASIS_D65[idx][0]) * INV;
        let g = f64::from(COMPACT_BASIS_D65[idx][1]) * INV;
        [r, g, (1.0 - r - g).max(0.0)]
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        SRGB_REFLECTANCE_BASIS[idx]
    }
}

/// Interpolates `(basis_at(nm), d65_norm_at(nm))` in one grid lookup for
/// fast per-path hero context initialisation.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
pub fn basis_and_d65_at(nm: f64) -> ([f64; 3], f64) {
    let (i, j, f) = grid_lerp(nm);
    let w0 = 1.0 - f;
    let a = basis_sample(i);
    let b = basis_sample(j);
    let bas = [
        a[0] * w0 + b[0] * f,
        a[1] * w0 + b[1] * f,
        a[2] * w0 + b[2] * f,
    ];
    let d65 = d65_norm_sample(i) * w0 + d65_norm_sample(j) * f;
    (bas, d65)
}

/// Interpolates the three reflectance basis functions `[b_r(λ), b_g(λ), b_b(λ)]`
/// at wavelength `nm` (clamped outside `380..=780 nm`).
pub fn basis_at(nm: f64) -> [f64; 3] {
    let (i, j, f) = grid_lerp(nm);
    let a = basis_sample(i);
    let b = basis_sample(j);
    [
        a[0] * (1.0 - f) + b[0] * f,
        a[1] * (1.0 - f) + b[1] * f,
        a[2] * (1.0 - f) + b[2] * f,
    ]
}

/// Normalised CIE D65 illuminant `D65(λ) / EMISSION_NORM_K` at sample `i`.
pub fn d65_norm_sample(i: usize) -> f64 {
    let idx = i.min(SAMPLES - 1);
    #[cfg(target_arch = "wasm32")]
    {
        f64::from(COMPACT_BASIS_D65[idx][2]) * (1.0 / 32768.0)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        tables::D65[idx] / EMISSION_NORM_K
    }
}

/// Normalised CIE D65 illuminant `D65(λ) / EMISSION_NORM_K` at wavelength `nm`
/// by linear interpolation of the 5 nm table.
pub fn d65_norm_at(nm: f64) -> f64 {
    let (i, j, f) = grid_lerp(nm);
    d65_norm_sample(i) * (1.0 - f) + d65_norm_sample(j) * f
}

/// Lifts a linear sRGB reflectance `rgb` to a scalar reflectance at wavelength
/// `nm`: `rgb · basis_at(nm)`.
pub fn uplift_reflectance(rgb: [f64; 3], nm: f64) -> f64 {
    let b = basis_at(nm);
    rgb[0] * b[0] + rgb[1] * b[1] + rgb[2] * b[2]
}

/// Lifts a linear sRGB emission or sky radiance `rgb` to spectral radiance at
/// wavelength `nm`: `(rgb · basis_at(nm)) · D65(nm) / EMISSION_NORM_K`.
pub fn uplift_emission(rgb: [f64; 3], nm: f64) -> f64 {
    uplift_reflectance(rgb, nm) * d65_norm_at(nm)
}

/// Returns three stratified hero wavelengths `[λ₀, λ₁, λ₂]` in `[380, 780)`
/// spaced evenly by `400 / 3` nm and wrapped around the visible range
/// (Wilkie et al. 2014).
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn hero_wavelengths(u: f64) -> [f64; 3] {
    let u0 = if u.is_finite() {
        u - float::floor(u)
    } else {
        0.0
    };
    let u1_raw = u0 + 1.0 / 3.0;
    let u1 = if u1_raw >= 1.0 { u1_raw - 1.0 } else { u1_raw };
    let u2_raw = u0 + 2.0 / 3.0;
    let u2 = if u2_raw >= 1.0 { u2_raw - 1.0 } else { u2_raw };
    [
        START_NM + VISIBLE_RANGE_NM * u0,
        START_NM + VISIBLE_RANGE_NM * u1,
        START_NM + VISIBLE_RANGE_NM * u2,
    ]
}

/// CIE 1931 2° standard observer weight converting spectral radiance at `nm`
/// (sampled uniformly over `[380, 780)` with pdf `1 / 400`) to unclamped
/// linear sRGB: `(400 / ∫ ȳ dλ) · (cmf_at(nm) · M_XYZ→sRGB)`.
///
/// Averaging `L(λⱼ) · observer_srgb_weight(λⱼ)` over the three hero channels
/// gives an unbiased linear-sRGB estimator whose expectation on a white D65
/// emitter is `(1, 1, 1)` and on a measured spectrum matches the CIE 1931
/// tristimulus integral divided by `∫ ȳ dλ`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn observer_srgb_weight(nm: f64) -> [f64; 3] {
    let bar = cmf_at(nm);
    let rgb = Xyz::new(bar[0], bar[1], bar[2]).to_linear_srgb();
    let scale = VISIBLE_RANGE_NM / Y_CMF_INTEGRAL;
    [rgb[0] * scale, rgb[1] * scale, rgb[2] * scale]
}

/// Exact observer sRGB weight at discrete 5 nm sample index `i` (`0..81`).
pub fn observer_srgb_weight_sample(i: usize) -> [f64; 3] {
    #[cfg(target_arch = "wasm32")]
    {
        observer_srgb_weight(START_NM + (i.min(SAMPLES - 1) as f64) * STEP_NM)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let bar = colour_matching(i);
        let rgb = Xyz::new(bar[0], bar[1], bar[2]).to_linear_srgb();
        let scale = VISIBLE_RANGE_NM / Y_CMF_INTEGRAL;
        [rgb[0] * scale, rgb[1] * scale, rgb[2] * scale]
    }
}

fn y_cmf_integral_exact() -> f64 {
    let mut sum = 0.0;
    for i in 0..SAMPLES {
        let w = if i == 0 || i == SAMPLES - 1 { 0.5 } else { 1.0 };
        sum += w * tables::CMF_1931[i][1];
    }
    sum * STEP_NM
}

fn d65_y_integral_exact() -> f64 {
    const NODES: [f64; 3] = [0.112_701_665_379_258_31, 0.5, 0.887_298_334_620_741_7];
    const WEIGHTS: [f64; 3] = [5.0 / 18.0, 8.0 / 18.0, 5.0 / 18.0];
    let mut total = 0.0;
    for i in 0..(SAMPLES - 1) {
        let d0 = tables::D65[i];
        let d1 = tables::D65[i + 1];
        let y0 = tables::CMF_1931[i][1];
        let y1 = tables::CMF_1931[i + 1][1];
        let mut seg = 0.0;
        for (&t, &w) in NODES.iter().zip(&WEIGHTS) {
            let d = d0 * (1.0 - t) + d1 * t;
            let y = y0 * (1.0 - t) + y1 * t;
            seg += w * d * y;
        }
        total += seg * STEP_NM;
    }
    total
}

fn build_linear_operator() -> ([[f64; SAMPLES]; 3], [f64; 3]) {
    const NODES: [f64; 3] = [0.112_701_665_379_258_31, 0.5, 0.887_298_334_620_741_7];
    const WEIGHTS: [f64; 3] = [5.0 / 18.0, 8.0 / 18.0, 5.0 / 18.0];
    let y_int = y_cmf_integral_exact();
    let k = d65_y_integral_exact() / y_int;
    let scale = VISIBLE_RANGE_NM / y_int;
    let mut a = [[0.0f64; SAMPLES]; 3];
    for i in 0..(SAMPLES - 1) {
        let d0 = tables::D65[i] / k;
        let d1 = tables::D65[i + 1] / k;
        let c0 = tables::CMF_1931[i];
        let c1 = tables::CMF_1931[i + 1];
        let s0 = Xyz::new(c0[0], c0[1], c0[2]).to_linear_srgb();
        let s1 = Xyz::new(c1[0], c1[1], c1[2]).to_linear_srgb();
        let w0 = [s0[0] * scale, s0[1] * scale, s0[2] * scale];
        let w1 = [s1[0] * scale, s1[1] * scale, s1[2] * scale];
        for (&t, &qw) in NODES.iter().zip(&WEIGHTS) {
            let d = d0 * (1.0 - t) + d1 * t;
            let wt = qw * (STEP_NM / VISIBLE_RANGE_NM);
            for r in 0..3 {
                let wr = w0[r] * (1.0 - t) + w1[r] * t;
                let prod = wt * d * wr;
                a[r][i] += prod * (1.0 - t);
                a[r][i + 1] += prod * t;
            }
        }
    }
    let mut white = [0.0; 3];
    for r in 0..3 {
        white[r] = a[r].iter().copied().sum();
    }
    (a, white)
}

fn invert_3x3(m: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let c00 = m[1][1] * m[2][2] - m[1][2] * m[2][1];
    let c01 = -(m[1][0] * m[2][2] - m[1][2] * m[2][0]);
    let c02 = m[1][0] * m[2][1] - m[1][1] * m[2][0];
    let c10 = -(m[0][1] * m[2][2] - m[0][2] * m[2][1]);
    let c11 = m[0][0] * m[2][2] - m[0][2] * m[2][0];
    let c12 = -(m[0][0] * m[2][1] - m[0][1] * m[2][0]);
    let c20 = m[0][1] * m[1][2] - m[0][2] * m[1][1];
    let c21 = -(m[0][0] * m[1][2] - m[0][2] * m[1][0]);
    let c22 = m[0][0] * m[1][1] - m[0][1] * m[1][0];
    let det = m[0][0] * c00 + m[0][1] * c01 + m[0][2] * c02;
    let inv = 1.0 / det;
    [
        [c00 * inv, c10 * inv, c20 * inv],
        [c01 * inv, c11 * inv, c21 * inv],
        [c02 * inv, c12 * inv, c22 * inv],
    ]
}

fn project_simplex_3(v: [f64; 3]) -> [f64; 3] {
    let mut u = v;
    if u[0] < u[1] {
        u.swap(0, 1);
    }
    if u[1] < u[2] {
        u.swap(1, 2);
    }
    if u[0] < u[1] {
        u.swap(0, 1);
    }
    let t1 = u[0] - 1.0;
    let t2 = (u[0] + u[1] - 1.0) * 0.5;
    let t3 = (u[0] + u[1] + u[2] - 1.0) / 3.0;
    let theta = if u[2] - t3 > 0.0 {
        t3
    } else if u[1] - t2 > 0.0 {
        t2
    } else {
        t1
    };
    let out = [
        (v[0] - theta).max(0.0),
        (v[1] - theta).max(0.0),
        (v[2] - theta).max(0.0),
    ];
    let s = out[0] + out[1] + out[2];
    if s > 0.0 {
        [out[0] / s, out[1] / s, out[2] / s]
    } else {
        [1.0 / 3.0; 3]
    }
}

/// Fits the smooth reflectance-safe sRGB basis `[b_r, b_g, b_b]` at the 81
/// wavelengths `380..=780 nm` via deterministic projected gradient descent:
/// minimises second-difference roughness subject to `0 ≤ b_c(λ) ≤ 1`,
/// `Σ_c b_c(λ) = 1`, and exact linear-sRGB round-trip under CIE D65.
///
/// Pure `#![no_std]` arithmetic; its output matches [`SRGB_REFLECTANCE_BASIS`]
/// bit-for-bit.
#[allow(clippy::needless_range_loop)]
pub fn fit_reflectance_basis() -> [[f64; 3]; SAMPLES] {
    let (a, white) = build_linear_operator();
    let mut gram = [[0.0f64; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            gram[r][c] = a[r].iter().zip(&a[c]).map(|(x, y)| x * y).sum();
        }
    }
    let gram_inv = invert_3x3(gram);

    let mut b = [[1.0 / 3.0; 3]; SAMPLES];

    for iter in 0..3000 {
        if iter < 2400 {
            let eta = 0.04;
            let mut grad = [[0.0f64; 3]; SAMPLES];
            for c in 0..3 {
                for i in 1..(SAMPLES - 1) {
                    let d2 = b[i - 1][c] - 2.0 * b[i][c] + b[i + 1][c];
                    grad[i - 1][c] += d2;
                    grad[i][c] -= 2.0 * d2;
                    grad[i + 1][c] += d2;
                }
                for i in 0..(SAMPLES - 1) {
                    let d1 = b[i + 1][c] - b[i][c];
                    grad[i][c] -= 0.05 * d1;
                    grad[i + 1][c] += 0.05 * d1;
                }
            }
            for (row, grow) in b.iter_mut().zip(&grad) {
                for (bv, gv) in row.iter_mut().zip(grow) {
                    *bv -= eta * gv;
                }
            }
        }

        for c in 0..3 {
            let mut res = [0.0f64; 3];
            for r in 0..3 {
                let mut dot = 0.0;
                for i in 0..SAMPLES {
                    dot += a[r][i] * b[i][c];
                }
                let target = if r == c { white[r] } else { 0.0 };
                res[r] = dot - target;
            }
            let mut mu = [0.0f64; 3];
            for r in 0..3 {
                mu[r] = gram_inv[r][0] * res[0] + gram_inv[r][1] * res[1] + gram_inv[r][2] * res[2];
            }
            for i in 0..SAMPLES {
                b[i][c] -= a[0][i] * mu[0] + a[1][i] * mu[1] + a[2][i] * mu[2];
            }
        }

        for row in &mut b {
            *row = project_simplex_3(*row);
        }
    }

    b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wavelength(i: usize) -> f64 {
        START_NM + i as f64 * STEP_NM
    }

    /// Acceptance test: every basis sample stays in `[0, 1]` and sums to `1.0 ± 1e-9` at all 81 wavelengths.
    #[test]
    fn reflectance_basis_sums_to_one_and_bounded() {
        for (i, b) in SRGB_REFLECTANCE_BASIS.iter().enumerate() {
            for (c, &v) in b.iter().enumerate() {
                assert!(
                    (0.0..=1.0).contains(&v),
                    "basis[{i}][{c}] = {v} outside [0, 1]"
                );
            }
            let sum = b[0] + b[1] + b[2];
            assert!(
                (sum - 1.0).abs() <= 1e-9,
                "basis[{i}] sum = {sum}, expected 1.0 ± 1e-9"
            );
        }
        // basis_at clamps out-of-range wavelengths cleanly.
        assert_eq!(basis_at(300.0), SRGB_REFLECTANCE_BASIS[0]);
        assert_eq!(basis_at(900.0), SRGB_REFLECTANCE_BASIS[SAMPLES - 1]);
        assert_eq!(basis_at(f64::NAN), SRGB_REFLECTANCE_BASIS[0]);
    }

    /// Acceptance test: lifting any linear-sRGB albedo on a 9³ grid and integrating under D65 round-trips within `1e-3`.
    #[test]
    fn reflectance_uplift_round_trip() {
        // Piecewise-linear Gauss-Legendre integration matching the continuous
        // Monte-Carlo expectation of `uplift_reflectance(rgb, λ) * uplift_emission([1,1,1], λ) * observer_srgb_weight(λ)`.
        const NODES: [f64; 3] = [0.112_701_665_379_258_31, 0.5, 0.887_298_334_620_741_7];
        const WEIGHTS: [f64; 3] = [5.0 / 18.0, 8.0 / 18.0, 5.0 / 18.0];
        let mut max_err = 0.0f64;
        for ri in 0..9 {
            for gi in 0..9 {
                for bi in 0..9 {
                    let rgb = [ri as f64 / 8.0, gi as f64 / 8.0, bi as f64 / 8.0];
                    let mut out = [0.0; 3];
                    for i in 0..(SAMPLES - 1) {
                        let lam0 = wavelength(i);
                        for (&t, &qw) in NODES.iter().zip(&WEIGHTS) {
                            let lam = lam0 + t * STEP_NM;
                            let wt = qw * (STEP_NM / VISIBLE_RANGE_NM);
                            let rad = uplift_reflectance(rgb, lam) * uplift_emission([1.0; 3], lam);
                            let obs = observer_srgb_weight(lam);
                            for c in 0..3 {
                                out[c] += wt * rad * obs[c];
                            }
                        }
                    }
                    for c in 0..3 {
                        max_err = max_err.max((out[c] - rgb[c]).abs());
                    }
                }
            }
        }
        assert!(
            max_err <= 1e-3,
            "9^3 linear-sRGB uplift round-trip max abs error = {max_err:.6} > 1e-3"
        );
    }

    /// Acceptance test: `fit_reflectance_basis()` reproduces the committed `SRGB_REFLECTANCE_BASIS` table bit-for-bit.
    #[test]
    fn fitted_basis_matches_committed_table() {
        let fitted = fit_reflectance_basis();
        let mut diff_bits = 0usize;
        for i in 0..SAMPLES {
            for c in 0..3 {
                if fitted[i][c].to_bits() != SRGB_REFLECTANCE_BASIS[i][c].to_bits() {
                    diff_bits += 1;
                }
            }
        }
        assert_eq!(
            diff_bits, 0,
            "fit_reflectance_basis differed from SRGB_REFLECTANCE_BASIS in {diff_bits} entries"
        );
    }

    /// White D65 emission on a unit white reflectance surface integrates to linear sRGB `(1, 1, 1)` and matches discrete sample weights.
    #[test]
    fn white_light_on_white_surface_returns_unit_srgb() {
        const NODES: [f64; 3] = [0.112_701_665_379_258_31, 0.5, 0.887_298_334_620_741_7];
        const WEIGHTS: [f64; 3] = [5.0 / 18.0, 8.0 / 18.0, 5.0 / 18.0];
        let mut out = [0.0; 3];
        for i in 0..(SAMPLES - 1) {
            let lam0 = wavelength(i);
            for (&t, &qw) in NODES.iter().zip(&WEIGHTS) {
                let lam = lam0 + t * STEP_NM;
                let wt = qw * (STEP_NM / VISIBLE_RANGE_NM);
                let rad = uplift_reflectance([1.0; 3], lam) * uplift_emission([1.0; 3], lam);
                let obs = observer_srgb_weight(lam);
                for c in 0..3 {
                    out[c] += wt * rad * obs[c];
                }
            }
        }
        // Exact CIE D65 (5 nm CVRL table) mapped through the 4-decimal IEC 61966-2-1
        // XYZ→sRGB matrix lands within 1e-3 of (1, 1, 1) and matches the analytical
        // quadrature white point to machine precision.
        let (_, expected) = build_linear_operator();
        for (c, &val) in out.iter().enumerate() {
            assert!(
                (val - 1.0).abs() < 1e-3,
                "white-on-white channel {c} = {val:.6}, expected ~1.0",
            );
            assert!(
                (val - expected[c]).abs() < 1e-12,
                "white-on-white channel {c} = {val:.12}, expected {:.12}",
                expected[c],
            );
        }
        // Discrete sample accessors agree with interpolated accessors at grid nodes.
        for i in [0, 20, 40, 80] {
            let lam = wavelength(i);
            assert!((d65_norm_at(lam) - d65_norm_sample(i)).abs() < 1e-12);
            let w_interp = observer_srgb_weight(lam);
            let w_sample = observer_srgb_weight_sample(i);
            for c in 0..3 {
                assert!((w_interp[c] - w_sample[c]).abs() < 1e-12);
            }
        }
    }

    /// 4096 stratified hero-wavelength draws cover `[380, 780)` uniformly across 16 bins.
    #[test]
    fn hero_wavelengths_cover_visible_range_uniformly() {
        const DRAWS: usize = 4096;
        const BINS: usize = 16;
        let mut hist = [0usize; BINS];
        for k in 0..DRAWS {
            let u = (k as f64 + 0.5) / DRAWS as f64;
            let lambdas = hero_wavelengths(u);
            for lam in lambdas {
                assert!(
                    (START_NM..START_NM + VISIBLE_RANGE_NM).contains(&lam),
                    "lambda {lam} out of [380, 780)"
                );
                let bin = (((lam - START_NM) / VISIBLE_RANGE_NM) * BINS as f64) as usize;
                hist[bin.min(BINS - 1)] += 1;
            }
        }
        let expected = (DRAWS * 3) / BINS;
        for (bin, &count) in hist.iter().enumerate() {
            assert!(
                count.abs_diff(expected) <= 2,
                "bin {bin} count {count} deviated from uniform expected {expected}"
            );
        }
        // Non-finite input falls back cleanly to u = 0.
        let fallback = hero_wavelengths(f64::NAN);
        assert!((fallback[0] - START_NM).abs() < 1e-12);
    }

    /// `basis_sample` and `basis_and_d65_at` match discrete basis nodes and interpolated accessors.
    #[test]
    fn basis_sample_and_basis_and_d65_at_match_interpolators() {
        for i in [0, 15, 40, 65, SAMPLES - 1] {
            let s = basis_sample(i);
            let sum = s[0] + s[1] + s[2];
            assert!((sum - 1.0).abs() < 1e-12, "basis_sample({i}) sum={sum}");
            let lam = wavelength(i);
            let (b, d) = basis_and_d65_at(lam);
            for c in 0..3 {
                assert!((b[c] - s[c]).abs() < 1e-12);
            }
            assert!((d - d65_norm_sample(i)).abs() < 1e-12);
        }
        for lam in [412.5, 533.3, 622.7] {
            let (b, d) = basis_and_d65_at(lam);
            let b_ref = basis_at(lam);
            let d_ref = d65_norm_at(lam);
            for c in 0..3 {
                assert!((b[c] - b_ref[c]).abs() < 1e-12);
            }
            assert!((d - d_ref).abs() < 1e-12);
        }
    }
}
