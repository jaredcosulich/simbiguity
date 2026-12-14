// Live metrics readout panel beside the Lightning canvas.

const TEXT_KEYS = [
  "target",
  "point",
  "eta",
  "fractal",
  "segments",
  "thunder",
  "rumble",
  "capture",
  "ms",
];

export class ReadoutsPanel {
  /** Populates every `#r-*` element and updates the house protection badge class. */
  show(text) {
    for (const key of TEXT_KEYS) {
      const el = document.getElementById(`r-${key}`);
      if (el && text[key] !== undefined) el.textContent = text[key];
    }
    const protEl = document.getElementById("r-protected");
    if (protEl && text.protectedLabel !== undefined) {
      protEl.textContent = text.protectedLabel;
      protEl.className = text.houseProtected ? "badge-ok" : "badge-warn";
    }
  }
}
