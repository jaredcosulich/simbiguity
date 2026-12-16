// Scene preset tabs (valley, dam-break, weir, basin) for the Rivers demo.

export class Tabs {
  /** @param {(scene: string) => void} onSelect */
  constructor(onSelect) {
    this.buttons = [...document.querySelectorAll(".tabs button")];
    for (const tab of this.buttons) {
      tab.addEventListener("click", () => onSelect(tab.dataset.scene));
    }
  }

  /** Marks the active scene tab as selected via aria-selected. */
  show(scene) {
    for (const tab of this.buttons) {
      tab.setAttribute("aria-selected", String(tab.dataset.scene === scene));
    }
  }
}
