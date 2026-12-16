// Scene preset tabs (block, ofc, triangulate, waves) for the Earthquakes demo.

export class Tabs {
  /** @param {(scene: string) => void} onSelect */
  constructor(onSelect) {
    this.buttons = Array.from(document.querySelectorAll('.tabs [role="tab"]'));
    for (const btn of this.buttons) {
      btn.addEventListener("click", () => {
        if (btn.dataset.scene) onSelect(btn.dataset.scene);
      });
    }
  }

  /** Marks the active scene tab as selected via `aria-selected`. */
  show(scene) {
    for (const btn of this.buttons) {
      btn.setAttribute("aria-selected", btn.dataset.scene === scene ? "true" : "false");
    }
  }
}
