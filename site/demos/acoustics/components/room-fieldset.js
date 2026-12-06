// One room's controls: length, width and height sliders, and the floor,
// walls and ceiling material pickers. The hall and the library each get one,
// told apart by their id prefix ("hall" or "lib").

import { metres } from "../format.js";
import { RangeControl } from "./range-control.js";
import { MaterialSelect } from "./material-select.js";

const SIZES = ["Length", "Width", "Height"];
const SURFACES = ["Floor", "Walls", "Ceiling"];

export class RoomFieldset {
  /**
   * @param {string} prefix "hall" or "lib": the ids' prefix and the state keys'
   * @param {string[]} ids catalog material ids for the pickers
   * @param {object} state the demo's settings; this writes `${prefix}Length` etc.
   * @param {() => void} onChange called after any setting changes
   */
  constructor(prefix, ids, state, onChange) {
    this.prefix = prefix;
    this.controls = {};
    for (const part of SIZES) {
      const key = `${prefix}${part}`;
      this.controls[key] = new RangeControl(key, state[key], metres, (v) => {
        state[key] = v;
        onChange();
      });
    }
    for (const part of SURFACES) {
      const key = `${prefix}${part}`;
      this.controls[key] = new MaterialSelect(key, ids, state[key], (id) => {
        state[key] = id;
        onChange();
      });
    }
  }

  /** Puts every control back in step with `state`. */
  show(state) {
    for (const [key, control] of Object.entries(this.controls)) control.set(state[key]);
  }
}
