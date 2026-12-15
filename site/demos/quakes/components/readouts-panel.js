// Live metrics readout panel beside the Earthquakes canvas.

export class ReadoutsPanel {
  /** Applies formatted label and value maps from `readoutTextFor` to `#l-*` and `#r-*` nodes. */
  show({ values = {}, labels = {} }) {
    for (const [key, text] of Object.entries(labels)) {
      const el = document.getElementById(`l-${key}`);
      if (el) el.textContent = text;
    }
    for (const [key, text] of Object.entries(values)) {
      const el = document.getElementById(`r-${key}`);
      if (el) el.textContent = text;
    }
  }
}
