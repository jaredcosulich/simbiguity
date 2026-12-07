// copy.js — the words for each view of the fluids demo: its title, the
// paragraph explaining the physics, and the caption under the picture. Pure data.

export const COPY = Object.freeze({
  candle: {
    title: "A candle in still air",
    blurb: "The flame heats the air above it to about 200 °C. Hot air is lighter, so it rises, carrying soot with it. "
      + "At first the plume is smooth; as it speeds up and spreads, small wobbles grow into curls, the start of turbulence.",
    caption: "Drag to look around, scroll to zoom. The box is 48 cm wide and 80 cm tall, open at the top.",
  },
  draught: {
    title: "The same candle in a draught",
    blurb: "Air blows in from an open window on the left at 25 cm/s and leaves on the right. "
      + "The rising plume is now also carried sideways, so it leans downwind and breaks up sooner.",
    caption: "Drag to look around, scroll to zoom. Air enters through the left side of the box and leaves through the right.",
  },
  kettle: {
    title: "Steam from a kettle",
    blurb: "Water vapour leaves the spout at 100 °C. It is both hot and lighter than air, so it shoots out, bends upward and billows, "
      + "and then fades as it cools and condenses into droplets too small to see.",
    caption: "Drag to look around, scroll to zoom.",
  },
  tank: {
    title: "Stir the tank",
    blurb: "A tray of water seen from above, with three drops of ink. Drag across it to push the water. "
      + "The water can't pile up, so every push spreads into swirls and back-flows around it.",
    caption: "Drag to stir; each stroke adds a little ink. The tray is 60 cm × 40 cm.",
  },
});
