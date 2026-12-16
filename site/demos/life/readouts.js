// readouts.js — formats live ecology and Mendelian genetics readouts and
// updates the sidebar, Punnett square, and offspring bloom preview.

/**
 * Formats bridge readouts into key/value rows for the sidebar panel. Pure.
 * @param {Record<string, any>} r
 * @param {string} scene
 */
export function formatReadoutRows(r, scene) {
  if (scene === "cycles") {
    return [
      ["Model", "2-species Lotka–Volterra (RK4)"],
      ["Prey x(t)", Number(r.prey).toFixed(2)],
      ["Predators y(t)", Number(r.predators).toFixed(2)],
      ["Equilibrium (x*, y*)", `(${Number(r.eq_prey).toFixed(2)}, ${Number(r.eq_predators).toFixed(2)})`],
      ["Small-cycle period 2π/√(αγ)", `${Number(r.period).toFixed(3)} t`],
      ["Invariant V(x, y)", Number(r.invariant).toFixed(5)],
      ["Relative drift |ΔV/V₀|", String(r.invariant_drift)],
      ["Rates (α, β, δ, γ)", `${r.alpha}, ${r.beta}, ${r.delta}, ${r.gamma}`],
    ];
  }
  if (scene === "garden") {
    const aliveText = r.all_alive
      ? "All 3 species survive (≥ 1)"
      : [
          r.aphids_extinct ? "aphids extinct" : null,
          r.ladybirds_extinct ? "ladybirds extinct" : null,
          r.birds_extinct ? "birds extinct" : null,
        ].filter(Boolean).join(", ");
    return [
      ["Season status", String(r.status)],
      ["Trophic survival", aliveText],
      ["Start (A₀ / L₀ / B₀)", `${r.start_aphids} / ${r.start_ladybirds} / ${r.start_birds}`],
      ["Day 90 Aphids", `${Number(r.aphids).toFixed(0)} (peak ${Number(r.peak_aphids).toFixed(0)})`],
      ["Day 90 Ladybirds", r.ladybirds_extinct ? "0 (EXTINCT)" : Number(r.ladybirds).toFixed(1)],
      ["Day 90 Birds", r.birds_extinct ? "0 (EXTINCT)" : Number(r.birds).toFixed(1)],
      ["Coexistence target", `${r.eq_aphids} / ${r.eq_ladybirds} / ${r.eq_birds}`],
      ["Carrying capacity K", "2 000 aphids"],
    ];
  }
  if (scene === "daisyworld") {
    const delta = Number(r.cooling_delta_c ?? 0);
    const deltaSign = delta > 0 ? "+" : "";
    const bPct = (Number(r.black_coverage ?? 0) * 100).toFixed(1);
    const wPct = (Number(r.white_coverage ?? 0) * 100).toFixed(1);
    const barePct = (Number(r.bare_ground ?? 1) * 100).toFixed(1);
    return [
      ["Star luminosity L", `${Number(r.luminosity).toFixed(2)}× S₀ (917 W/m²)`],
      ["Planet temperature", `${Number(r.planet_temp_c).toFixed(1)} °C (${Number(r.planet_temp_k).toFixed(1)} K)`],
      ["Lifeless bare planet", `${Number(r.bare_temp_c).toFixed(1)} °C (${Number(r.bare_temp_k).toFixed(1)} K)`],
      ["Biological feedback ΔT", `${deltaSign}${delta.toFixed(1)} K`],
      ["Planetary albedo Aₚ", Number(r.planetary_albedo).toFixed(3)],
      ["Black / White / Bare", `${bPct}% / ${wPct}% / ${barePct}%`],
      ["Viable star range", `L = ${Number(r.viable_l_min).toFixed(2)} → ${Number(r.viable_l_max).toFixed(2)}`],
      ["Viable temp spread", `${Number(r.sweep_temp_spread_k).toFixed(1)} K (optimum 22.5 °C)`],
    ];
  }
  if (scene === "spatial") {
    const baseRows = [
      ["Landscape preset", String(r.preset || "invasion")],
      ["Time t", `${Number(r.time ?? 0).toFixed(1)} (${r.grid_nx ?? 64}×${r.grid_nz ?? 64} grid)`],
      ["Spatial prey (rabbits)", `mean ${Number(r.mean_prey ?? 0).toFixed(3)} · total ${Number(r.total_prey ?? 0).toFixed(0)}`],
      ["Spatial predators (foxes)", `mean ${Number(r.mean_predators ?? 0).toFixed(3)} · total ${Number(r.total_predators ?? 0).toFixed(0)}`],
      ["Point-model baseline", `prey ${Number(r.point_prey ?? 0).toFixed(3)} · pred ${Number(r.point_predators ?? 0).toFixed(3)}`],
      ["Central valley rabbits", `${Number(r.valley_prey ?? 0).toFixed(1)} individuals`],
    ];
    if (r.preset === "invasion") {
      baseRows.push(["Wave speed vs 2√(rD)", `${Number(r.measured_wave_speed ?? 0).toFixed(2)} vs ${Number(r.expected_wave_speed ?? 0).toFixed(2)}`]);
    } else if (r.preset === "refuge") {
      baseRows.push(["Refuge rescue ratio", `${Number(r.refuge_ratio ?? 1).toFixed(2)}× min prey (${Number(r.refuge_pct ?? 0).toFixed(1)}% area)`]);
    } else if (r.preset === "migration") {
      baseRows.push(["Herd vs grazing latitude", `z = ${Number(r.herd_z ?? 0).toFixed(1)} vs ${Number(r.grazing_z ?? 0).toFixed(1)}`]);
    } else {
      baseRows.push(["Diffusion / Advection", `D = ${Number(r.diffusion ?? 0).toFixed(2)} · χ = ${Number(r.advection ?? 0).toFixed(2)}`]);
    }
    baseRows.push(["Demographic noise", r.stochastic ? "On (PCG32 seeded)" : "Off (deterministic)"]);
    return baseRows;
  }

  const isMendel1866 = Number(r.cross_mode) === 3;
  const modeLabel = isMendel1866
    ? "Mendel 1866 F2 (historical)"
    : Number(r.cross_mode) === 2
      ? "Dihybrid (2 unlinked genes)"
      : Number(r.cross_mode) === 1
        ? "Monohybrid (complete dominance)"
        : "Breeding vines (incomplete dominance)";

  return [
    ["Cross mode", modeLabel],
    ["Parent 1", `${r.parent_a} (${r.parent_a_label})`],
    ["Parent 2", `${r.parent_b} (${r.parent_b_label})`],
    ["Offspring counted N", Number(r.total).toLocaleString("en-US")],
    [scene === "vines" ? "Cerulean blue blooms (bb)" : "Recessive count", String(r.recessive_count)],
    ["Pearson χ²", Number(r.chi_squared).toFixed(3)],
    [
      "Mendel 1866 (5474 : 1850)",
      `χ² = ${Number(r.mendel_1866?.chi_squared ?? 0.263).toFixed(3)} (3 : 1)`,
    ],
    ["Seed", isMendel1866 ? "1866 paper" : `PCG32 #${r.seed}`],
  ];
}

