// The plucked-string panel: switches between the 110 Hz guitar string and a
// plain-steel middle-C piano wire, showing slow-motion vibration, spectrum,
// fundamental and 10th-partial inharmonicity in cents.

import { RadioGroup } from "./radio-group.js";
import { RangeControl } from "./range-control.js";
import { cents, hz, percent } from "../format.js";

export const STRING_PRESETS = Object.freeze({
  guitar: Object.freeze({
    length: 0.65,
    waveSpeed: 143,
    damping: 1.2,
    stiffness: 0,
    spectrumMaxHz: 1500,
    defaultPluck: 0.2,
    heading: "A plucked string",
    description:
      "A 65 cm guitar string with waves at 143 m/s. Held at both ends it can only ring at n·c/2L: 110 Hz and its harmonics. Where you pluck decides which harmonics you hear. Pluck in the middle and the even ones vanish.",
    caption:
      "Top: the string in slow motion (1/50 speed). Bottom: the spectrum of its sound, 0–1500 Hz; blue lines mark the textbook harmonics.",
  }),
  piano: Object.freeze({
    length: 0.62,
    waveSpeed: 324.4212,
    damping: 1.2,
    stiffness: 1.261886,
    spectrumMaxHz: 4200,
    defaultPluck: 0.14,
    heading: "Piano C4 (steel wire)",
    description:
      "A 62 cm plain-steel middle-C wire (d = 1.0 mm, κ = 1.262 m²/s). Bending stiffness pushes partial n sharp by √(1 + B·n²) (Fletcher, 1964), stretching the 10th partial +32.7 cents above 10·f₁.",
    caption:
      "Top: the string in slow motion. Bottom: the spectrum of its sound, 0–4200 Hz; blue lines mark Fletcher's stiff-string partials.",
  }),
});

const PLUCK_HEIGHT = 0.005;
const SOUND_SECONDS = 2.5;
const SLOW_MOTION_STEPS = 8; // audio samples advanced per animation frame
const TENTH_PARTIAL = 10;

const $ = (id) => document.getElementById(id);

export function normalizeStringPreset(raw) {
  return raw === "piano" ? "piano" : "guitar";
}

export function partialOffsetCents(f1, fn, n) {
  if (!(Number.isFinite(f1) && Number.isFinite(fn) && f1 > 0 && fn > 0 && n > 0)) return NaN;
  return 1200 * Math.log2(fn / (n * f1));
}

export class StringPanel {
  /**
   * @param {import("../../../js/simbiguity-waves.js").Waves} waves
   * @param {{ string?: string, pluck: number }} state
   * @param {{ listen: (samples: Float32Array) => void, saved: () => void }} hooks
   */
  constructor(waves, state, { listen, saved }) {
    this.waves = waves;
    this.state = state;
    this.listen = listen;
    this.view = null;
    this.pluckControl = new RangeControl("pluck-pos", state.pluck, percent, (v) => {
      state.pluck = v;
      saved();
      this.pluck(false);
    });
    new RadioGroup("string-preset", this.preset(), (value) => {
      state.string = value;
      const spec = STRING_PRESETS[this.preset()];
      state.pluck = spec.defaultPluck;
      this.pluckControl.input.value = state.pluck;
      this.pluckControl.show(state.pluck);
      saved();
      this.pluck(false);
    });
    $("pluck").onclick = () => this.pluck(true);
  }

  preset() {
    return normalizeStringPreset(this.state.string);
  }

  syncChrome(spec) {
    const heading = $("string-heading");
    if (heading) heading.textContent = spec.heading;
    const desc = $("string-description");
    if (desc) desc.textContent = spec.description;
    const caption = $("string-caption");
    if (caption) caption.textContent = spec.caption;
  }

  updateReadouts(heard) {
    $("string-predicted").textContent = hz(heard.resonance(1));
    const measuredF1 = heard.measuredFundamental();
    $("string-measured").textContent = hz(measuredF1);
    const inharmonicity = $("string-inharmonicity");
    if (inharmonicity) {
      const measuredF10 =
        typeof heard.measuredPartial === "function"
          ? heard.measuredPartial(TENTH_PARTIAL)
          : NaN;
      inharmonicity.textContent = cents(partialOffsetCents(measuredF1, measuredF10, TENTH_PARTIAL));
    }
  }

  /**
   * Plucks the string. The sound and the picture come from two identical
   * strings: one runs at full speed to fill the audio buffer, the other in
   * slow motion on screen.
   */
  pluck(withSound) {
    const spec = STRING_PRESETS[this.preset()];
    this.syncChrome(spec);
    const heard = this.waves.string(spec);
    heard.excite(this.state.pluck, PLUCK_HEIGHT);
    const samples = heard.record(SOUND_SECONDS);
    heard.drawSpectrum($("string-spectrum"), spec.spectrumMaxHz, 300);
    this.updateReadouts(heard);
    heard.free();
    if (withSound) this.listen(samples);
    this.view?.free();
    this.view = this.waves.string(spec);
    this.view.excite(this.state.pluck, PLUCK_HEIGHT);
  }

  /** One animation frame of the slow-motion string. */
  tick() {
    this.view.advance(SLOW_MOTION_STEPS);
    this.view.drawShape($("string-shape"));
  }
}
