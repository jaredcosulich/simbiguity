// A named group of radio inputs: selects the starting value and reports each change.

export class RadioGroup {
  /**
   * @param {string} name The `name` attribute shared by the radio inputs.
   * @param {string} initial Value to mark checked initially.
   * @param {(value: string) => void} onChange Called when the user picks another option.
   */
  constructor(name, initial, onChange) {
    this.inputs = [...document.querySelectorAll(`input[name="${name}"]`)];
    for (const radio of this.inputs) {
      radio.checked = radio.value === initial;
      radio.onchange = () => onChange(radio.value);
    }
  }
}
