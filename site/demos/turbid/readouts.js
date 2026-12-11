// Pure readout and control-label formatters for the turbid media demo.

export function formatControlLabels(state) {
  return {
    "slab-rho-val": `${state.rhoMm.toFixed(0)} mm`,
    "slab-mua-val": `${state.muA.toFixed(3)} mm⁻¹`,
    "slab-musp-val": `${state.muSPrime.toFixed(2)} mm⁻¹`,
    "head-hbo2-val": `${state.brainDeltaHbo2 >= 0 ? "+" : ""}${state.brainDeltaHbo2.toFixed(1)} µM`,
    "head-hbr-val": `${state.brainDeltaHbr >= 0 ? "+" : ""}${state.brainDeltaHbr.toFixed(1)} µM`,
    "head-scalp-val": `+${state.scalpDeltaHbt.toFixed(1)} µM`,
    "head-rho-val": `${state.longRhoMm.toFixed(0)} mm`,
    "hand-thick-val": `${state.thicknessMm.toFixed(0)} mm`,
    "hand-oxy-val": `${Math.round(state.oxygenation * 100)}%`,
    "hand-mel-val": `${Math.round(state.melanin * 100)}%`,
  };
}

export function formatSlabReadouts(summary) {
  return [
    ["μ_eff", `${summary.muEff.toFixed(4)} mm⁻¹`],
    ["Penetration depth δ", `${summary.penetrationDepthMm.toFixed(2)} mm`],
    ["DPF(ρ)", `${summary.dpf.toFixed(2)}`],
    ["Mean path ⟨L⟩", `${summary.meanPathMm.toFixed(1)} mm`],
    ["R_d(ρ)", `${summary.dipoleReflectanceAtRho.toExponential(2)} mm⁻²`],
    ["Total reflectance", `${(summary.mcTotalReflectance * 100).toFixed(1)}%`],
  ];
}

export function formatHeadReadouts(summary) {
  return [
    ["Isosbestic point", `${summary.isosbesticNm.toFixed(1)} nm`],
    ["Short 8 mm scalp+skull", `${(summary.shortScalpSkullFraction * 100).toFixed(1)}%`],
    [
      "Raw long ΔHbO₂ / ΔHbR",
      `${summary.rawDeltaHbo2Um.toFixed(2)} / ${summary.rawDeltaHbrUm.toFixed(2)} µM`,
    ],
    [
      "Clean MBLL ΔHbO₂ / ΔHbR",
      `${summary.cleanDeltaHbo2Um.toFixed(2)} / ${summary.cleanDeltaHbrUm.toFixed(2)} µM`,
    ],
  ];
}

export function formatHandReadouts(data) {
  const [trR, trG, trB] = data.summary.transmittanceRgb;
  const ratio = trB > 1e-9 ? `${Math.round(trR / trB).toLocaleString("en-US")}×` : "> 10,000×";
  const skinMfp = data.materials[2]?.meanFreePathMm?.[0] ?? 0;
  return [
    ["Finger red transmittance", `${(trR * 100).toFixed(2)}%`],
    ["Green transmittance", `${(trG * 100).toFixed(3)}%`],
    ["Blue transmittance", `${(trB * 100).toFixed(4)}%`],
    ["Red / Blue ratio", ratio],
    ["Skin red ℓ_d (Jensen)", `${skinMfp.toFixed(2)} mm`],
  ];
}

export function renderReadoutsHtml(pairs) {
  return pairs.map(([k, v]) => `<span>${k}:<strong>${v}</strong></span>`).join("");
}
