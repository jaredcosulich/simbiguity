// A drop-down of every catalog material a surface can be made of, filled
// from the ids the bridge publishes.

import { materialLabel } from "../format.js";

export class MaterialSelect {
  /**
   * @param {string} id the <select>'s id
   * @param {string[]} ids catalog material ids, in the bridge's order
   * @param {string} value the starting material
   * @param {(id: string) => void} onChange called with each newly picked id
   */
  constructor(id, ids, value, onChange) {
    this.select = document.getElementById(id);
    for (const m of ids) this.select.add(new Option(materialLabel(m), m));
    this.set(value);
    this.select.onchange = (e) => onChange(e.target.value);
  }

  /** Shows `value` as the picked material. */
  set(value) {
    this.select.value = value;
  }
}
