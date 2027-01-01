//! Cylindrical pin-fin closed-form laws and network scene builder.
//!
//! Models a uniform circular rod of diameter `D`, length `L`, thermal
//! conductivity `k` and surface convection coefficient `h` between a fixed
//! base temperature `T_b` and ambient air `T_∞` (Incropera, DeWitt, Bergman
//! & Lavine, *Fundamentals of Heat and Mass Transfer*, 6th ed., §3.6.2,
//! Table 3.4 cases A and B).

use alloc::vec;
use core::f64::consts::PI;

use simbiguity_math::float::{abs, exp, sqrt};

use crate::error::{in_range, ThermalError};
use crate::materials::heat_capacity_of_volume;
use crate::network::{celsius_to_kelvin, LinkId, LinkKind, NodeId, ThermalNetwork};
use crate::scenes::{Gauge, Probe, Scene};

/// How the far end (tip) of a cylindrical pin fin exchanges heat with the air.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinTip {
    /// Insulated tip: no heat leaves the end face (Incropera et al., 6th ed.,
    /// §3.6.2, Table 3.4 case B).
    Adiabatic,
    /// Exposed tip: the end face (area `π·D²/4`) convects to the air at the
    /// same coefficient `h` as the sides (Incropera Table 3.4 case A).
    Convective,
}

/// Computes `(m, √(h·P·k·A_c))` for a circular pin fin, or `None` when any
/// geometric or transport parameter is non-positive or non-finite.
fn pin_fin_factors(diameter: f64, conductivity: f64, convection: f64) -> Option<(f64, f64)> {
    if !diameter.is_finite()
        || !conductivity.is_finite()
        || !convection.is_finite()
        || diameter <= 0.0
    {
        return None;
    }
    let area = 0.25 * PI * diameter * diameter;
    let perimeter = PI * diameter;
    let h_p = convection * perimeter;
    let k_a = conductivity * area;
    if h_p <= 0.0 || k_a <= 0.0 {
        return None;
    }
    Some((sqrt(h_p / k_a), sqrt(h_p * k_a)))
}

/// Overflow-free hyperbolic tangent `tanh(x)` via `exp(-2|x|)`.
fn exp_tanh(x: f64) -> f64 {
    let e = exp(-2.0 * abs(x));
    let t = (1.0 - e) / (1.0 + e);
    if x < 0.0 {
        -t
    } else {
        t
    }
}

/// Closed-form steady heat flow `q_f` (W) carried by a uniform circular pin
/// fin of diameter `diameter` (m), length `length` (m), conductivity
/// `conductivity` (W/(m·K)) and convective coefficient `convection` (W/(m²·K))
/// between a base held at `base_kelvin` (K) and air at `ambient_kelvin` (K).
///
/// With `A_c = π·D²/4`, `P = π·D`, `m = √(h·P/(k·A_c))` and
/// `M = √(h·P·k·A_c)·(T_b − T_∞)`:
/// - [`FinTip::Adiabatic`]: `q_f = M·tanh(mL)`
/// - [`FinTip::Convective`]: `q_f = M·(tanh(mL) + h/(mk)) / (1 + (h/(mk))·tanh(mL))`
pub fn pin_fin_heat_watts(
    diameter: f64,
    length: f64,
    conductivity: f64,
    convection: f64,
    base_kelvin: f64,
    ambient_kelvin: f64,
    tip: FinTip,
) -> f64 {
    let Some((m, sqrt_hpka)) = pin_fin_factors(diameter, conductivity, convection) else {
        return 0.0;
    };
    let cap_m = sqrt_hpka * (base_kelvin - ambient_kelvin);
    let t = exp_tanh(m * length);
    match tip {
        FinTip::Adiabatic => cap_m * t,
        FinTip::Convective => {
            let alpha = convection / (m * conductivity);
            cap_m * (t + alpha) / (1.0 + alpha * t)
        }
    }
}

