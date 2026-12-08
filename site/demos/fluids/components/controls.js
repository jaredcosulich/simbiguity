// The buttons and pickers under the picture: Pause/Play, Restart, Swirl,
// resolution/solver selectors, and narrow-band debug toggle.

export class Controls {
  /**
   * @param {{
   *   restart: () => void,
   *   swirl: () => void,
   *   onResolution?: (res: string) => void,
   *   onSolver?: (solver: string) => void,
   *   onDebugBand?: (enabled: boolean) => void,
   * }} actions
   */
  constructor({ restart, swirl, onResolution, onSolver, onDebugBand }) {
    this.paused = false;
    this.debugBand = false;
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

  /** Syncs the narrow-band debug toggle label. */
  setDebugBand(enabled) {
    this.debugBand = Boolean(enabled);
    if (this.debugButton) {
      this.debugButton.textContent = this.debugBand ? "Hide narrow band" : "Show narrow band";
    }
  }
}
