/**
 * Computes the 26 chart columns scaled against the maximum frequency across
 * both the reference English frequencies and the text's letter frequencies.
 */
export function computeChartColumns(englishFreqs, textFreqs) {
  const maxFreq = Math.max(0, ...englishFreqs, ...textFreqs);
  const columns = new Array(26);
  for (let i = 0; i < 26; i++) {
    const eng = englishFreqs[i] ?? 0;
    const txt = textFreqs[i] ?? 0;
    columns[i] = {
      letter: String.fromCharCode(65 + i),
      engHeightPct: maxFreq > 0 ? (eng / maxFreq) * 100 : 0,
      txtHeightPct: maxFreq > 0 ? (txt / maxFreq) * 100 : 0,
    };
  }
  return columns;
}

/**
 * Maps a 0–1 column English fit score to an RGB color string interpolating
 * from red (`0.0`) to green (`1.0`).
 */
export function fitScoreColor(fit) {
  const clamped = Math.max(0, Math.min(1, Number(fit) || 0));
  const r = Math.round(244 - clamped * 168);
  const g = Math.round(67 + clamped * 108);
  const b = Math.round(54 + clamped * 26);
  return `rgb(${r},${g},${b})`;
}

export class Readouts {
  constructor(doc = typeof document !== "undefined" ? document : null) {
    this.doc = doc;
  }

  showError(msg) {
    const el = this.doc.getElementById('error-msg');
    el.textContent = msg;
    el.style.display = 'block';
  }

  hideError() {
    this.doc.getElementById('error-msg').style.display = 'none';
  }

  resetStats() {
    this.doc.getElementById('stat-letters').textContent = '0';
    this.doc.getElementById('stat-ioc').textContent = '0.0000';
    this.doc.getElementById('stat-est-len').textContent = '-';

    const chart = this.doc.getElementById('freq-chart');
    chart.innerHTML = '';

    this.clearColFits();
    this.hideRecoveredKey();
  }

  updateStats(letters, ioc, estLen, englishFreqs, textFreqs) {
    this.doc.getElementById('stat-letters').textContent = String(letters);
    this.doc.getElementById('stat-ioc').textContent = ioc.toFixed(4);
    this.doc.getElementById('stat-est-len').textContent = String(estLen);

    this.renderChart(englishFreqs, textFreqs);
  }

  renderChart(englishFreqs, textFreqs) {
    const chart = this.doc.getElementById('freq-chart');
    chart.innerHTML = '';

    const columns = computeChartColumns(englishFreqs, textFreqs);

    for (const { letter, engHeightPct, txtHeightPct } of columns) {
      const col = this.doc.createElement('div');
      col.className = 'bar-col';

      const wrap = this.doc.createElement('div');
      wrap.className = 'bar-wrapper';

      const bEng = this.doc.createElement('div');
      bEng.className = 'bar-eng';
      bEng.style.height = `${engHeightPct}%`;

      const bTxt = this.doc.createElement('div');
      bTxt.className = 'bar-txt';
      bTxt.style.height = `${txtHeightPct}%`;

      wrap.appendChild(bEng);
      wrap.appendChild(bTxt);

      const lbl = this.doc.createElement('div');
      lbl.className = 'bar-label';
      lbl.textContent = letter;

      col.appendChild(wrap);
      col.appendChild(lbl);
      chart.appendChild(col);
    }
  }

  updateColFits(key, fits) {
    const container = this.doc.getElementById('col-fits-container');
    container.innerHTML = '';

    for (let i = 0; i < key.length && i < fits.length; i++) {
      const letter = key[i].toUpperCase();
      const fit = fits[i];

      const box = this.doc.createElement('div');
      box.className = 'fit-box';

      const val = this.doc.createElement('div');
      val.className = 'fit-val';
      val.textContent = fit.toFixed(2);

      val.style.backgroundColor = fitScoreColor(fit);

      const lbl = this.doc.createElement('div');
      lbl.className = 'fit-label';
      lbl.textContent = letter;

      box.appendChild(val);
      box.appendChild(lbl);
      container.appendChild(box);
    }
  }

  clearColFits() {
    const container = this.doc.getElementById('col-fits-container');
    container.innerHTML = '<div style="color: #888; font-size: 0.9rem; font-style: italic;">Enter a test key to see how well each letter\'s column fits English frequencies. Green means good fit.</div>';
  }

  showRecoveredKey(key) {
    const el = this.doc.getElementById('break-result');
    this.doc.getElementById('recovered-key').textContent = key;
    el.style.display = 'block';
  }

  hideRecoveredKey() {
    this.doc.getElementById('break-result').style.display = 'none';
  }
}
