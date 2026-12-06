// The organ-pipe panel: pressure in the pipe in slow motion, its spectrum,
// the "Blow and listen" button, open/stopped choice, length slider and readouts.

import { RangeControl } from "./range-control.js";
import { hz, series, shortMetres } from "../format.js";

const PIPE_RADIUS = 0.02;
const PIPE_DAMPING = 2.0;
const SOUND_SECONDS = 2.5;
const SLOW_MOTION_STEPS = 4; // audio samples advanced per animation frame

const $ = (id) => document.getElementById(id);

export class PipePanel {
  /**
   * @param {import("../../../js/simbiguity-waves.js").Waves} waves
   * @param {{ pipe: "open" | "closed", pipeLength: number }} state
   * @param {{ listen: (samples: Float32Array) => void, saved: () => void }} hooks
   */
  constructor(waves, state, { listen, saved }) {
    this.waves = waves;
    this.state = state;
    this.listen = listen;
    this.view = null;
    for (const radio of document.querySelectorAll('input[name="pipe"]')) {
      radio.checked = radio.value === state.pipe;
      radio.onchange = () => {
        state.pipe = radio.value;
        saved();
        this.blow(false);
      };
    }
    new RangeControl("pipe-length", state.pipeLength, shortMetres, (v) => {
      state.pipeLength = v;
      saved();
      this.blow(false);
    });
    $("play-pipe").onclick = () => this.blow(true);
  }

  spec() {
    return {
      length: this.state.pipeLength,
      radius: PIPE_RADIUS,
      closed: this.state.pipe === "closed",
      damping: PIPE_DAMPING,
    };
  }

  /** Blows the pipe: records its sound, draws its spectrum, restarts the picture. */
  blow(withSound) {
    const heard = this.waves.pipe(this.spec());
    heard.excite(0, 1);
    const samples = heard.record(SOUND_SECONDS);
    heard.drawSpectrum($("pipe-spectrum"), 2000, 400);
    $("pipe-predicted").textContent = hz(heard.resonance(1));
    $("pipe-measured").textContent = hz(heard.measuredFundamental());
    $("pipe-series").textContent = series([1, 2, 3, 4].map((n) => heard.resonance(n)));
    heard.free();
    if (withSound) this.listen(samples);
    this.view?.free();
    this.view = this.waves.pipe(this.spec());
    this.view.excite(0, 1);
  }

  /** One animation frame of the slow-motion pipe. */
  tick() {
    this.view.advance(SLOW_MOTION_STEPS);
    this.view.drawShape($("pipe-shape"));
  }
}
