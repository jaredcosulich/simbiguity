// Interactive controls bar for the Wildfire demo: canvas tools, play/pause,
// restart, wind overlay toggle, wind sliders, moisture slider, and fuel picker.

import { compassLabel } from "../format.js";

export class Controls {
  /**
   * @param {{
   *   onTool: (tool: string) => void,
   *   onTogglePlay: () => void,
   *   onRestart: () => void,
   *   onToggleWind: () => void,
   *   onWindSpeed: (speedMs: number) => void,
   *   onWindDir: (deg: number) => void,
   *   onMoisture: (fraction: number) => void,
   *   onFuel: (code: number) => void,
   * }} handlers
   */
  constructor({
    onTool,
    onTogglePlay,
    onRestart,
    onToggleWind,
    onWindSpeed,
    onWindDir,
    onMoisture,
    onFuel,
  }) {
    this.toolBtns = Array.from(document.querySelectorAll(".tools [data-tool]"));
    for (const btn of this.toolBtns) {
      btn.addEventListener("click", () => onTool(btn.dataset.tool));
    }

    this.playBtn = document.getElementById("play-pause");
    this.playBtn?.addEventListener("click", () => onTogglePlay());

    this.restartBtn = document.getElementById("restart");
    this.restartBtn?.addEventListener("click", () => onRestart());

    this.windToggleBtn = document.getElementById("toggle-wind");
    this.windToggleBtn?.addEventListener("click", () => onToggleWind());

    this.windSpeedInput = document.getElementById("wind-speed");
    this.windSpeedVal = document.getElementById("wind-speed-val");
    this.windSpeedInput?.addEventListener("input", () => {
      onWindSpeed(Number(this.windSpeedInput.value));
    });

    this.windDirInput = document.getElementById("wind-dir");
    this.windDirVal = document.getElementById("wind-dir-val");
    this.windDirInput?.addEventListener("input", () => {
      onWindDir(Number(this.windDirInput.value));
    });

    this.moistureInput = document.getElementById("moisture");
    this.moistureVal = document.getElementById("moisture-val");
    this.moistureInput?.addEventListener("input", () => {
      onMoisture(Number(this.moistureInput.value) / 100);
    });

    this.fuelSelect = document.getElementById("fuel-model");
    this.fuelSelect?.addEventListener("change", () => {
      onFuel(Number(this.fuelSelect.value));
    });
  }

  /** Syncs button pressed states, labels, and slider readouts with current state. */
  sync(state, activeTool) {
    for (const btn of this.toolBtns) {
      btn.setAttribute("aria-pressed", btn.dataset.tool === activeTool ? "true" : "false");
    }
    if (this.playBtn) this.playBtn.textContent = state.play ? "Pause" : "Play";
    if (this.windToggleBtn) {
      this.windToggleBtn.textContent = state.showWind ? "Hide wind" : "Show wind";
    }
    if (this.windSpeedInput) this.windSpeedInput.value = String(state.windSpeed);
    if (this.windSpeedVal) this.windSpeedVal.textContent = `${state.windSpeed.toFixed(1)} m/s`;
    if (this.windDirInput) this.windDirInput.value = String(Math.round(state.windDir));
    if (this.windDirVal) {
      this.windDirVal.textContent = `${Math.round(state.windDir)}° (${compassLabel(state.windDir)})`;
    }
    if (this.moistureInput) this.moistureInput.value = String(Math.round(state.moisture * 100));
    if (this.moistureVal) this.moistureVal.textContent = `${Math.round(state.moisture * 100)}%`;
    if (this.fuelSelect && state.fuel > 0) this.fuelSelect.value = String(state.fuel);
  }
}
