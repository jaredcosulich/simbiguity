export class Readouts {
  constructor() {
    this.engFreqs = [
      0.08167, 0.01492, 0.02782, 0.04253, 0.12702, 0.02228, 0.02015,
      0.06094, 0.06966, 0.00153, 0.00772, 0.04025, 0.02406, 0.06749,
      0.07507, 0.01929, 0.00095, 0.05987, 0.06327, 0.09056, 0.02758,
      0.00978, 0.02360, 0.00150, 0.01974, 0.00074
    ];
  }

  showError(msg) {
    const el = document.getElementById('error-msg');
    el.textContent = msg;
    el.style.display = 'block';
  }

  hideError() {
    document.getElementById('error-msg').style.display = 'none';
  }

  resetStats() {
    document.getElementById('stat-letters').textContent = '0';
    document.getElementById('stat-ioc').textContent = '0.0000';
    document.getElementById('stat-est-len').textContent = '-';
    
    const chart = document.getElementById('freq-chart');
    chart.innerHTML = '';
    
    this.clearColFits();
    document.getElementById('break-result').style.display = 'none';
  }

  updateStats(letters, ioc, estLen, textFreqs) {
    document.getElementById('stat-letters').textContent = letters;
    document.getElementById('stat-ioc').textContent = ioc.toFixed(4);
    document.getElementById('stat-est-len').textContent = estLen;
    
    this.renderChart(textFreqs);
  }

  renderChart(textFreqs) {
    const chart = document.getElementById('freq-chart');
    chart.innerHTML = '';
    
    const maxFreq = Math.max(...this.engFreqs, ...textFreqs);
    
    for (let i = 0; i < 26; i++) {
      const letter = String.fromCharCode(65 + i);
      const engH = (this.engFreqs[i] / maxFreq) * 100;
      const txtH = (textFreqs[i] / maxFreq) * 100;
      
      const col = document.createElement('div');
      col.className = 'bar-col';
      
      const wrap = document.createElement('div');
      wrap.className = 'bar-wrapper';
      
      const bEng = document.createElement('div');
      bEng.className = 'bar-eng';
      bEng.style.height = `${engH}%`;
      
      const bTxt = document.createElement('div');
      bTxt.className = 'bar-txt';
      bTxt.style.height = `${txtH}%`;
      
      wrap.appendChild(bEng);
      wrap.appendChild(bTxt);
      
      const lbl = document.createElement('div');
      lbl.className = 'bar-label';
      lbl.textContent = letter;
      
      col.appendChild(wrap);
      col.appendChild(lbl);
      chart.appendChild(col);
    }
  }

  updateColFits(key, fits) {
    const container = document.getElementById('col-fits-container');
    container.innerHTML = '';
    
    for (let i = 0; i < key.length && i < fits.length; i++) {
      const letter = key[i].toUpperCase();
      const fit = fits[i];
      
      const box = document.createElement('div');
      box.className = 'fit-box';
      
      const val = document.createElement('div');
      val.className = 'fit-val';
      val.textContent = fit.toFixed(2);
      
      // Color: 1.0 = green (#4caf50), 0.0 = red (#f44336)
      const r = Math.round(244 - fit * 168);
      const g = Math.round(67 + fit * 108);
      const b = Math.round(54 + fit * 26);
      val.style.backgroundColor = `rgb(${r},${g},${b})`;
      
      const lbl = document.createElement('div');
      lbl.className = 'fit-label';
      lbl.textContent = letter;
      
      box.appendChild(val);
      box.appendChild(lbl);
      container.appendChild(box);
    }
  }

  clearColFits() {
    const container = document.getElementById('col-fits-container');
    container.innerHTML = '<div style="color: #888; font-size: 0.9rem; font-style: italic;">Enter a test key to see how well each letter\'s column fits English frequencies. Green means good fit.</div>';
  }
  
  showRecoveredKey(key) {
    const el = document.getElementById('break-result');
    document.getElementById('recovered-key').textContent = key;
    el.style.display = 'block';
  }
}