/**
 * Computes the status banner visibility, message, and visual tone. Pure.
 * @param {Record<string, any>} r
 * @param {string} scene
 */
export function formatStatusBadge(r, scene) {
  if (scene === "garden") {
    return {
      hidden: false,
      text: String(r.status),
      tone: r.all_alive && r.peak_aphids < 1500 ? "ok" : "warn",
    };
  }
  if (scene === "vines") {
    return {
      hidden: false,
      text:
        r.recessive_count > 0
          ? `Raised ${r.recessive_count} cerulean blue (bb) bloom${r.recessive_count === 1 ? "" : "s"} out of ${r.total} offspring (χ² = ${Number(r.chi_squared).toFixed(3)})`
          : `No blue (bb) bloom in this batch of ${r.total} — cross two carriers (Bb × Bb) or grow another batch`,
      tone: r.recessive_count > 0 ? "blue" : "warn",
    };
  }
  if (scene === "mendel") {
    return {
      hidden: false,
      text: `Pearson goodness-of-fit χ² = ${Number(r.chi_squared).toFixed(3)} against exact Punnett ratios`,
      tone: "ok",
    };
  }
  if (scene === "daisyworld") {
    const alive = !r.lifeless && Number(r.total_coverage ?? 0) > 0.01;
    return {
      hidden: false,
      text: String(r.status || ""),
      tone: alive ? "ok" : "warn",
    };
  }
  if (scene === "spatial") {
    const ok = Number(r.total_prey ?? 0) > 1.0;
    return {
      hidden: false,
      text: String(r.status || ""),
      tone: ok ? (r.preset === "refuge" ? "blue" : "ok") : "warn",
    };
  }
  return { hidden: true, text: "", tone: "" };
}

/** Renders the sidebar readout rows and top status badge into `doc`. */
export function writeReadouts(doc, r, scene) {
  const list = doc.getElementById("readout-rows");
  const rows = formatReadoutRows(r, scene);
  list.innerHTML = rows
    .map(([k, v]) => `<div class="row"><span>${k}</span><b>${v}</b></div>`)
    .join("");

  const badge = doc.getElementById("status-badge");
  const status = formatStatusBadge(r, scene);
  badge.hidden = status.hidden;
  if (!status.hidden) {
    badge.textContent = status.text;
    badge.dataset.tone = status.tone;
  }
}
