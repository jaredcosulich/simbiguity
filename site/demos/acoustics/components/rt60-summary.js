// The reverberation chart and the readouts beside it: both rooms' T60 by
// Sabine and by Eyring at 500 Hz, and the chart's top in seconds.

import { seconds } from "../format.js";
import { PREFIX } from "../layout.js";

/** 500 Hz, the band the readouts quote, is band 2. */
const BAND_500 = 2;

export class Rt60Summary {
  constructor(audio) {
    const $ = (id) => document.getElementById(id);
    this.audio = audio;
    this.chart = $("rt60-chart");
    this.top = $("chart-top");
    this.rows = PREFIX.map((p) => ({ sabine: $(`${p}-rt60`), eyring: $(`${p}-eyring`) }));
  }

  /** Redraws the chart and rewrites the readouts from the bridge's numbers. */
  show() {
    const top = this.audio.renderRt60(this.chart);
    this.top.textContent = `${top} s`;
    this.rows.forEach((row, room) => {
      row.sabine.textContent = seconds(this.audio.rt60(room, BAND_500));
      row.eyring.textContent = seconds(this.audio.rt60(room, BAND_500, true));
    });
  }
}
