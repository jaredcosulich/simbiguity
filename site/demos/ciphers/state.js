export class State {
  constructor() {
    this.mode = 'encipher';
    this.key = '';
    this.testKey = '';
    this.text = '';
    this.lettersOnly = false;
  }

  loadFromHash() {
    const hash = window.location.hash.slice(1);
    if (!hash) return;
    
    const params = new URLSearchParams(hash);
    if (params.has('mode')) this.mode = params.get('mode');
    if (params.has('key')) this.key = params.get('key');
    if (params.has('text')) this.text = params.get('text');
    if (params.has('lettersOnly')) this.lettersOnly = params.get('lettersOnly') === 'true';
  }

  saveToHash() {
    const params = new URLSearchParams();
    params.set('mode', this.mode);
    if (this.key) params.set('key', this.key);
    if (this.text) params.set('text', this.text);
    if (this.lettersOnly) params.set('lettersOnly', 'true');
    
    // Use replaceState to avoid spamming browser history
    const newHash = '#' + params.toString();
    if (window.location.hash !== newHash) {
      window.history.replaceState(null, '', newHash);
    }
  }
}
