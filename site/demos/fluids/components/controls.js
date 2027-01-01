// The buttons and pickers under the picture: Pause/Play, Restart, Swirl,
// resolution/solver selectors, and narrow-band debug toggle.

export class Controls {
  /**
   * @param {{
   *   restart: () => void,
   *   swirl: () => void,
   *   onResolution?: (res: string) => void,
   *   onSolver?: (solver: string) => void,
   *   onToggleSlice?: (slice2d: boolean) => void,
   *   onDebugBand?: (enabled: boolean) => void,
   *   onTankPreset?: (preset: string) => void,
   *   onReynolds?: (re: number) => void,
   * }} actions
   */
  constructor({
    restart, swirl, onResolution, onSolver, onToggleSlice, onDebugBand, onTankPreset, onReynolds,
  }) {
    this.paused = false;
    this.debugBand = false;
    this.slice2d = false;
    this.pause = document.getElementById("pause");
    this.pause.addEventListener("click", () => this.toggle());
    document.getElementById("restart").addEventListener("click", () => restart());
    document.getElementById("swirl").addEventListener("click", () => swirl());

    this.resolution = document.getElementById("resolution");
    if (this.resolution && onResolution) {
      this.resolution.addEventListener("change", () => onResolution(this.resolution.value));
    }
    this.solver = document.getElementById("solver");
    if (this.solver && onSolver) {
      this.solver.addEventListener("change", () => onSolver(this.solver.value));
    }
    this.tankPreset = document.getElementById("tank-preset");
    if (this.tankPreset && onTankPreset) {
      this.tankPreset.addEventListener("change", () => onTankPreset(this.tankPreset.value));
    }
    this.reynolds = document.getElementById("reynolds");
    this.reynoldsValue = document.getElementById("reynolds-value");
    if (this.reynolds && onReynolds) {
      this.reynolds.addEventListener("input", () => {
        const re = Number(this.reynolds.value);
        if (this.reynoldsValue) this.reynoldsValue.textContent = String(re);
        onReynolds(re);
      });
    }
    this.sliceButton = document.getElementById("toggle-slice");
    if (this.sliceButton && onToggleSlice) {
      this.sliceButton.addEventListener("click", () => {
        this.setSlice2d(!this.slice2d);
        onToggleSlice(this.slice2d);
      });
    }
    this.debugButton = document.getElementById("debug-band");
    if (this.debugButton && onDebugBand) {
      this.debugButton.addEventListener("click", () => {
        this.setDebugBand(!this.debugBand);
        onDebugBand(this.debugBand);
      });
    }
  }

  /** Flips between paused and running; the button names what it will do next. */
  toggle() {
    this.paused = !this.paused;
    this.pause.textContent = this.paused ? "Play" : "Pause";
  }

  /** Syncs the 3D surface / 2D cross-section toggle button label. */
  setSlice2d(enabled) {
    this.slice2d = Boolean(enabled);
    if (this.sliceButton) {
      this.sliceButton.textContent = this.slice2d ? "3D surface" : "2D cross-section";
    }
  }

  /** Syncs the narrow-band debug toggle label. */
  setDebugBand(enabled) {
    this.debugBand = Boolean(enabled);
    if (this.debugButton) {
      this.debugButton.textContent = this.debugBand ? "Hide narrow band" : "Show narrow band";
    }
  }

  /** Syncs the 2D tank preset picker and Reynolds slider. */
  setTankPreset(preset, re) {
    if (this.tankPreset) this.tankPreset.value = preset;
    if (this.reynolds && Number.isFinite(re)) this.reynolds.value = String(re);
    if (this.reynoldsValue && Number.isFinite(re)) this.reynoldsValue.textContent = String(re);
  }
}
