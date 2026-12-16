const PRESET_COPY = Object.freeze({
  landscape: {
    title: "Hillside of grass, chaparral and timber",
    blurb:
      "An eroded plateau hillside from simbiguity-terrain banded with short grass (FM1), chaparral shrub (FM4) and timber understory (FM10), driven by a mass-consistent terrain wind field from simbiguity-wind. Click to ignite, drag to cut a firebreak, or drop water ahead of the front.",
    caption:
      "Elevation contours every 10 m; arrows show midflame wind deflected over the ridge. Drag with 'Draw firebreak' to defend the timber ridge.",
    defaults: { windSpeed: 7.5, windDir: 270, moisture: 0.06, fuel: 0, t: 0, play: true },
    allowFuelOverride: false,
  },
  "flat-grass": {
    title: "Short grass on flat ground with no wind: a growing circle",
    blurb:
      "Anderson Fuel Model 1 (short grass, 6% dead moisture) on flat terrain in calm air. With zero wind and zero slope, Anderson's length-to-breadth ratio is LB = 1.00 and Finney's 48-neighbor minimum-travel-time solver expands an isotropic circle.",
    caption:
      "Without wind or slope, spread stays isotropic at R₀ — check that the measured Shape L/B ratio holds near 1.00.",
    defaults: { windSpeed: 0, windDir: 270, moisture: 0.06, fuel: 1, t: 0, play: true },
    warmDefaultS: 2400,
    simSpeed: 90,
    allowFuelOverride: true,
  },
  "wind-ellipse": {
    title: "The same grass fire in steady wind: an Anderson ellipse",
    blurb:
      "The same flat short-grass fuel bed under a steady 6.5 m/s West wind. Rothermel's wind factor φ_w multiplies head spread while Anderson's (1983) ellipse stretches length-to-breadth ratio LB > 2.3 along the wind axis.",
    caption:
      "Head fire races downwind with tall Byram flames while the flanks and backing edge creep slowly against the wind.",
    defaults: { windSpeed: 6.5, windDir: 270, moisture: 0.06, fuel: 1, t: 0, play: true },
    warmDefaultS: 160,
    simSpeed: 18,
    allowFuelOverride: true,
  },
  hillside: {
    title: "A fire racing uphill and slowing on the far side",
    blurb:
      "Uniform short grass draped over a 78 m mountain ridge in completely calm air (wind = 0 m/s). Rothermel's slope factor φ_s = 5.275·β⁻⁰·³·tan²φ accelerates flames up the steep West face; past the crest, the leeward slope turns downhill into a slow backing fire.",
    caption:
      "Contour lines trace the 78 m North–South ridge crest near centre-right. Notice how tightly the fire front compresses after crossing the summit.",
    defaults: { windSpeed: 0, windDir: 270, moisture: 0.06, fuel: 0, t: 0, play: true },
    allowFuelOverride: false,
  },
  "firebreak-hold": {
    title: "A cleared mineral-earth firebreak holding under light wind",
    blurb:
      "A 12 m wide cleared mineral-earth firebreak cuts across dry short grass in a light 2.5 m/s breeze (midflame wind below the 2.5 m/s ember-lofting threshold). Surface spread terminates cleanly at the non-burnable strip.",
    caption:
      "Drag across the landscape with 'Draw firebreak' to extend containment lines or raise the wind slider to test when spotting begins.",
    defaults: { windSpeed: 2.5, windDir: 270, moisture: 0.06, fuel: 0, t: 0, play: true },
    allowFuelOverride: false,
  },
  "firebreak-breach": {
    title: "Strong wind carrying embers across the firebreak",
    blurb:
      "The exact same 12 m cleared firebreak under a strong 12 m/s West gale. High Byram fireline intensity and strong winds loft glowing firebrands downwind across the barrier, igniting spot fires on the far side.",
    caption:
      "Spot ignitions appear downwind of the cleared strip once flame length exceeds 1 m and midflame wind exceeds 2.5 m/s.",
    defaults: { windSpeed: 12.0, windDir: 270, moisture: 0.06, fuel: 0, t: 0, play: true },
    allowFuelOverride: false,
  },
});

export function copyForPreset(preset) {
  return PRESET_COPY[preset] || PRESET_COPY.landscape;
}
