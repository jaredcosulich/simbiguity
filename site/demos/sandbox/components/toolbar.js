export class SandboxToolbar extends HTMLElement {
  connectedCallback() {
    this.style.display = 'flex';
    this.style.gap = '10px';
    this.style.background = '#eee';
    this.style.padding = '10px';
    this.style.borderRadius = '4px';
    this.style.alignItems = 'center';
    this.innerHTML = `
      <button id="btn-share">Share</button>
      <button id="btn-clear">Clear</button>
    `;
  }
}
customElements.define('sandbox-toolbar', SandboxToolbar);
