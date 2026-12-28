import { loadCiphers } from '../../js/engines/ciphers.js';
import { markReadyAfterFirstFrame } from '../../js/frame-pacer.js';
import { resolveActiveText } from './passages.js';
import { hashFromState, stateFromHash } from './state.js';
import { Readouts } from './readouts.js';

let CiphersWasm = null;
let englishFreqs = null;
let state = stateFromHash('');
const readouts = new Readouts();

function syncHash() {
  const newHash = hashFromState(state);
  if (window.location.hash !== newHash) {
    window.history.replaceState(null, '', newHash);
  }
}

async function main() {
  try {
    CiphersWasm = await loadCiphers();
    englishFreqs = CiphersWasm.englishFrequencies();
    setupEvents();
    state = stateFromHash(window.location.hash);
    updateUI();
    markReadyAfterFirstFrame();
  } catch (err) {
    readouts.showError('Failed to load WebAssembly module.');
    console.error(err);
  }
}

function setupEvents() {
  const inputEl = document.getElementById('input-text');
  const keyEl = document.getElementById('keyword-input');
  const testKeyEl = document.getElementById('test-key-input');
  const lettersOnlyEl = document.getElementById('letters-only');

  inputEl.addEventListener('input', () => {
    state = { ...state, preset: '', text: inputEl.value };
    readouts.hideRecoveredKey();
    updateUI();
  });

  keyEl.addEventListener('input', () => {
    state = { ...state, key: keyEl.value.toUpperCase() };
    syncHash();
  });

  testKeyEl.addEventListener('input', () => {
    state = { ...state, testKey: testKeyEl.value.toUpperCase() };
    readouts.hideRecoveredKey();
    updateUI();
  });

  lettersOnlyEl.addEventListener('change', () => {
    state = { ...state, lettersOnly: lettersOnlyEl.checked };
    updateUI();
  });

  document.getElementById('encipher-btn').addEventListener('click', () => {
    const current = resolveActiveText(CiphersWasm, state);
    if (!CiphersWasm || !current || !state.key) return;

    let text = current;
    if (state.lettersOnly) {
      text = text.replace(/[^a-zA-Z]/g, '');
    }

    try {
      const result = CiphersWasm.encipher_keyword(text, state.key);
      state = { ...state, preset: '', text: result, mode: 'encipher' };
      readouts.hideRecoveredKey();
      updateUI();
    } catch (e) {
      readouts.showError('Encipher error: ' + e);
    }
  });

  document.getElementById('decipher-btn').addEventListener('click', () => {
    const current = resolveActiveText(CiphersWasm, state);
    if (!CiphersWasm || !current || !state.key) return;

    let text = current;
    if (state.lettersOnly) {
      text = text.replace(/[^a-zA-Z]/g, '');
    }

    try {
      const result = CiphersWasm.decipher_keyword(text, state.key);
      state = { ...state, preset: '', text: result, mode: 'decipher' };
      readouts.hideRecoveredKey();
      updateUI();
    } catch (e) {
      readouts.showError('Decipher error: ' + e);
    }
  });

  document.getElementById('break-btn').addEventListener('click', () => {
    const current = resolveActiveText(CiphersWasm, state);
    if (!CiphersWasm || !current) return;

    try {
      const recovered = CiphersWasm.recover_key(current);
      state = { ...state, testKey: recovered, mode: 'break' };
      readouts.showRecoveredKey(recovered);
      updateUI();
    } catch (e) {
      readouts.showError('Break error: ' + e);
    }
  });

  window.addEventListener('hashchange', () => {
    state = stateFromHash(window.location.hash);
    readouts.hideRecoveredKey();
    updateUI();
  });
}

function updateUI() {
  syncHash();

  const text = resolveActiveText(CiphersWasm, state);
  const inputEl = document.getElementById('input-text');
  const keyEl = document.getElementById('keyword-input');
  const testKeyEl = document.getElementById('test-key-input');

  if (inputEl.value !== text) inputEl.value = text;
  if (keyEl.value !== state.key) keyEl.value = state.key;
  if (testKeyEl.value !== state.testKey) testKeyEl.value = state.testKey;
  document.getElementById('letters-only').checked = state.lettersOnly;

  readouts.hideError();

  if (!text) {
    readouts.resetStats();
    return;
  }

  const letterCount = text.replace(/[^a-zA-Z]/g, '').length;
  if (letterCount === 0) {
    readouts.resetStats();
    return;
  }

  if (CiphersWasm && englishFreqs) {
    const ioc = CiphersWasm.index_of_coincidence(text);
    const estLen = CiphersWasm.estimate_key_length(text);
    const freqs = CiphersWasm.letterFrequencies(text);

    readouts.updateStats(letterCount, ioc, estLen, englishFreqs, freqs);

    if (state.testKey) {
      try {
        const fits = CiphersWasm.column_fit(text, state.testKey);
        readouts.updateColFits(state.testKey, fits);
      } catch (_e) {
        readouts.clearColFits();
      }
    } else {
      readouts.clearColFits();
    }
  }
}

main();
