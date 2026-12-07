// The "tap the table" panel: drop a key, coin, book or ball on oak, slate or
// a rug; click a latch; slide a book; roll a ball in a tilted box. Every
// sound is synthesized by the Rust engine from the objects' materials and
// shapes; this file only reads the controls and hands the samples on.

/** Seed for the table's and the box's surface grain, so a sound is the same every time. */
export const GRAIN_SEED = 11;
/** How far the objects are dropped, metres (the button says 50 cm). */
export const DROP_HEIGHT = 0.5;
/** How hard the book is shoved, metres per second. */
export const SLIDE_SPEED = 1.0;

/** Words for where the rolled ball came to rest, from its position 0 (left) … 1 (right). */
export function restingPlace(end) {
  if (end < 0.2) return "the left end";
  if (end > 0.8) return "the right end";
  return "the middle";
}

/** Stereo pan for a ball resting at `end` (0 left … 1 right), so you hear which end it is at. */
export function panFor(end) {
  return Math.max(-1, Math.min(1, (end * 2 - 1) * 0.9));
}

export class ContactPanel {
  /**
   * @param {object} audio the loaded AcousticsBridge
   * @param {(samples: Float32Array, pan: number) => void} play plays a dry sound
   * @param {Document} [doc]
   */
  constructor(audio, play, doc = document) {
    const $ = (id) => doc.getElementById(id);
    this.object = $("contact-object");
    this.surface = $("contact-surface");
    this.tilt = $("contact-tilt");
    this.tiltOut = $("contact-tilt-out");
    this.where = $("contact-where");
    const showTilt = () => { this.tiltOut.textContent = `${Number(this.tilt.value).toFixed(0)}°`; };
    showTilt();
    this.tilt.oninput = showTilt;
    $("contact-drop").onclick = () => {
      play(audio.contactDrop(Number(this.object.value), Number(this.surface.value), DROP_HEIGHT), 0);
    };
    $("contact-latch").onclick = () => play(audio.contactLatch(), 0);
    $("contact-slide").onclick = () => play(audio.contactSlide(SLIDE_SPEED, GRAIN_SEED), 0);
    $("contact-roll").onclick = () => {
      const { samples, end } = audio.contactRoll(Number(this.tilt.value), GRAIN_SEED);
      this.where.textContent = restingPlace(end);
      play(samples, panFor(end));
    };
  }
}
