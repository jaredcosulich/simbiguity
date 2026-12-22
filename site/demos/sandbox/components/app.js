import './toolbar.js';
import './sidebar.js';
import './board-area.js';

export class SandboxApp extends HTMLElement {
  connectedCallback() {
    this.innerHTML = `
      <p class="crumb"><a href="../../">simbiguity</a> / demos</p>
      <h1>Circuit Sandbox</h1>
      <p class="lede">Pick a part from the palette and click the board to place it, or click an existing part to inspect its live voltage, current and editable value.</p>
      <sandbox-toolbar></sandbox-toolbar>
      <div id="main" style="display: flex; gap: 20px; margin-top: 14px; align-items: flex-start;">
        <sandbox-sidebar></sandbox-sidebar>
        <sandbox-board-area></sandbox-board-area>
      </div>
    `;
  }
}
customElements.define('sandbox-app', SandboxApp);
