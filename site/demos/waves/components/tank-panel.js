// The two-slit ripple tank panel: the water, the CFL error box, the slit
// separation and time-step sliders, and Young's predicted vs measured spacing.

import { WavesError } from "../../../js/simbiguity-waves.js";
import { CflError } from "./cfl-error.js";
import { RangeControl } from "./range-control.js";
import { courant, metres, shortMetres } from "../format.js";

const WAVELENGTH = 0.04;
const TANK_STEPS = 10; // tank steps per animation frame
const WAITING = "waves on their way…";

const $ = (id) => document.getElementById(id);

export class TankPanel {
  /**
   * @param {import("../../../js/simbiguity-waves.js").Waves} waves
   * @param {{ d: number, courant: number }} state
   * @param {{ saved: () => void }} hooks
   */
  constructor(waves, state, { saved }) {
    this.waves = waves;
    this.state = state;
    this.tank = null;
    this.canvas = $("tank");
    this.error = new CflError("cfl-error", "cfl-message");
    const rebuild = (key) => (v) => {
      state[key] = v;
      saved();
      this.build();
    };
    new RangeControl("slit-d", state.d, shortMetres, rebuild("d"));
    new RangeControl("courant", state.courant, courant, rebuild("courant"));
  }

  /** (Re)builds the tank; a refused time step shows the CFL box instead. */
  build() {
    this.tank?.free();
    this.tank = null;
    try {
      this.tank = this.waves.doubleSlit({ separation: this.state.d, wavelength: WAVELENGTH, courant: this.state.courant });
      this.error.hide();
      this.canvas.hidden = false;
      $("tank-predicted").textContent = metres(this.tank.predictedSpacing());
      $("tank-measured").textContent = WAITING;
    } catch (err) {
      if (!(err instanceof WavesError)) throw err;
      this.error.show(err.message);
      this.canvas.hidden = true;
      $("tank-predicted").textContent = metres(NaN);
      $("tank-measured").textContent = metres(NaN);
    }
  }

  /** One animation frame: step the water, draw it, update the measurement. */
  tick() {
    if (!this.tank) return;
    this.tank.advance(TANK_STEPS);
    this.tank.draw(this.canvas);
    const measured = this.tank.measuredSpacing();
    if (Number.isFinite(measured)) $("tank-measured").textContent = metres(measured);
  }
}
