// The plucked-string panel: the string in slow motion, its spectrum, the
// "Pluck and listen" button, the pluck-point slider and the two readouts.

import { RangeControl } from "./range-control.js";
import { hz, percent } from "../format.js";

const STRING = { length: 0.65, waveSpeed: 143, damping: 1.2 };
const PLUCK_HEIGHT = 0.005;
const SOUND_SECONDS = 2.5;
const SLOW_MOTION_STEPS = 8; // audio samples advanced per animation frame

const $ = (id) => document.getElementById(id);

export class StringPanel {
  /**
   * @param {import("../../../js/simbiguity-waves.js").Waves} waves
   * @param {{ pluck: number }} state
   * @param {{ listen: (samples: Float32Array) => void, saved: () => void }} hooks
   */
  constructor(waves, state, { listen, saved }) {
    this.waves = waves;
    this.state = state;
    this.listen = listen;
    this.view = null;
    new RangeControl("pluck-pos", state.pluck, percent, (v) => {
      state.pluck = v;
      saved();
      this.pluck(false);
    });
    $("pluck").onclick = () => this.pluck(true);
  }

  /**
   * Plucks the string. The sound and the picture come from two identical
   * strings: one runs at full speed to fill the audio buffer, the other in
   * slow motion on screen.
   */
  pluck(withSound) {
    const heard = this.waves.string(STRING);
    heard.excite(this.state.pluck, PLUCK_HEIGHT);
    const samples = heard.record(SOUND_SECONDS);
    heard.drawSpectrum($("string-spectrum"), 1500, 300);
    $("string-predicted").textContent = hz(heard.resonance(1));
    $("string-measured").textContent = hz(heard.measuredFundamental());
    heard.free();
    if (withSound) this.listen(samples);
    this.view?.free();
    this.view = this.waves.string(STRING);
    this.view.excite(this.state.pluck, PLUCK_HEIGHT);
  }

  /** One animation frame of the slow-motion string. */
  tick() {
    this.view.advance(SLOW_MOTION_STEPS);
    this.view.drawShape($("string-shape"));
  }
}
