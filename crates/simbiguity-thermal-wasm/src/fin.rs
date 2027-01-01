//! Cooling-fin chart series, axial profile sampling, and JSON readouts for
//! [`Kind::Fin`].

use std::string::String;
#[cfg(test)]
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_plot::json::push_fixed;
use simbiguity_plot::{Axes, Series};
use simbiguity_thermal::scenes::{pin_fin_ml, pin_fin_profile_celsius};
use simbiguity_thermal::{fin_efficiency, kelvin_to_celsius};

use crate::view::Kind;
use crate::View;

/// Simulated and closed-form steady metrics for a cooling pin fin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FinMetrics {
    /// Heat flow entering the base link of the thermal network, W.
    pub sim_heat: f64,
    /// Closed-form heat flow `q_f`, W.
    pub formula_heat: f64,
    /// Simulated tip segment temperature, °C.
    pub sim_tip_c: f64,
    /// Closed-form tip temperature, °C.
    pub formula_tip_c: f64,
    /// Simulated fin efficiency `q_sim / (h·P·L·θ_b)`.
    pub sim_eta: f64,
    /// Closed-form adiabatic fin efficiency `tanh(mL)/(mL)`.
    pub formula_eta: f64,
    /// Dimensionless fin parameter `mL`.
    pub m_l: f64,
}

/// Builds the axial-profile chart axes (`0..length_mm` across, fin °C up).
pub(crate) fn fin_axes(length_mm: f64, width: f64, height: f64) -> Axes {
    let (y_min, y_max) = Kind::Fin.celsius_range();
    Axes {
        x_min: 0.0,
        x_max: length_mm,
        y_min,
        y_max,
        px_x: 0.0,
        px_y: 0.0,
        px_w: width,
        px_h: height,
    }
}

/// Builds `(simulated, exact)` axial temperature curves along the cooling fin,
/// with distance in mm and temperature in °C.
pub(crate) fn fin_series(view: &View) -> (Series, Series) {
    let p = view.fin_params();
    let len_mm = p.length * 1000.0;
    let n = p.segments;
    let dx_mm = len_mm / n as f64;
    let mut sim = Series::new(n + 2);
    sim.push(0.0, p.base_c);
    let temps = &view.scene().network.state().temperatures;
    for i in 0..n {
        let t_c = temps.get(2 + i).map_or(p.air_c, |&k| kelvin_to_celsius(k));
        sim.push((i as f64 + 0.5) * dx_mm, t_c);
    }
    let mut exact = Series::new(101);
    for i in 0..=100 {
        let frac = i as f64 / 100.0;
        exact.push(frac * len_mm, pin_fin_profile_celsius(p, frac * p.length));
    }
    (sim, exact)
}

/// Computes simulated vs closed-form steady cooling-fin metrics for `view`.
pub(crate) fn fin_metrics(view: &View) -> FinMetrics {
    let p = view.fin_params();
    let m_l = pin_fin_ml(p);
    let formula_eta = fin_efficiency(m_l);
    let q_max = p.convection * core::f64::consts::PI * p.diameter * p.length * (p.base_c - p.air_c);
    let formula_heat = formula_eta * q_max;
    let formula_tip_c = pin_fin_profile_celsius(p, p.length);

    let scene = view.scene();
    let sim_heat = scene
        .gauges
        .first()
        .and_then(|g| scene.network.flow(g.link).ok())
        .unwrap_or(0.0);
    let sim_tip_c = scene
        .probes
        .last()
        .map_or(p.air_c, |pr| view.celsius(pr.node));
    let sim_eta = if q_max > 0.0 { sim_heat / q_max } else { 1.0 };

    FinMetrics {
        sim_heat,
        formula_heat,
        sim_tip_c,
        formula_tip_c,
        sim_eta,
        formula_eta,
        m_l,
    }
}

/// Returns the `i`-th of `intervals + 1` axial temperatures (°C) from base
/// (`i = 0`) to tip (`i = intervals`).
fn fin_sample_celsius(view: &View, i: usize, intervals: usize) -> f64 {
    let p = view.fin_params();
    if i == 0 || intervals == 0 {
        return p.base_c;
    }
    let n = p.segments;
    let idx = ((i * n).saturating_sub(1) / intervals).min(n.saturating_sub(1));
    view.scene()
        .network
        .state()
        .temperatures
        .get(2 + idx)
        .map_or(p.air_c, |&k| kelvin_to_celsius(k))
}

/// Samples `intervals + 1` temperatures (°C) from base (`0`) to tip (`L`)
/// across the cooling fin's network nodes.
#[cfg(test)]
pub(crate) fn fin_profile_samples(view: &View, intervals: usize) -> Vec<f64> {
    (0..=intervals)
        .map(|i| fin_sample_celsius(view, i, intervals))
        .collect()
}

