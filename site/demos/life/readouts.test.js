import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { formatReadoutRows, formatStatusBadge, writeReadouts } from "./readouts.js";

describe("formatReadoutRows", () => {
  // Cycles readouts format prey, predators, equilibrium, period, invariant, and rates.
  it("formats Lotka-Volterra readout rows", () => {
    const rows = formatReadoutRows(
      {
        prey: 6.0,
        predators: 1.8,
        eq_prey: 4.0,
        eq_predators: 2.75,
        period: 9.472,
        invariant: 1.23456,
        invariant_drift: "1.2e-10",
        alpha: 1.1,
        beta: 0.4,
        delta: 0.1,
        gamma: 0.4,
      },
      "cycles",
    );
    assert.equal(rows.length, 8);
    assert.equal(rows[1][1], "6.00");
    assert.equal(rows[3][1], "(4.00, 2.75)");
    assert.equal(rows[4][1], "9.472 t");
  });

  // Garden readouts distinguish thriving survival from extinct trophic levels.
  it("formats garden survival and extinction rows", () => {
    const alive = formatReadoutRows(
      {
        status: "Thriving",
        all_alive: true,
        aphids_extinct: false,
        ladybirds_extinct: false,
        birds_extinct: false,
        start_aphids: 520,
        start_ladybirds: 32,
        start_birds: 4,
        aphids: 580,
        peak_aphids: 710,
        ladybirds: 34.5,
        birds: 4.1,
        eq_aphids: 600,
        eq_ladybirds: 35,
        eq_birds: 4,
      },
      "garden",
    );
    assert.ok(alive[1][1].includes("All 3 species survive"));

    const extinct = formatReadoutRows(
      {
        status: "Collapsed",
        all_alive: false,
        aphids_extinct: false,
        ladybirds_extinct: true,
        birds_extinct: true,
        start_aphids: 520,
        start_ladybirds: 24,
        start_birds: 22,
        aphids: 1990,
        peak_aphids: 1995,
        ladybirds: 0,
        birds: 0,
        eq_aphids: 600,
        eq_ladybirds: 35,
        eq_birds: 4,
      },
      "garden",
    );
    assert.equal(extinct[1][1], "ladybirds extinct, birds extinct");
    assert.equal(extinct[4][1], "0 (EXTINCT)");
    assert.equal(extinct[5][1], "0 (EXTINCT)");
  });

  // Cross readouts label all four cross modes and format chi-squared and seed text.
  it("formats vines monohybrid dihybrid and historical mendel rows", () => {
    const base = {
      parent_a: "Bb",
      parent_a_label: "violet-pink",
      parent_b: "Bb",
      parent_b_label: "violet-pink",
      total: 20,
      recessive_count: 4,
      chi_squared: 0.4,
      mendel_1866: { chi_squared: 0.263 },
      seed: 42,
    };
    assert.ok(formatReadoutRows({ ...base, cross_mode: 0 }, "vines")[0][1].includes("Breeding vines"));
    assert.ok(formatReadoutRows({ ...base, cross_mode: 1 }, "mendel")[0][1].includes("Monohybrid"));
    assert.ok(formatReadoutRows({ ...base, cross_mode: 2 }, "mendel")[0][1].includes("Dihybrid"));
    const hist = formatReadoutRows({ ...base, cross_mode: 3, total: 7324 }, "mendel");
    assert.ok(hist[0][1].includes("Mendel 1866"));
    assert.equal(hist[7][1], "1866 paper");
  });

  // Daisyworld readouts format luminosity, temperatures, feedback delta, albedo, coverage percentages, and viable span.
  it("formats daisyworld climate regulation readout rows", () => {
    const rows = formatReadoutRows(
      {
        luminosity: 1.0,
        planet_temp_c: 22.5,
        planet_temp_k: 295.65,
        bare_temp_c: 26.7,
        bare_temp_k: 299.87,
        cooling_delta_c: -4.2,
        planetary_albedo: 0.556,
        black_coverage: 0.25,
        white_coverage: 0.45,
        bare_ground: 0.3,
        viable_l_min: 0.71,
        viable_l_max: 1.56,
        sweep_temp_spread_k: 10.5,
      },
      "daisyworld",
    );
    assert.equal(rows.length, 8);
    assert.ok(rows[0][1].includes("1.00"));
    assert.ok(rows[1][1].includes("22.5 °C"));
    assert.equal(rows[3][1], "-4.2 K");
    assert.equal(rows[5][1], "25.0% / 45.0% / 30.0%");
    assert.ok(rows[6][1].includes("0.71"));

    const warming = formatReadoutRows(
      {
        luminosity: 0.72,
        planet_temp_c: 20.1,
        planet_temp_k: 293.25,
        bare_temp_c: 3.0,
        bare_temp_k: 276.15,
        cooling_delta_c: 17.1,
        planetary_albedo: 0.35,
        black_coverage: 0.6,
        white_coverage: 0.0,
        bare_ground: 0.4,
        viable_l_min: 0.71,
        viable_l_max: 1.56,
        sweep_temp_spread_k: 10.5,
      },
      "daisyworld",
    );
    assert.equal(warming[3][1], "+17.1 K");
  });
});

