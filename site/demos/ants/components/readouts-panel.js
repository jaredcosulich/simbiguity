// Live metrics readout panel beside the Ant Foraging & Slime-Mould canvas.

const FIELD_KEYS = [
  "steps",
  "share",
  "split",
  "deneubourg",
  "delivered",
  "carrying",
  "food-mass",
  "food-pos",
  "oats",
  "slime-agents",
  "slime-mass",
  "slime-peak",
  "tube-len",
  "dijkstra",
  "maze-ratio",
  "tube-edges",
  "mu",
];

export class ReadoutsPanel {
  /** Applies formatted readout strings, status badge classes, and bar width to `#r-*` elements. */
  show(formatted) {
    const badges = formatted.badges || {};
    for (const key of FIELD_KEYS) {
      if (formatted[key] === undefined) continue;
      const el = document.getElementById(`r-${key}`);
      if (!el) continue;
      el.textContent = formatted[key];
      if (badges[key] !== undefined) el.className = badges[key];
    }
    if (formatted.barShortWidth !== null && formatted.barShortWidth !== undefined) {
      const bar = document.getElementById("bar-short");
      if (bar) bar.style.width = formatted.barShortWidth;
    }
  }
}
