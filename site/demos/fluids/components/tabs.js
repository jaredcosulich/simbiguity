// The four view tabs (candle, draught, kettle, tank). Marks the chosen one
// and reports clicks; the page decides what a view change means.

export class Tabs {
  /** @param {(view: string) => void} onSelect called with the clicked tab's view */
  constructor(onSelect) {
    this.buttons = [...document.querySelectorAll(".tabs button")];
    for (const tab of this.buttons) tab.addEventListener("click", () => onSelect(tab.dataset.view));
  }

  /** Marks `view`'s tab as selected and the others as not. */
  show(view) {
    for (const tab of this.buttons) tab.setAttribute("aria-selected", String(tab.dataset.view === view));
  }
}
