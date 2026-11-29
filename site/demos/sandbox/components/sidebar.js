import './palette.js';
import './inspector.js';

export class SandboxSidebar extends HTMLElement {
  connectedCallback() {
    this.style.flex = '1';
    this.style.minWidth = '250px';
    this.style.display = 'flex';
    this.style.flexDirection = 'column';
    this.style.gap = '20px';
    this.innerHTML = `
      <sandbox-palette></sandbox-palette>
      <sandbox-inspector></sandbox-inspector>
    `;
  }
}
customElements.define('sandbox-sidebar', SandboxSidebar);
