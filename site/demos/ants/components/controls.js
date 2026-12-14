// Interactive controls bar for the Ants & Slime-Mould demo:
// playback buttons, foraging brush tools, food/wall actions, and parameter sliders.

import { formatSliderValues } from "../format.js";

export class Controls {
  constructor({
    onTogglePlay,
    onStep,
    onReset,
    onSelectTool,
    onMoveFood,
    onClearWalls,
    onRatio,
    onEvap,
    onSensor,
    onMu,
  }) {
    this.playBtn = document.getElementById("play-btn");
    this.playBtn?.addEventListener("click", () => onTogglePlay());

    document.getElementById("step-btn")?.addEventListener("click", () => onStep(50));
    document.getElementById("reset-btn")?.addEventListener("click", () => onReset());
    document.getElementById("move-food-btn")?.addEventListener("click", () => onMoveFood());
    document.getElementById("clear-walls-btn")?.addEventListener("click", () => onClearWalls());

    this.toolButtons = {
      wall: document.getElementById("tool-wall"),
      erase: document.getElementById("tool-erase"),
      food: document.getElementById("tool-food"),
    };
    for (const [name, btn] of Object.entries(this.toolButtons)) {
      btn?.addEventListener("click", () => onSelectTool(name));
    }

    this.ratioInput = document.getElementById("ratio");
    this.ratioVal = document.getElementById("ratio-val");
    this.ratioInput?.addEventListener("input", () => onRatio(Number(this.ratioInput.value)));

    this.evapInput = document.getElementById("evap");
    this.evapVal = document.getElementById("evap-val");
    this.evapInput?.addEventListener("input", () => onEvap(Number(this.evapInput.value)));

    this.sensorInput = document.getElementById("sensor");
    this.sensorVal = document.getElementById("sensor-val");
    this.sensorInput?.addEventListener("input", () => onSensor(Number(this.sensorInput.value)));

    this.muInput = document.getElementById("mu");
    this.muVal = document.getElementById("mu-val");
    this.muInput?.addEventListener("input", () => onMu(Number(this.muInput.value)));
  }

  /** Synchronises slider values, formatted labels, play label, and active tool button. */
  sync(state, tool) {
    const labels = formatSliderValues(state);
    if (this.ratioInput) this.ratioInput.value = String(state.ratio);
    if (this.ratioVal) this.ratioVal.textContent = labels.ratioLabel;

    if (this.evapInput) {
      this.evapInput.max = labels.evapMax;
      this.evapInput.value = String(state.evap);
    }
    if (this.evapVal) this.evapVal.textContent = labels.evapLabel;

    if (this.sensorInput) this.sensorInput.value = String(state.sensor);
    if (this.sensorVal) this.sensorVal.textContent = labels.sensorLabel;

    if (this.muInput) this.muInput.value = String(state.mu);
    if (this.muVal) this.muVal.textContent = labels.muLabel;

    if (this.playBtn) this.playBtn.textContent = state.play ? "Pause" : "Play";

    for (const [name, btn] of Object.entries(this.toolButtons)) {
      btn?.setAttribute("aria-pressed", String(tool === name));
    }
  }
}
