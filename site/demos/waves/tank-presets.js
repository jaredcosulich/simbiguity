// Pure copy and option normalizers for the ripple tank's three presets:
// two-slit interference, the 0.45 m circular drum, and the closed rectangular box.

export const TANK_PRESET_COPY = Object.freeze({
  slits: Object.freeze({
    heading: "Two-slit ripple tank",
    description:
      "Straight ripples (λ = 4 cm) pass two narrow slits. Behind them the two new sets of circular ripples overlap: where crest meets crest the water is bright, where crest meets trough it is still. On the screen (yellow line, 0.9 m back) the bright fringes are λL/d apart. Move the slits closer and the fringes spread.",
    caption:
      "Light is a crest, dark a trough. Waves enter from the left. The strip on the right is the screen's average brightness.",
    predictedLabel: "Young's λL/d:",
    measuredLabel: "Measured on the screen:",
  }),
  drum: Object.freeze({
    heading: "Circular drum (Bessel modes)",
    description:
      "A 0.45 m circular drum built from tank walls rings at the zeros of Bessel functions rather than integer harmonics: f01 = 0.851 Hz, f11 = 1.355 Hz, giving the inharmonic overtone ratio f11/f01 = 1.593. An off-centre strike excites the nodal-diameter (1,1) mode; a dead-centre strike rings only axisymmetric (0,n) rings.",
    caption:
      "Grey is the fixed circular rim (u = 0). Light is a crest, dark a trough. Off-centre strikes show a nodal diameter across the drum.",
    predictedLabel: "Bessel f11/f01:",
    measuredLabel: "Measured f11/f01:",
  }),
  rect: Object.freeze({
    heading: "Rectangular closed tank",
    description:
      "A 1.0 × 0.8 m closed tank with reflecting walls rings at the rectangular membrane frequencies f_mn = (c/2)·√((m/Lx)² + (n/Ly)²), giving an overtone ratio f21/f11 = 1.473 — distinct from the circular drum's 1.593.",
    caption:
      "Closed reflecting border (u = 0). Light is a crest, dark a trough.",
    predictedLabel: "Membrane f21/f11:",
    measuredLabel: "Measured f21/f11:",
  }),
});

/** Normalizes any tank preset key to `"slits"`, `"drum"`, or `"rect"`. */
export function normalizePreset(raw) {
  return raw === "drum" || raw === "rect" ? raw : "slits";
}

/** Normalizes a drum strike position key to `"off-centre"` or `"centre"`. */
export function normalizeStrike(raw) {
  return raw === "centre" ? "centre" : "off-centre";
}