/// Appends the cooling-fin comparison object (simulated vs closed-form heat
/// flow, tip temperature, efficiency and a 25-point axial temperature strip).
pub(crate) fn write_fin_readouts(view: &View, out: &mut String) {
    let p = view.fin_params();
    let m = fin_metrics(view);
    let fields: [(&str, f64, u32, &str); 10] = [
        ("lengthMm", p.length * 1000.0, 0, ""),
        ("convection", p.convection, 0, ""),
        ("conductivity", p.conductivity, 0, ""),
        ("simHeat", m.sim_heat, 2, " W"),
        ("formulaHeat", m.formula_heat, 2, " W"),
        ("simTip", m.sim_tip_c, 1, " °C"),
        ("formulaTip", m.formula_tip_c, 1, " °C"),
        ("simEfficiency", m.sim_eta, 2, ""),
        ("formulaEfficiency", m.formula_eta, 2, ""),
        ("mL", m.m_l, 2, ""),
    ];
    out.push('{');
    for &(key, val, dec, suffix) in &fields {
        out.push('"');
        out.push_str(key);
        out.push_str("\":\"");
        push_fixed(out, val, dec);
        out.push_str(suffix);
        out.push_str("\",");
    }
    out.push_str("\"profile\":[");
    for i in 0..=24 {
        if i > 0 {
            out.push(',');
        }
        push_fixed(out, fin_sample_celsius(view, i, 24), 1);
    }
    out.push_str("]}");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Axial chart axes span 0 to the fin's length in mm across the canvas
    /// and use Kind::Fin's vertical temperature range.
    #[test]
    fn fin_axes_span_length_mm_and_fin_celsius_range() {
        let axes = fin_axes(250.0, 800.0, 300.0);
        assert_eq!((axes.x_min, axes.x_max), (0.0, 250.0));
        assert_eq!((axes.y_min, axes.y_max), Kind::Fin.celsius_range());
        assert_eq!((axes.px_w, axes.px_h), (800.0, 300.0));
    }

    /// Simulated and closed-form metrics match for the canonical copper fin,
    /// saturate at 4.17 W for a 1 m rod, and drop the tip near air for steel.
    #[test]
    fn fin_metrics_match_canonical_long_and_steel_cases() {
        let mut view = View::new(Kind::Fin).unwrap();
        let copper = fin_metrics(&view);
        assert!((copper.sim_heat - 2.536).abs() < 0.005);
        assert!((copper.formula_heat - 2.536).abs() < 0.005);
        assert!((copper.sim_tip_c - 84.5).abs() < 0.05);
        assert!((copper.sim_eta - 0.861).abs() < 0.005);

        view.set_fin_params(1.0, 25.0, 400.0).unwrap();
        let long = fin_metrics(&view);
        assert!((long.sim_heat - 4.165).abs() < 0.01);
        assert!((long.sim_eta - 0.141).abs() < 0.005);

        view.set_fin_params(0.1, 25.0, 16.0).unwrap();
        let steel = fin_metrics(&view);
        assert!(steel.sim_tip_c < 35.0, "steel tip {}", steel.sim_tip_c);
        assert!(steel.sim_heat < 1.0, "steel heat {}", steel.sim_heat);
    }

    /// The axial profile strip starts at the 100 C base, drops monotonically
    /// toward the tip, and produces both simulated and exact chart series.
    #[test]
    fn fin_profile_samples_and_series_decrease_along_the_rod() {
        let view = View::new(Kind::Fin).unwrap();
        let samples = fin_profile_samples(&view, 24);
        assert_eq!(samples.len(), 25);
        assert!((samples[0] - 100.0).abs() < 1e-9);
        assert!((samples[24] - 84.5).abs() < 0.1);
        for w in samples.windows(2) {
            assert!(w[0] >= w[1], "non-monotonic profile: {} < {}", w[0], w[1]);
        }
        let (sim, exact) = fin_series(&view);
        assert_eq!(sim.iter().count(), 201);
        assert_eq!(exact.iter().count(), 101);
    }

    /// Serialized fin readouts include formatted network and formula values
    /// plus the 25-point profile array.
    #[test]
    fn write_fin_readouts_formats_comparison_and_profile_json() {
        let view = View::new(Kind::Fin).unwrap();
        let mut out = String::new();
        write_fin_readouts(&view, &mut out);
        assert!(out.contains("\"simHeat\":\"2.54 W\""), "{out}");
        assert!(out.contains("\"formulaHeat\":\"2.54 W\""), "{out}");
        assert!(out.contains("\"simTip\":\"84.5 °C\""), "{out}");
        assert!(out.contains("\"formulaTip\":\"84.5 °C\""), "{out}");
        assert!(out.contains("\"simEfficiency\":\"0.86\""), "{out}");
        assert!(out.contains("\"mL\":\"0.71\""), "{out}");
        assert!(out.contains("\"profile\":[100.0,"), "{out}");
    }
}
