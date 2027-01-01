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
 * Formats the solver step readout with active thread count and cross-origin
 * isolation fallback reason:
 * - multi-threaded: `"8 threads · step 7.90 ms"`
 * - non-isolated: `"1 thread (page not cross-origin isolated) · step 20.2 ms"`
 *   (or `"1 thread (page not cross-origin isolated)"` before the first step)
 * - `?mt=0`: `"1 thread (?mt=0) · step 20.2 ms"`
 * - isolated single-thread: `"1 thread · step 20.2 ms"`
 * @param {{ stepMs?: number | null, threads?: number, isolated?: boolean, mtDisabled?: boolean }} info
 */
export function formatStepReadout({ stepMs = null, threads = 1, isolated = true, mtDisabled = false } = {}) {
  const n = Number.isFinite(threads) && threads >= 1 ? Math.floor(threads) : 1;
  const hasStep = Number.isFinite(stepMs) && stepMs >= 0;
  const stepText = hasStep ? ` · step ${formatStepMs(stepMs)}` : "";
  if (n > 1) {
    return `${n} threads${stepText}`;
  }
  if (mtDisabled) {
    return `1 thread (?mt=0)${stepText}`;
  }
  if (isolated === false) {
    return `1 thread (page not cross-origin isolated)${stepText}`;
  }
  return `1 thread${stepText}`;
}

/**
 * Williamson (1996) universal Strouhal–Reynolds fit for laminar cylinder
 * shedding (`49 < Re < 178`), returning `null` below shedding onset (`Re < 47`).
 * @param {number} re
 */
export function williamsonStrouhal(re) {
  if (!Number.isFinite(re) || re < 47) return null;
  return -3.3265 / re + 0.1816 + 1.6e-4 * re;
}

/**
 * Formats live Cylinder wake Strouhal readouts beside Williamson's fit.
 * @param {{ reynolds: number, strouhal?: number, williamsonStrouhal?: number }} r
 */
export function cylinderReadoutText(r) {
  const re = Number(r.reynolds);
  const steady = Number.isFinite(re) && re < 47;
  const refSt = Number.isFinite(r.williamsonStrouhal) && r.williamsonStrouhal > 0
    ? r.williamsonStrouhal
    : williamsonStrouhal(re);
  const measured = Number.isFinite(r.strouhal) && r.strouhal > 0
    ? r.strouhal.toFixed(3)
    : steady
      ? "steady"
      : "measuring…";
  const williamson = steady || refSt === null ? "steady (Re < 47)" : refSt.toFixed(3);
  return { strouhal: measured, williamson };
}

/**
 * The readouts for whichever view is showing: the liquid views have their
 * own numbers (see `poolReadoutText`), the air views share `readoutText`.
 * @param {string} view
 * @param {object} r the session's readouts
 * @param {boolean} pool whether `view` is a liquid view
 * @param {number | null} smoke0 the tank's starting dye, for "kept"
 * @param {{
 *   iterations?: number | null,
 *   stepMs?: number | null,
 *   threads?: number,
 *   isolated?: boolean,
 *   mtDisabled?: boolean,
 * } | null} perf optional solver timing, iterations, and thread metadata
 */
export function readoutTextFor(view, r, pool, smoke0 = null, perf = null) {
  const isCylinder = view === "tank" && Number.isFinite(r.reynolds) && r.reynolds > 0;
  const base = pool ? poolReadoutText(r, view) : readoutText(r, isCylinder ? null : smoke0);
  if (isCylinder) Object.assign(base, cylinderReadoutText(r));
  if (perf) {
    if (Number.isFinite(perf.iterations)) base.iterations = `${perf.iterations}`;
    if (perf.threads !== undefined) {
      base.stepMs = formatStepReadout({
        stepMs: perf.stepMs,
        threads: perf.threads,
        isolated: perf.isolated,
        mtDisabled: perf.mtDisabled,
      });
    } else if (perf.stepMs !== undefined) {
      base.stepMs = formatStepMs(perf.stepMs);
    }
  }
  return base;
}
