// Interactive controls bar for the Earthquakes demo: playback, block mode, sliders, replay.

import { formatSliderValues } from "../format.js";

export class Controls {
  constructor({
    onTogglePlay,
    onStep,
    onReset,
    onSelectBlocks,
    onSpeed,
    onAlpha,
    onMagnitude,
    onReplay,
  }) {
    this.playBtn = document.getElementById("play-btn");
    this.stepBtn = document.getElementById("step-btn");
    this.resetBtn = document.getElementById("reset-btn");
    this.modeSingleBtn = document.getElementById("mode-single");
    this.modeChainBtn = document.getElementById("mode-chain");
    this.speedSlider = document.getElementById("speed");
    this.speedVal = document.getElementById("speed-val");
    this.alphaSlider = document.getElementById("alpha");
    this.alphaVal = document.getElementById("alpha-val");
    this.magSlider = document.getElementById("mag");
    this.magVal = document.getElementById("mag-val");
    this.replayBtn = document.getElementById("replay-btn");

    this.playBtn?.addEventListener("click", () => onTogglePlay());
    this.stepBtn?.addEventListener("click", () => onStep());
    this.resetBtn?.addEventListener("click", () => onReset());
    this.modeSingleBtn?.addEventListener("click", () => onSelectBlocks(1, 0.28));
    this.modeChainBtn?.addEventListener("click", () => onSelectBlocks(12, 0.18));
    this.speedSlider?.addEventListener("input", () => onSpeed(Number(this.speedSlider.value)));
    this.alphaSlider?.addEventListener("input", () => onAlpha(Number(this.alphaSlider.value)));
    this.magSlider?.addEventListener("input", () => onMagnitude(Number(this.magSlider.value)));
    this.replayBtn?.addEventListener("click", () => onReplay());
  }

  /** Synchronises button captions, pressed states, and slider values/labels from `state`. */
  sync(state) {
    const labels = formatSliderValues(state);
    if (this.playBtn) this.playBtn.textContent = labels.playLabel;
    if (this.stepBtn) this.stepBtn.textContent = labels.stepLabel;
    this.modeSingleBtn?.setAttribute("aria-pressed", state.blocks === 1 ? "true" : "false");
    this.modeChainBtn?.setAttribute("aria-pressed", state.blocks > 1 ? "true" : "false");
    if (this.speedSlider) this.speedSlider.value = String(state.speed);
    if (this.speedVal) this.speedVal.textContent = labels.speedLabel;
    if (this.alphaSlider) this.alphaSlider.value = String(state.alpha);
    if (this.alphaVal) this.alphaVal.textContent = labels.alphaLabel;
    if (this.magSlider) this.magSlider.value = String(state.magnitude);
    if (this.magVal) this.magVal.textContent = labels.magLabel;
  }
}