/// Closed-form steady tip temperature `T(L)` (K) of a uniform circular pin
/// fin with the given geometry, material and boundary conditions.
///
/// - [`FinTip::Adiabatic`]: `T_∞ + (T_b − T_∞) / cosh(mL)`
/// - [`FinTip::Convective`]: `T_∞ + (T_b − T_∞) / (cosh(mL) + (h/(mk))·sinh(mL))`
pub fn pin_fin_tip_kelvin(
    diameter: f64,
    length: f64,
    conductivity: f64,
    convection: f64,
    base_kelvin: f64,
    ambient_kelvin: f64,
    tip: FinTip,
) -> f64 {
    let Some((m, _)) = pin_fin_factors(diameter, conductivity, convection) else {
        return base_kelvin;
    };
    let m_l = m * length;
    let em = exp(-m_l);
    let e2m = em * em;
    let ratio = match tip {
        FinTip::Adiabatic => (2.0 * em) / (1.0 + e2m),
        FinTip::Convective => {
            let alpha = convection / (m * conductivity);
            (2.0 * em) / ((1.0 + alpha) + (1.0 - alpha) * e2m)
        }
    };
    ambient_kelvin + (base_kelvin - ambient_kelvin) * ratio
}

/// Adiabatic-tip fin efficiency `η_f = tanh(mL) / (mL)`: the ratio of actual
/// fin heat transfer to the heat a uniform-temperature fin at `T_b` would
/// dissipate. Approaches `1` as `mL → 0` and `1/(mL)` for long fins.
pub fn fin_efficiency(m_l: f64) -> f64 {
    if abs(m_l) < 1e-6 {
        1.0 - (m_l * m_l) / 3.0
    } else {
        exp_tanh(m_l) / m_l
    }
}

/// Geometry, material and boundary conditions for [`pin_fin`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PinFinParams {
    /// Rod diameter `D`, m.
    pub diameter: f64,
    /// Rod length `L`, m.
    pub length: f64,
    /// Thermal conductivity `k`, W/(m·K).
    pub conductivity: f64,
    /// Convective heat-transfer coefficient `h`, W/(m²·K).
    pub convection: f64,
    /// Fixed base temperature, °C.
    pub base_c: f64,
    /// Ambient air temperature, °C.
    pub air_c: f64,
    /// Number of equal axial segments `N` along the rod.
    pub segments: usize,
    /// Boundary condition at the fin tip.
    pub tip: FinTip,
}

impl Default for PinFinParams {
    /// The canonical copper pin fin: D = 5 mm, L = 100 mm, k = 400 W/(m·K),
    /// h = 25 W/(m²·K), 100 °C base, 25 °C air, 200 segments, adiabatic tip.
    fn default() -> Self {
        PinFinParams {
            diameter: 0.005,
            length: 0.1,
            conductivity: 400.0,
            convection: 25.0,
            base_c: 100.0,
            air_c: 25.0,
            segments: 200,
            tip: FinTip::Adiabatic,
        }
    }
}

/// Validates every numeric parameter and segment count of `params`.
fn validate_pin_fin_params(params: PinFinParams) -> Result<(), ThermalError> {
    in_range(params.diameter, f64::MIN_POSITIVE, f64::MAX, "diameter")?;
    in_range(params.length, f64::MIN_POSITIVE, f64::MAX, "length")?;
    in_range(
        params.conductivity,
        f64::MIN_POSITIVE,
        f64::MAX,
        "conductivity",
    )?;
    in_range(params.convection, 0.0, f64::MAX, "convection coefficient")?;
    if params.segments == 0 {
        return Err(ThermalError::InvalidParameter("segments"));
    }
    Ok(())
}

/// Connects the base boundary, segment chain (`first_seg..first_seg+n`),
/// lateral convection paths, and optional convective tip face, returning the
/// base heat-flow link handle.
#[allow(clippy::too_many_arguments)]
fn wire_pin_fin_links(
    net: &mut ThermalNetwork,
    base: NodeId,
    air: NodeId,
    first_seg: usize,
    params: PinFinParams,
    area: f64,
    perimeter: f64,
    dx: f64,
) -> Result<LinkId, ThermalError> {
    let n = params.segments;
    let base_link = net.link(
        base,
        NodeId(first_seg),
        LinkKind::Conduction {
            conductivity: params.conductivity,
            area,
            thickness: 0.5 * dx,
        },
    )?;

    let seg_cond = LinkKind::Conduction {
        conductivity: params.conductivity,
        area,
        thickness: dx,
    };
    let side_conv = LinkKind::Convection {
        coefficient: params.convection,
        area: perimeter * dx,
    };
    for i in 0..n {
        let cur = NodeId(first_seg + i);
        if i + 1 < n {
            net.link(cur, NodeId(first_seg + i + 1), seg_cond)?;
        }
    }
    for i in 0..n {
        net.link(NodeId(first_seg + i), air, side_conv)?;
    }

    if params.tip == FinTip::Convective {
        net.link(
            NodeId(first_seg + n - 1),
            air,
            LinkKind::Convection {
                coefficient: params.convection,
                area,
            },
        )?;
    }

    Ok(base_link)
}

