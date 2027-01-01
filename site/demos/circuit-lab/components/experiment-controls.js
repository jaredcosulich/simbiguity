import { readState, writeState } from "../state.js";
import { formatReadouts } from "../readouts.js";

export { formatReadouts };

export class ExperimentControls {
  constructor(selectId, errorId, readoutsId, onExperimentChange, controlsId = "controls-container") {
    this.select = document.getElementById(selectId);
    this.errorText = document.getElementById(errorId);
    this.readouts = document.getElementById(readoutsId);
    this.controlsContainer = document.getElementById(controlsId);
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

  renderControls(controlDefs, expName, params = {}) {
    if (!this.controlsContainer) return;
    if (!controlDefs || controlDefs.length === 0) {
      this.controlsContainer.replaceChildren();
      return;
    }
    const rows = controlDefs.map((def) =>
      buildSelectControlRow(def, expName, params, (nextParams) => {
        writeState(expName, nextParams);
        this.onExperimentChange(expName, nextParams);
      }),
    );
    this.controlsContainer.replaceChildren(...rows);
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

function buildSelectControlRow(def, _expName, params, onSelect) {
  const row = document.createElement("div");
  row.className = "control-row";
  const label = document.createElement("label");
  label.textContent = def.label;
  label.htmlFor = `control-${def.key}`;
  const sel = document.createElement("select");
  sel.id = `control-${def.key}`;
  const current = params[def.key] ?? def.defaultValue;
  for (const opt of def.options) {
    const o = document.createElement("option");
    o.value = opt.value;
    o.textContent = opt.label;
    if (String(opt.value) === String(current)) o.selected = true;
    sel.appendChild(o);
  }
  sel.addEventListener("change", (e) => {
    onSelect({ ...params, [def.key]: e.target.value });
  });
  row.appendChild(label);
  row.appendChild(sel);
  return row;
}