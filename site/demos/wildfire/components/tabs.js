// Preset tab bar for the Wildfire demo.

export class Tabs {
  /** @param {(preset: string) => void} onSelect */
  constructor(onSelect) {
    this.buttons = Array.from(document.querySelectorAll(".tabs [data-preset]"));
    for (const btn of this.buttons) {
      btn.addEventListener("click", () => onSelect(btn.dataset.preset));
    }
  }

  /** Marks only the active preset tab as selected via aria-selected. */
  show(preset) {
    for (const btn of this.buttons) {
      btn.setAttribute("aria-selected", btn.dataset.preset === preset ? "true" : "false");
    }
  }
}