/// A cylindrical cooling pin fin discretized into `params.segments` equal
/// axial lumps of length `Δx = L/N`, joined end-to-end by conduction links
/// and laterally to ambient air by convection links.
///
/// The base is a fixed boundary at `params.base_c`, connected to segment 0
/// across a half segment (`Δx/2`). Segment nodes start uniformly at
/// `params.air_c` with copper's volumetric heat capacity so both steady-state
/// solves and transient warm-up work with no extra solver physics.
///
/// Probes watch the base, middle and tip temperatures; the gauge reads the
/// base heat flow.
pub fn pin_fin(params: PinFinParams) -> Result<Scene, ThermalError> {
    validate_pin_fin_params(params)?;

    let n = params.segments;
    let dx = params.length / n as f64;
    let area = 0.25 * PI * params.diameter * params.diameter;
    let perimeter = PI * params.diameter;
    let seg_capacity = heat_capacity_of_volume("copper", area * dx)?;

    let mut net = ThermalNetwork::new();
    let base_k = celsius_to_kelvin(params.base_c);
    let air_k = celsius_to_kelvin(params.air_c);
    let base = net.add_boundary(base_k)?;
    let air = net.add_boundary(air_k)?;

    let first_seg = net.add_mass(seg_capacity, air_k)?.index();
    for _ in 1..n {
        net.add_mass(seg_capacity, air_k)?;
    }

    let base_link =
        wire_pin_fin_links(&mut net, base, air, first_seg, params, area, perimeter, dx)?;

    Ok(Scene {
        network: net,
        probes: vec![
            Probe {
                name: "base",
                node: base,
            },
            Probe {
                name: "middle",
                node: NodeId(first_seg + n / 2),
            },
            Probe {
                name: "tip",
                node: NodeId(first_seg + n - 1),
            },
        ],
        gauges: vec![Gauge {
            name: "base heat flow",
            link: base_link,
        }],
        heater: None,
        heater_watts: 0.0,
        step: 1.0,
    })
}

/// Solves `net`'s steady-state temperatures and writes them back into `net`
/// so subsequent [`ThermalNetwork::temperature`] and [`ThermalNetwork::flow`]
/// calls read the steady-state solution directly.
pub fn settle_network(net: &mut ThermalNetwork) -> Result<(), ThermalError> {
    let settled = net.steady_state()?;
    net.apply_temperatures(settled);
    Ok(())
}

/// The dimensionless fin parameter `mL = L·√(4h/(kD))` for `params`.
pub fn pin_fin_ml(params: PinFinParams) -> f64 {
    pin_fin_factors(params.diameter, params.conductivity, params.convection)
        .map_or(0.0, |(m, _)| m * params.length)
}

