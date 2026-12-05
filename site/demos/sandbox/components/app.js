import './toolbar.js';
import './sidebar.js';
import './board-area.js';

export class SandboxApp extends HTMLElement {
  connectedCallback() {
    this.innerHTML = `
      <h1>Sandbox Circuit Demo</h1>
      <sandbox-toolbar></sandbox-toolbar>
      <div id="main" style="display: flex; gap: 20px;">
        <sandbox-sidebar></sandbox-sidebar>
        <sandbox-board-area></sandbox-board-area>
      </div>
    `;
  }
}
customElements.define('sandbox-app', SandboxApp);
