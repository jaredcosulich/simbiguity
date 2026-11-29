class MockHTMLElement {
  constructor() {
    this.style = {};
  }
  get querySelector() {
    return (sel) => {
       if (!this.childNodes) return null;
       const found = this.childNodes.find(c => c.tagName.toLowerCase() === sel || ('#'+c.id) === sel);
       return found || null;
    }
  }
  set innerHTML(html) {
      this._html = html;
  }
}
globalThis.HTMLElement = MockHTMLElement;

const mockedRegistry = new Map();
globalThis.customElements = {
  define: (name, constructor) => {
    mockedRegistry.set(name, constructor);
  },
  _registry: mockedRegistry
};
