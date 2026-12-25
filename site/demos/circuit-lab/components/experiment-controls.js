import { readState, writeState } from "../state.js";
import { formatReadouts } from "../readouts.js";

export { formatReadouts };

export class ExperimentControls {
  constructor(selectId, errorId, readoutsId, onExperimentChange) {
    this.select = document.getElementById(selectId);
    this.errorText = document.getElementById(errorId);
    this.readouts = document.getElementById(readoutsId);
    this.onExperimentChange = onExperimentChange;
    
    this.select.addEventListener("change", (e) => {
      const exp = e.target.value;
      writeState(exp, {});
      this.onExperimentChange(exp, {});
    });
    
    const state = readState();
    this.select.value = state.experiment;
  }

  setExperiment(exp) {
    if (this.select && exp) {
      this.select.value = exp;
    }
  }
  
  showError(msg) {
    this.errorText.innerText = msg;
  }
  
  clearError() {
    this.errorText.innerText = "";
  }
  
  updateReadouts(readouts) {
    const text = formatReadouts(readouts);
    if (!text) {
      this.readouts.textContent = "—";
      return;
    }
    const lines = text.split("\n");
    if (typeof document !== "undefined" && typeof document.createElement === "function" && typeof this.readouts.replaceChildren === "function") {
      const rows = lines.map((line) => {
        const div = document.createElement("div");
        div.className = "readout";
        div.textContent = line;
        return div;
      });
      this.readouts.replaceChildren(...rows);
    } else {
      this.readouts.innerText = text;
    }
  }
  
  getInitialState() {
    return readState();
  }
}