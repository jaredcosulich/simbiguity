import { loadCiphers } from '../../js/engines/ciphers.js';
import { markReadyAfterFirstFrame } from '../../js/frame-pacer.js';
import { State } from './state.js';
import { Readouts } from './readouts.js';

let CiphersWasm = null;
const state = new State();
const readouts = new Readouts();

async function main() {
  try {
    CiphersWasm = await loadCiphers();
    setupEvents();
    state.loadFromHash();
    updateUI();
    markReadyAfterFirstFrame();
  } catch (err) {
    readouts.showError("Failed to load WebAssembly module.");
    console.error(err);
  }
}

function setupEvents() {
  const inputEl = document.getElementById('input-text');
  const keyEl = document.getElementById('keyword-input');
  const testKeyEl = document.getElementById('test-key-input');
  const lettersOnlyEl = document.getElementById('letters-only');
  
  inputEl.addEventListener('input', () => {
    state.text = inputEl.value;
    updateUI();
  });
  
  keyEl.addEventListener('input', () => {
    state.key = keyEl.value.toUpperCase();
  });
  
  testKeyEl.addEventListener('input', () => {
    state.testKey = testKeyEl.value.toUpperCase();
    updateUI();
  });
  
  lettersOnlyEl.addEventListener('change', () => {
    state.lettersOnly = lettersOnlyEl.checked;
    updateUI();
  });
  
  document.getElementById('encipher-btn').addEventListener('click', () => {
    if (!CiphersWasm || !state.text || !state.key) return;
    
    let text = state.text;
    if (state.lettersOnly) {
      text = text.replace(/[^a-zA-Z]/g, '');
    }
    
    try {
      const result = CiphersWasm.encipher_keyword(text, state.key);
      document.getElementById('input-text').value = result;
      state.text = result;
      state.mode = 'encipher';
      updateUI();
    } catch (e) {
      readouts.showError("Encipher error: " + e);
    }
  });
  
  document.getElementById('decipher-btn').addEventListener('click', () => {
    if (!CiphersWasm || !state.text || !state.key) return;
    
    let text = state.text;
    if (state.lettersOnly) {
      text = text.replace(/[^a-zA-Z]/g, '');
    }
    
    try {
      const result = CiphersWasm.decipher_keyword(text, state.key);
      document.getElementById('input-text').value = result;
      state.text = result;
      state.mode = 'decipher';
      updateUI();
    } catch (e) {
      readouts.showError("Decipher error: " + e);
    }
  });
  
  document.getElementById('break-btn').addEventListener('click', () => {
    if (!CiphersWasm || !state.text) return;
    
    try {
      const recovered = CiphersWasm.recover_key(state.text);
      document.getElementById('test-key-input').value = recovered;
      state.testKey = recovered;
      state.mode = 'break';
      readouts.showRecoveredKey(recovered);
      updateUI();
    } catch (e) {
      readouts.showError("Break error: " + e);
    }
  });
  
  window.addEventListener('hashchange', () => {
    state.loadFromHash();
    updateUI();
  });
}

function updateUI() {
  state.saveToHash();
  
  document.getElementById('input-text').value = state.text;
  if (state.key) document.getElementById('keyword-input').value = state.key;
  if (state.testKey) document.getElementById('test-key-input').value = state.testKey;
  document.getElementById('letters-only').checked = state.lettersOnly;
  
  readouts.hideError();
  
  if (!state.text) {
    readouts.resetStats();
    return;
  }
  
  const letterCount = state.text.replace(/[^a-zA-Z]/g, '').length;
  if (letterCount === 0) {
    readouts.resetStats();
    return;
  }
  
  if (CiphersWasm) {
    const ioc = CiphersWasm.index_of_coincidence(state.text);
    const estLen = CiphersWasm.estimate_key_length(state.text);
    
    // JS side letter counts for the chart
    const counts = new Array(26).fill(0);
    for (const char of state.text) {
      if (/[a-zA-Z]/.test(char)) {
        const idx = char.toLowerCase().charCodeAt(0) - 97;
        counts[idx]++;
      }
    }
    const freqs = counts.map(c => c / letterCount);
    
    readouts.updateStats(letterCount, ioc, estLen, freqs);
    
    if (state.testKey) {
      try {
        const fits = CiphersWasm.column_fit(state.text, state.testKey);
        readouts.updateColFits(state.testKey, fits);
      } catch (e) {
        // invalid key, ignore
      }
    } else {
      readouts.clearColFits();
    }
  }
}

main();