describe("formatStatusBadge", () => {
  // Status badges hide on cycles and pick ok warn or blue tones for garden vines mendel and daisyworld.
  it("computes badge visibility text and tone for each scene", () => {
    assert.equal(formatStatusBadge({}, "cycles").hidden, true);
    assert.equal(formatStatusBadge({ status: "OK", all_alive: true, peak_aphids: 900 }, "garden").tone, "ok");
    assert.equal(formatStatusBadge({ status: "Warn", all_alive: false, peak_aphids: 1900 }, "garden").tone, "warn");

    const blueOne = formatStatusBadge({ recessive_count: 1, total: 20, chi_squared: 0.2 }, "vines");
    assert.equal(blueOne.tone, "blue");
    assert.ok(blueOne.text.includes("1 cerulean blue (bb) bloom "));

    const blueZero = formatStatusBadge({ recessive_count: 0, total: 20, chi_squared: 1.0 }, "vines");
    assert.equal(blueZero.tone, "warn");

    const mendel = formatStatusBadge({ chi_squared: 0.263 }, "mendel");
    assert.equal(mendel.tone, "ok");
    assert.ok(mendel.text.includes("0.263"));

    const daisyOk = formatStatusBadge(
      { status: "Self-regulating", lifeless: false, total_coverage: 0.6 },
      "daisyworld",
    );
    assert.equal(daisyOk.tone, "ok");
    assert.equal(daisyOk.hidden, false);

    const daisyBare = formatStatusBadge(
      { status: "Lifeless", lifeless: true, total_coverage: 0.0 },
      "daisyworld",
    );
    assert.equal(daisyBare.tone, "warn");
  });
});

describe("writeReadouts", () => {
  // Writing readouts populates sidebar HTML rows and updates status badge visibility and tone.
  it("renders sidebar rows and status badge into document elements", () => {
    const rowsEl = { innerHTML: "" };
    const badgeEl = { hidden: true, textContent: "", dataset: {} };
    const doc = {
      getElementById: (id) => (id === "readout-rows" ? rowsEl : badgeEl),
    };

    writeReadouts(
      doc,
      {
        cross_mode: 3,
        parent_a: "Rr",
        parent_a_label: "round",
        parent_b: "Rr",
        parent_b_label: "round",
        total: 7324,
        recessive_count: 1850,
        chi_squared: 0.263,
        mendel_1866: { chi_squared: 0.263 },
        seed: 42,
      },
      "mendel",
    );
    assert.ok(rowsEl.innerHTML.includes("7,324"));
    assert.equal(badgeEl.hidden, false);
    assert.equal(badgeEl.dataset.tone, "ok");
  });
});
