import { partMeta } from "../parts.js";

export class SandboxInspector extends HTMLElement {
  connectedCallback() {
    this.className = 'panel';
    this.style.border = '1px solid #ccc';
    this.style.padding = '15px';
    this.style.borderRadius = '4px';
    this.style.display = 'block';
    this.innerHTML = `
      <h2 style="margin-top:0; font-size:1rem;">Inspector</h2>
      <div id="inspector-content">Select a part on the board to inspect or edit its value.</div>
    `;
  }

  showEmpty() {
    const content = this.querySelector?.('#inspector-content');
    if (content) {
      content.textContent = 'Select a part on the board to inspect or edit its value.';
    }
  }

  showPart(info, cell, { onValueChange, onRemove } = {}) {
    const content = this.querySelector?.('#inspector-content');
    if (!content) return;
    const meta = partMeta(info.kind);
    const tunable = meta.unit !== "";
    const cellLabel = cell ? `(${cell.bx}, ${cell.bz})` : "—";
    content.innerHTML = `
      <div class="inspector-rows">
        <div><strong>${meta.name}</strong> at cell ${cellLabel}</div>
        <div>Voltage: <strong>${info.voltage.toFixed(2)} V</strong></div>
        <div>Current: <strong>${info.current.toFixed(3)} A</strong></div>
        ${tunable ? `<label>Value (${meta.unit})<input id="inspector-value" type="number" step="any" value="${info.v1}"></label>` : ""}
        ${cell ? `<button id="inspector-remove" type="button">Remove part</button>` : ""}
      </div>
    `;
    const input = content.querySelector?.('#inspector-value');
    if (input && typeof onValueChange === 'function') {
      input.addEventListener('change', () => {
        const val = parseFloat(input.value);
        if (Number.isFinite(val) && val > 0) onValueChange(val);
      });
    }
    const rmBtn = content.querySelector?.('#inspector-remove');
    if (rmBtn && typeof onRemove === 'function') {
      rmBtn.addEventListener('click', () => onRemove());
    }
  }
}
customElements.define('sandbox-inspector', SandboxInspector);
