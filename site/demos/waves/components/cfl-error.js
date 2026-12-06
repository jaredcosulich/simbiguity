// The red "That time step is too large to be stable" box under the tank.

export class CflError {
  constructor(boxId, messageId) {
    this.box = document.getElementById(boxId);
    this.message = document.getElementById(messageId);
  }

  /** Shows the engine's own explanation of the refused time step. */
  show(message) {
    this.message.textContent = message;
    this.box.classList.add("visible");
  }

  hide() {
    this.box.classList.remove("visible");
  }
}
