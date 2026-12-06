// The three tab buttons (string, pipes, tank) and the sections they show.

export class Tabs {
  /**
   * @param {string} view the panel to show first
   * @param {(view: string) => void} onSelect called when the user picks a tab
   */
  constructor(view, onSelect) {
    this.buttons = [...document.querySelectorAll(".tabs button")];
    this.sections = [...document.querySelectorAll("section[data-view]")];
    for (const tab of this.buttons) {
      tab.onclick = () => {
        this.show(tab.dataset.view);
        onSelect(tab.dataset.view);
      };
    }
    this.show(view);
  }

  show(view) {
    for (const tab of this.buttons) tab.setAttribute("aria-selected", String(tab.dataset.view === view));
    for (const section of this.sections) section.hidden = section.dataset.view !== view;
  }
}
