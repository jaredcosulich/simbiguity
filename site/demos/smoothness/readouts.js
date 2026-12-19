// readouts.js — words for the Smoothness demo's numbers. Pure except
// `writeReadouts`, which puts them into the page's `data-readout` elements.

/** How often the panel's text is rewritten, milliseconds. */
export const TEXT_EVERY_MS = 250;

/** The readout strings the panel shows. */
export function readoutText(r, stats) {
  return {
    time: `${r.time.toFixed(2)} s`,
    steps: `${r.steps} (${r.lastSteps} this frame)`,
    alpha: r.alpha.toFixed(3),
    p50: `${stats.p50.toFixed(2)} ms`,
    p95: `${stats.p95.toFixed(2)} ms`,
    p99: `${stats.p99.toFixed(2)} ms`,
    refresh: stats.refreshMs > 0 ? `${(1000 / stats.refreshMs).toFixed(0)} Hz` : "–",
    dropped: String(stats.dropped),
    scale: `${Math.round(stats.scale * 100)} %`,
    hash: r.hash,
  };
}

/**
 * Whether the text is due again: four times a second. Writing the DOM
 * every frame is work outside the budget the histogram is measuring.
 */
export function textDue(now, shownAt) {
  return now - shownAt > TEXT_EVERY_MS;
}

/** Every `data-readout` element of `root`, by its key. */
export function readoutElements(root) {
  return Object.fromEntries([...root.querySelectorAll("[data-readout]")].map((e) => [e.dataset.readout, e]));
}

/** Writes `text` into the elements `out` holds; keys with no element are skipped. */
export function writeReadouts(out, text) {
  for (const [k, v] of Object.entries(text)) if (out[k]) out[k].textContent = v;
}

/** Formats internal render vs native output dimensions for the upscaler readout. */
export function viewportText(vp) {
  if (!vp) return "–";
  if (vp.upscaling) {
    return `${vp.renderWidth}×${vp.renderHeight} → ${vp.displayWidth}×${vp.displayHeight}`;
  }
  return `${vp.displayWidth}×${vp.displayHeight} native`;
}
