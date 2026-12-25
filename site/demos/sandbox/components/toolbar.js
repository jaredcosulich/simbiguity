export class SandboxToolbar extends HTMLElement {
  connectedCallback() {
    this.style.display = 'flex';
    this.style.gap = '10px';
    this.style.background = 'var(--panel, #eee)';
    this.style.padding = '10px 12px';
    this.style.borderRadius = '8px';
    this.style.alignItems = 'center';
    this.style.flexWrap = 'wrap';
    this.innerHTML = `
      <button id="btn-undo" type="button">Undo</button>
      <button id="btn-redo" type="button">Redo</button>
      <button id="btn-clear" type="button">Clear</button>
      <button id="btn-share" type="button">Share</button>
      <span id="toolbar-status" style="font-size:0.85rem; color:var(--muted, #555);"></span>
    `;
  }
}
customElements.define('sandbox-toolbar', SandboxToolbar);
