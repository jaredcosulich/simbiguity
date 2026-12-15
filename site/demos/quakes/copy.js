// Scene metadata, legends, and educational copy for the Earthquakes demo.

export const SCENE_COPY = Object.freeze({
  block: {
    title: "Stick-Slip on a Spring-Block Fault",
    blurb:
      "A rigid tectonic plate drags a rough fault block (or coupled Burridge–Knopoff chain) through elastic springs. Friction holds the block still until spring force reaches Fs, then dynamic friction Fd lets it surge forward and re-stick.",
    caption:
      "Drag horizontally across the top tectonic loader bar to pull the fault by hand, or switch to a 12-block Burridge–Knopoff chain to watch multi-block cascades.",
    legend: [
      { color: "#38bdf8", label: "Tectonic loader bar" },
      { color: "#f59e0b", label: "Loaded leaf / coil springs" },
      { color: "#ef4444", label: "Slipping block" },
      { color: "#94a3b8", label: "Stuck block" },
    ],
  },
  ofc: {
    title: "Centuries on a Cellular Fault (Gutenberg–Richter Law)",
    blurb:
      "A 36×36 Olami–Feder–Christensen fault accumulates tectonic stress until a patch fails and passes fraction α of its stress to its four neighbours. Over centuries, tiny slips and rare great quakes straighten into a power law on log axes.",
    caption:
      "Click anywhere on the fault heatmap to inject shear stress and trigger a rupture. Adjust α toward 0.20 to see Aki's maximum-likelihood b-value settle near 1.0.",
    legend: [
      { color: "#1e3a5f", label: "Low stress" },
      { color: "#f59e0b", label: "Near failure (F → Fth)" },
      { color: "#fef08a", label: "Active rupture flash" },
      { color: "#38bdf8", label: "G–R log-linear fit" },
    ],
  },
  triangulate: {
    title: "Locating an Epicentre from Three Seismograms",
    blurb:
      "P-waves travel through upper crust at 6.0 km/s while slower, stronger S-waves follow at 3.5 km/s. Each station's S−P lag fixes a distance circle; three circles intersect right on the epicentre.",
    caption:
      "Click anywhere on the map to trigger a new earthquake, or drag any seismic station triangle (STA-A, STA-B, STA-C) to watch the S−P circles and seismograms update.",
    legend: [
      { color: "#38bdf8", label: "P-wave front (6.0 km/s)" },
      { color: "#f97316", label: "S-wave front (3.5 km/s)" },
      { color: "#ef4444", label: "True epicentre" },
      { color: "#22c55e", label: "Triangulated S−P intersection" },
    ],
  },
  waves: {
    title: "Ground Shaking Arrives Later and Weaker Farther Away",
    blurb:
      "Geometric spreading and crustal attenuation (Joyner–Boore 1981) reduce peak ground velocity with distance while the S−P gap widens — giving distant cities seconds of early warning before the main shear wave hits.",
    caption:
      "Raise moment magnitude Mw to watch energy jump 31.6× per whole unit, or press Replay rupture to watch the P and S wavefronts sweep past 10 km, 40 km, 100 km and 200 km.",
    legend: [
      { color: "#38bdf8", label: "P-wave arrival (compressional)" },
      { color: "#f97316", label: "S-wave arrival (strong shear)" },
      { color: "#fbbf24", label: "Joyner–Boore PGV curve" },
    ],
  },
});

/** Returns copy metadata and legend items for `scene`, falling back to `block`. */
export function copyForScene(scene) {
  return SCENE_COPY[scene] || SCENE_COPY.block;
}
