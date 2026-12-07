// The buttons under the picture: Pause/Play, Restart, and (tank only) Swirl it.

export class Controls {
  /**
   * @param {{ restart: () => void, swirl: () => void }} actions what Restart and Swirl do
   */
  constructor({ restart, swirl }) {
    this.paused = false;
    this.pause = document.getElementById("pause");
    this.pause.addEventListener("click", () => this.toggle());
    document.getElementById("restart").addEventListener("click", () => restart());
    document.getElementById("swirl").addEventListener("click", () => swirl());
  }

  /** Flips between paused and running; the button names what it will do next. */
  toggle() {
    this.paused = !this.paused;
    this.pause.textContent = this.paused ? "Play" : "Pause";
  }
}
