// The numbers beside the picture (time, fastest flow, solver iterations,
// divergence, dye kept). Each `r-<name>` element shows one formatted value.

export class ReadoutsPanel {
  /** Writes each `{ name: text }` into the element `r-<name>`, skipping names the page lacks. */
  show(text) {
    for (const [name, value] of Object.entries(text)) {
      const el = document.getElementById(`r-${name}`);
      if (el) el.textContent = value;
    }
  }
}
