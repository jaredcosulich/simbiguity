// A labelled slider with its value written beside it: <input id> plus
// <span id="<id>-out">. Every slider in the waves demo is one of these.

export class RangeControl {
  /**
   * @param {string} id the range input's id; its readout is `${id}-out`
   * @param {number} value the starting value
   * @param {(v: number) => string} format how the readout writes the value
   * @param {(v: number) => void} onChange called with each new value
   */
  constructor(id, value, format, onChange) {
    this.input = document.getElementById(id);
    this.out = document.getElementById(`${id}-out`);
    this.format = format;
    this.input.value = value;
    this.show(value);
    this.input.oninput = (e) => {
      const v = Number(e.target.value);
      this.show(v);
      onChange(v);
    };
  }

  show(value) {
    this.out.textContent = this.format(value);
  }
}
