// Live fire-behavior metrics panel beside the Wildfire canvas.

export class ReadoutsPanel {
  /** Writes each `{ key: text }` entry into element `r-<key>`. */
  show(text) {
    for (const [key, value] of Object.entries(text)) {
      const el = document.getElementById(`r-${key}`);
      if (el && value !== undefined) el.textContent = value;
    }
  }
}