/// Closed-form adiabatic-tip temperature (°C) at axial position `x` (m) along
/// `params`, using the overflow-free ratio
/// `cosh(m(L − x)) / cosh(mL) = (e^(−mx) + e^(−m(2L − x))) / (1 + e^(−2mL))`.
pub fn pin_fin_profile_celsius(params: PinFinParams, x: f64) -> f64 {
    let m_l = pin_fin_ml(params);
    if m_l <= 0.0 || params.length <= 0.0 {
        return params.base_c;
    }
    let m = m_l / params.length;
    let x = x.max(0.0).min(params.length);
    let ratio = (exp(-m * x) + exp(-m * (2.0 * params.length - x))) / (1.0 + exp(-2.0 * m_l));
    params.air_c + (params.base_c - params.air_c) * ratio
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::kelvin_to_celsius;
    use simbiguity_core::Seconds;

    fn settled_fin(params: PinFinParams) -> Scene {
        let mut scene = pin_fin(params).unwrap();
        settle_network(&mut scene.network).unwrap();
        scene
    }

    /// Canonical copper pin fin steady-state base heat flow matches the
    /// closed-form adiabatic tanh(mL) answer 2.5360 W within 0.1%.
    #[test]
    fn pin_fin_adiabatic_tip_heat_matches_tanh_ml() {
        let p = PinFinParams::default();
        let m_l = pin_fin_ml(p);
        assert!(
            (m_l - core::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12,
            "mL = {m_l}"
        );
        let scene = settled_fin(p);
        let q_sim = scene.network.flow(scene.gauges[0].link).unwrap();
        let q_exact = pin_fin_heat_watts(
            p.diameter,
            p.length,
            p.conductivity,
            p.convection,
            celsius_to_kelvin(p.base_c),
            celsius_to_kelvin(p.air_c),
            FinTip::Adiabatic,
        );
        assert!((q_exact - 2.5360).abs() / 2.5360 < 1e-4, "exact {q_exact}");
        assert!(
            (q_sim - 2.5360).abs() / 2.5360 < 1e-3,
            "sim {q_sim} vs 2.5360 W"
        );
        assert!(
            (q_sim - q_exact).abs() / q_exact < 1e-3,
            "sim {q_sim} vs exact {q_exact}"
        );
    }

    /// Canonical copper pin fin steady-state tip temperature matches the
    /// closed-form 25 + 75/cosh(mL) = 84.496 C within 0.02 C.
    #[test]
    fn pin_fin_adiabatic_tip_temperature_matches_cosh() {
        let p = PinFinParams::default();
        let scene = settled_fin(p);
        let tip_c = kelvin_to_celsius(scene.network.temperature(scene.probes[2].node).unwrap());
        let exact_c = kelvin_to_celsius(pin_fin_tip_kelvin(
            p.diameter,
            p.length,
            p.conductivity,
            p.convection,
            celsius_to_kelvin(p.base_c),
            celsius_to_kelvin(p.air_c),
            FinTip::Adiabatic,
        ));
        assert!((exact_c - 84.496).abs() < 0.005, "exact {exact_c}");
        assert!((tip_c - 84.496).abs() < 0.02, "sim {tip_c} C vs 84.496 C");
        assert!(
            (tip_c - exact_c).abs() < 0.02,
            "sim {tip_c} C vs exact {exact_c} C"
        );
    }

    /// Canonical copper pin fin efficiency q / (h P L theta_b) matches
    /// tanh(mL)/(mL) = 0.86106 within 0.1%.
    #[test]
    fn pin_fin_efficiency_matches_tanh_ml_over_ml() {
        let p = PinFinParams::default();
        let scene = settled_fin(p);
        let q_sim = scene.network.flow(scene.gauges[0].link).unwrap();
        let q_max = p.convection * PI * p.diameter * p.length * (p.base_c - p.air_c);
        let eta_sim = q_sim / q_max;
        let eta_exact = fin_efficiency(pin_fin_ml(p));
        assert!(
            (eta_exact - 0.86106).abs() / 0.86106 < 1e-4,
            "exact {eta_exact}"
        );
        assert!(
            (eta_sim - 0.86106).abs() / 0.86106 < 1e-3,
            "sim {eta_sim} vs 0.86106"
        );
    }

    /// A 1 m copper pin fin (mL = 7.07) saturates at the infinite-fin heat
    /// flow M = 4.1652 W within 0.1%, with efficiency near 1/(mL).
    #[test]
    fn long_pin_fin_heat_approaches_infinite_fin() {
        let p = PinFinParams {
            length: 1.0,
            ..PinFinParams::default()
        };
        let scene = settled_fin(p);
        let q_sim = scene.network.flow(scene.gauges[0].link).unwrap();
        let tip_c = kelvin_to_celsius(scene.network.temperature(scene.probes[2].node).unwrap());
        let eta = fin_efficiency(pin_fin_ml(p));
        assert!(
            (q_sim - 4.1652).abs() / 4.1652 < 1e-3,
            "sim {q_sim} vs 4.1652 W"
        );
        assert!((tip_c - 25.0).abs() < 0.2, "long-fin tip {tip_c} C");
        assert!((eta - 1.0 / pin_fin_ml(p)).abs() < 1e-5);
    }

    /// Adding the tip-face convection link reproduces Incropera Table 3.4
    /// case A: 2.5591 W and an 84.177 C tip, distinctly above adiabatic.
    #[test]
    fn pin_fin_convective_tip_heat_matches_case_a() {
        let p = PinFinParams {
            tip: FinTip::Convective,
            ..PinFinParams::default()
        };
        let scene = settled_fin(p);
        let q_sim = scene.network.flow(scene.gauges[0].link).unwrap();
        let tip_c = kelvin_to_celsius(scene.network.temperature(scene.probes[2].node).unwrap());
        let q_exact = pin_fin_heat_watts(
            p.diameter,
            p.length,
            p.conductivity,
            p.convection,
            celsius_to_kelvin(p.base_c),
            celsius_to_kelvin(p.air_c),
            FinTip::Convective,
        );
        let tip_exact = kelvin_to_celsius(pin_fin_tip_kelvin(
            p.diameter,
            p.length,
            p.conductivity,
            p.convection,
            celsius_to_kelvin(p.base_c),
            celsius_to_kelvin(p.air_c),
            FinTip::Convective,
        ));
        assert!((q_exact - 2.5591).abs() / 2.5591 < 1e-4, "exact {q_exact}");
        assert!(
            (q_sim - 2.5591).abs() / 2.5591 < 1e-3,
            "sim {q_sim} vs 2.5591 W"
        );
        assert!((tip_exact - 84.177).abs() < 0.005, "exact tip {tip_exact}");
        assert!(
            (tip_c - 84.177).abs() < 0.02,
            "sim tip {tip_c} C vs 84.177 C"
        );
        assert!(
            q_sim > 2.545,
            "convective tip must carry more heat than adiabatic"
        );
    }

    /// Steady-state energy balance: heat entering through the base conduction
    /// link equals the sum of all convection link flows to 1e-9 relative.
    #[test]
    fn pin_fin_base_flow_equals_total_convection() {
        for tip in [FinTip::Adiabatic, FinTip::Convective] {
            let p = PinFinParams {
                tip,
                ..PinFinParams::default()
            };
            let scene = settled_fin(p);
            let q_base = scene.network.flow(scene.gauges[0].link).unwrap();
            let conv_start = p.segments;
            let conv_count = p.segments + usize::from(tip == FinTip::Convective);
            let q_conv: f64 = (conv_start..conv_start + conv_count)
                .map(|i| scene.network.flow(LinkId(i)).unwrap())
                .sum();
            let rel_err = (q_base - q_conv).abs() / q_base.abs();
            assert!(
                rel_err < 1e-9,
                "tip {tip:?}: q_base={q_base}, q_conv={q_conv}, rel_err={rel_err}"
            );
        }
    }

    /// Starting uniformly at ambient 25 C, stepping the copper pin fin for
    /// 5 rho c A_c / (h P) brings the tip within 0.1 K of steady state.
    #[test]
    fn pin_fin_transient_reaches_steady_state_after_five_time_constants() {
        let p = PinFinParams::default();
        let mut scene = pin_fin(p).unwrap();
        let area = 0.25 * PI * p.diameter * p.diameter;
        let perimeter = PI * p.diameter;
        let rho_c = heat_capacity_of_volume("copper", 1.0).unwrap();
        let total_time = 5.0 * rho_c * area / (p.convection * perimeter);
        let dt = 5.0;
        let steps = (total_time / dt) as usize + 1;
        for _ in 0..steps {
            scene.network.try_step(Seconds(dt)).unwrap();
        }
        let tip_transient = scene.network.temperature(scene.probes[2].node).unwrap();
        let steady = settled_fin(p);
        let tip_steady = steady.network.temperature(steady.probes[2].node).unwrap();
        assert!(
            (tip_transient - tip_steady).abs() < 0.1,
            "transient {tip_transient} K vs steady {tip_steady} K after {total_time:.1} s"
        );
    }

    /// Closed-form pin-fin laws handle degenerate parameters, long-fin
    /// asymptotes, reversed temperature gradients, and Taylor-series limits.
    #[test]
    fn pin_fin_analytic_laws_cover_limits_and_edge_cases() {
        let b = celsius_to_kelvin(100.0);
        let a = celsius_to_kelvin(25.0);
        // Zero/negative transport parameters yield zero heat and isothermal base tip.
        assert_eq!(
            pin_fin_heat_watts(0.0, 0.1, 400.0, 25.0, b, a, FinTip::Adiabatic),
            0.0
        );
        assert_eq!(
            pin_fin_heat_watts(0.005, 0.1, 0.0, 25.0, b, a, FinTip::Adiabatic),
            0.0
        );
        assert_eq!(
            pin_fin_heat_watts(0.005, 0.1, 400.0, 0.0, b, a, FinTip::Convective),
            0.0
        );
        assert_eq!(
            pin_fin_tip_kelvin(0.005, 0.1, 400.0, 0.0, b, a, FinTip::Adiabatic),
            b
        );
        // Equal temperatures give zero heat; swapped temperatures negate heat.
        assert_eq!(
            pin_fin_heat_watts(0.005, 0.1, 400.0, 25.0, a, a, FinTip::Adiabatic),
            0.0
        );
        let q_pos = pin_fin_heat_watts(0.005, 0.1, 400.0, 25.0, b, a, FinTip::Adiabatic);
        let q_neg = pin_fin_heat_watts(0.005, 0.1, 400.0, 25.0, a, b, FinTip::Adiabatic);
        assert!((q_pos + q_neg).abs() < 1e-12);
        // Extremely long fin avoids cosh overflow and returns ambient temperature.
        assert_eq!(
            pin_fin_tip_kelvin(0.005, 200.0, 16.0, 100.0, b, a, FinTip::Adiabatic),
            a
        );
        assert_eq!(
            pin_fin_tip_kelvin(0.005, 200.0, 16.0, 100.0, b, a, FinTip::Convective),
            a
        );
        // Fin efficiency limits: eta -> 1 as mL -> 0 and eta -> 1/(mL) for large mL.
        assert_eq!(fin_efficiency(0.0), 1.0);
        assert!((fin_efficiency(1e-8) - 1.0).abs() < 1e-12);
        assert!((fin_efficiency(20.0) - 0.05).abs() < 1e-12);
    }

    /// Axial profile helper matches the base and tip temperatures, clamps
    /// out-of-range coordinates, and handles zero convection or huge mL safely.
    #[test]
    fn pin_fin_profile_and_ml_cover_boundaries_and_degenerates() {
        let p = PinFinParams::default();
        assert!((pin_fin_profile_celsius(p, 0.0) - p.base_c).abs() < 1e-12);
        assert!((pin_fin_profile_celsius(p, -1.0) - p.base_c).abs() < 1e-12);
        assert!((pin_fin_profile_celsius(p, p.length) - 84.496).abs() < 0.005);
        assert!(
            (pin_fin_profile_celsius(p, 2.0 * p.length) - pin_fin_profile_celsius(p, p.length))
                .abs()
                < 1e-12
        );
        // Zero convection yields mL = 0 and isothermal base temperature.
        let insulated = PinFinParams {
            convection: 0.0,
            ..p
        };
        assert_eq!(pin_fin_ml(insulated), 0.0);
        assert_eq!(pin_fin_profile_celsius(insulated, 0.05), p.base_c);
        // Stainless steel long fin stays finite without cosh overflow.
        let long_steel = PinFinParams {
            length: 50.0,
            conductivity: 16.0,
            convection: 100.0,
            ..p
        };
        assert!((pin_fin_profile_celsius(long_steel, 50.0) - p.air_c).abs() < 1e-9);
    }

    /// Parameter validation rejects non-physical pin-fin dimensions, zero
    /// segments, and negative convection while allowing zero convection.
    #[test]
    fn pin_fin_rejects_invalid_parameters_and_allows_zero_convection() {
        let base = PinFinParams::default();
        assert_eq!(
            pin_fin(PinFinParams {
                diameter: 0.0,
                ..base
            })
            .unwrap_err(),
            ThermalError::InvalidParameter("diameter")
        );
        assert_eq!(
            pin_fin(PinFinParams {
                length: -0.1,
                ..base
            })
            .unwrap_err(),
            ThermalError::InvalidParameter("length")
        );
        assert_eq!(
            pin_fin(PinFinParams {
                conductivity: f64::NAN,
                ..base
            })
            .unwrap_err(),
            ThermalError::InvalidParameter("conductivity")
        );
        assert_eq!(
            pin_fin(PinFinParams {
                convection: -5.0,
                ..base
            })
            .unwrap_err(),
            ThermalError::InvalidParameter("convection coefficient")
        );
        assert_eq!(
            pin_fin(PinFinParams {
                segments: 0,
                ..base
            })
            .unwrap_err(),
            ThermalError::InvalidParameter("segments")
        );
        // Zero convection is valid: steady state is isothermal at base_c with 0 W flow.
        let iso = settled_fin(PinFinParams {
            convection: 0.0,
            segments: 8,
            ..base
        });
        assert!((iso.network.flow(iso.gauges[0].link).unwrap()).abs() < 1e-12);
        let tip_c = kelvin_to_celsius(iso.network.temperature(iso.probes[2].node).unwrap());
        assert!((tip_c - base.base_c).abs() < 1e-9);
    }
}
