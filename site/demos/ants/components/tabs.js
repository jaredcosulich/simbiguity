// Scene preset tabs (double-bridge, foraging, slime-mould, maze) for the Ants demo.

export class Tabs {
  /** @param {(scene: string) => void} onSelect */
  constructor(onSelect) {
    this.buttons = Array.from(document.querySelectorAll(".tabs button[data-scene]"));
    for (const btn of this.buttons) {
      btn.addEventListener("click", () => onSelect(btn.dataset.scene));
    }
  }

  /** Marks the active scene tab as selected via aria-selected. */
  show(scene) {
    for (const btn of this.buttons) {
      btn.setAttribute("aria-selected", btn.dataset.scene === scene ? "true" : "false");
    }
  }
}
