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
