// The ripple tank panel: switches between the two-slit interference tank,
// the 0.45 m circular drum (Bessel-zero inharmonic modes), and a closed
// rectangular tank, sharing the CFL error box and time-step slider.

import { WavesError } from "../../../js/engines/waves.js";
import { CflError } from "./cfl-error.js";
import { RadioGroup } from "./radio-group.js";
import { RangeControl } from "./range-control.js";
import { courant, metres, ratio, shortMetres } from "../format.js";
import { TANK_PRESET_COPY, normalizePreset, normalizeStrike } from "../tank-presets.js";

const WAVELENGTH = 0.04;
const DRUM_RADIUS = 0.45;
const DRUM_OFF_CENTRE_STRIKE = 0.48;
const RECT_WIDTH = 1.0;
const RECT_HEIGHT = 0.8;
const SLIT_STEPS = 10;     // tank steps per animation frame (two-slit)
const RESONANT_STEPS = 20; // tank steps per animation frame (drum / box)
const WAITING_SLITS = "waves on their way…";
const WAITING_RATIO = "measuring…";
const AXISYMMETRIC_ONLY = "axisymmetric only (no f11)";

const $ = (id) => document.getElementById(id);

export class TankPanel {
  /**
   * @param {import("../../../js/simbiguity-waves.js").Waves} waves
   * @param {{ tank?: string, strike?: string, d: number, courant: number }} state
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
    new RadioGroup("tank-preset", this.preset(), rebuild("tank"));
    new RadioGroup("drum-strike", this.strike(), rebuild("strike"));
    const strikeBtn = $("drum-strike-btn");
    if (strikeBtn) strikeBtn.onclick = () => this.build();
  }

  preset() {
    return normalizePreset(this.state.tank);
  }

  strike() {
    return normalizeStrike(this.state.strike);
  }

  syncChrome(preset) {
    const copy = TANK_PRESET_COPY[preset];
    const heading = $("tank-heading");
    if (heading) heading.textContent = copy.heading;
    const desc = $("tank-description");
    if (desc) desc.textContent = copy.description;
    const caption = $("tank-caption");
    if (caption) caption.textContent = copy.caption;
    const predLabel = $("tank-predicted-label");
    if (predLabel) predLabel.textContent = copy.predictedLabel;
    const measLabel = $("tank-measured-label");
    if (measLabel) measLabel.textContent = copy.measuredLabel;
    const slitControl = $("slit-d-control");
    if (slitControl) slitControl.hidden = preset !== "slits";
    const strikeControls = $("drum-strike-controls");
    if (strikeControls) strikeControls.hidden = preset !== "drum";
    const strikeBtn = $("drum-strike-btn");
    if (strikeBtn) strikeBtn.hidden = preset === "slits";
  }

  /** (Re)builds the tank; a refused time step shows the CFL box instead. */
  build() {
    this.tank?.free();
    this.tank = null;
    const preset = this.preset();
    this.syncChrome(preset);
    try {
      if (preset === "drum") {
        const strikeOffset = this.strike() === "centre" ? 0.0 : DRUM_OFF_CENTRE_STRIKE;
        this.tank = this.waves.drum({
          radius: DRUM_RADIUS,
          strikeOffset,
          courant: this.state.courant,
        });
        $("tank-predicted").textContent = ratio(this.tank.predictedOvertoneRatio());
        $("tank-measured").textContent = this.strike() === "centre" ? AXISYMMETRIC_ONLY : WAITING_RATIO;
      } else if (preset === "rect") {
        this.tank = this.waves.closedRect({
          width: RECT_WIDTH,
          height: RECT_HEIGHT,
          courant: this.state.courant,
        });
        $("tank-predicted").textContent = ratio(this.tank.predictedOvertoneRatio());
        $("tank-measured").textContent = WAITING_RATIO;
      } else {
        this.tank = this.waves.doubleSlit({
          separation: this.state.d,
          wavelength: WAVELENGTH,
          courant: this.state.courant,
        });
        $("tank-predicted").textContent = metres(this.tank.predictedSpacing());
        $("tank-measured").textContent = WAITING_SLITS;
      }
      this.error.hide();
      this.canvas.hidden = false;
    } catch (err) {
      if (!(err instanceof WavesError)) throw err;
      this.error.show(err.message);
      this.canvas.hidden = true;
      $("tank-predicted").textContent = preset === "slits" ? metres(NaN) : ratio(NaN);
      $("tank-measured").textContent = preset === "slits" ? metres(NaN) : ratio(NaN);
    }
  }

  /** One animation frame: step the water, draw it, update the measurement. */
  tick() {
    if (!this.tank) return;
    const preset = this.preset();
    const steps = preset === "slits" ? SLIT_STEPS : RESONANT_STEPS;
    this.tank.advance(steps);
    this.tank.draw(this.canvas);
    if (preset === "slits") {
      const measured = this.tank.measuredSpacing();
      if (Number.isFinite(measured)) $("tank-measured").textContent = metres(measured);
    } else {
      const measured = this.tank.measuredOvertoneRatio();
      if (Number.isFinite(measured)) $("tank-measured").textContent = ratio(measured);
    }
  }
}
