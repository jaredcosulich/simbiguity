// The table of every octave band: each room's T60 and how loud the clock is
// where you stand.

import { BANDS_HZ } from "../../../js/simbiguity-audio.js";
import { bandLabel } from "../format.js";

export class BandTable {
  constructor(audio) {
    this.audio = audio;
    this.body = document.getElementById("band-rows");
  }

  /** Rebuilds the rows from the bridge's T60s and `heard`'s band levels. */
  show(heard) {
    const rows = BANDS_HZ.map((hz, b) => {
      const tr = document.createElement("tr");
      const cells = [bandLabel(hz), this.audio.rt60(0, b).toFixed(2), this.audio.rt60(1, b).toFixed(2), heard.levels[b].toFixed(0)];
      for (const text of cells) {
        const td = document.createElement("td");
        td.textContent = text;
        tr.append(td);
      }
      return tr;
    });
    this.body.replaceChildren(...rows);
  }
}
