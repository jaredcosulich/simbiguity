// format.js — turns the engine's readouts into the words on the page. Pure.

/** A number like 3.2e-9 as "3.2 × 10⁻⁹". */
export function scientific(x) {
  if (!Number.isFinite(x)) return "–";
  if (x === 0) return "0";
  const exp = Math.floor(Math.log10(Math.abs(x)));
  if (exp >= -2 && exp <= 3) return x.toFixed(Math.max(0, 2 - exp));
  const mant = x / 10 ** exp;
  const sup = String(exp).replace(/-/g, "⁻").replace(/\d/g, (d) => "⁰¹²³⁴⁵⁶⁷⁸⁹"[d]);
  return `${mant.toFixed(1)} × 10${sup}`;
}

/**
 * The readouts as labelled strings.
 * @param {{ time: number, iterations: number, divergence: number, smoke: number, fastest: number }} r
 * @param {number | null} smoke0 the dye total at the start (tank only), for the "kept" percentage
 */
export function readoutText(r, smoke0 = null) {
  const out = {
    time: `${r.time.toFixed(1)} s`,
    iterations: `${r.iterations}`,
    divergence: `${scientific(r.divergence)} /s`,
    fastest: `${r.fastest.toFixed(2)} m/s`,
  };
  if (smoke0) out.kept = `${((100 * r.smoke) / smoke0).toFixed(1)} %`;
  return out;
}

/**
 * A liquid view's readouts as labelled strings.
 * @param {{ time: number, litres: number, level: number, jet: number, torricelli: number, fastest: number }} r
 * @param {string} view "fill", "drain" or "ripple": the level means a depth, a head above the hole, or a rise above the still pond
 */
export function poolReadoutText(r, view) {
  const cm = (m) => `${(100 * m).toFixed(1)} cm`;
  return {
    time: `${r.time.toFixed(1)} s`,
    fastest: `${r.fastest.toFixed(2)} m/s`,
    litres: `${r.litres.toFixed(2)} L`,
    level: view === "ripple" ? `${r.level >= 0 ? "+" : "−"}${cm(Math.abs(r.level))}` : cm(r.level),
    jet: r.jet > 0 ? `${r.jet.toFixed(2)} m/s` : "–",
    torricelli: `${r.torricelli.toFixed(2)} m/s`,
  };
}

/**
 * Formats a step duration in milliseconds for the solver readout.
 * @param {number | null | undefined} ms
 */
export function formatStepMs(ms) {
  if (!Number.isFinite(ms) || ms < 0) return "–";
  return ms < 10 ? `${ms.toFixed(2)} ms` : `${ms.toFixed(1)} ms`;
}

/**
 * The readouts for whichever view is showing: the liquid views have their
 * own numbers (see `poolReadoutText`), the air views share `readoutText`.
 * @param {string} view
 * @param {object} r the session's readouts
 * @param {boolean} pool whether `view` is a liquid view
 * @param {number | null} smoke0 the tank's starting dye, for "kept"
 * @param {{ iterations?: number | null, stepMs?: number | null } | null} perf optional solver timing and iterations
 */
export function readoutTextFor(view, r, pool, smoke0 = null, perf = null) {
  const base = pool ? poolReadoutText(r, view) : readoutText(r, smoke0);
  if (perf) {
    if (Number.isFinite(perf.iterations)) base.iterations = `${perf.iterations}`;
    if (perf.stepMs !== undefined) base.stepMs = formatStepMs(perf.stepMs);
  }
  return base;
}
