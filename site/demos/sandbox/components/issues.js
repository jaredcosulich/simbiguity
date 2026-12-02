export class SandboxIssues extends HTMLElement {
  connectedCallback() {
    this.innerHTML = `<div id="error-text" style="color:red; font-weight:bold; min-height:1.5em; margin-top:10px;"></div>`;
  }
}
customElements.define('sandbox-issues', SandboxIssues);
