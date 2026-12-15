// Scene metadata, legends, and educational copy for the 3D Earthquakes demo.

export const SCENE_COPY = Object.freeze({
  town: {
    title: "Resonance by Height in a Sunlit Valley Town",
    blurb:
      "An M6.0 earthquake ruptures 10 km beneath a cutaway crust block. Fast P-waves (6.0 km/s) and stronger S-waves (3.5 km/s, 1.6 Hz carrier, T = 0.625 s) sweep across the valley. Buildings of 2, 6, and 20 storeys respond as damped Newmark-β SDOF oscillators (T ≈ 0.1·N s), so the 6-storey mid-rise row (T = 0.60 s) resonates hardest.",
    caption:
      "Drag to orbit, scroll to zoom, or click anywhere on the valley terrain to trigger a new quake. Terrain heave and building sway show ground velocity / roof drift exaggerated visually for clarity.",
    legend: [
      { color: "#38bdf8", label: "P-wave shell & ring (6.0 km/s)" },
      { color: "#f97316", label: "S-wave shell & ring (3.5 km/s, 1.6 Hz)" },
      { color: "#b45309", label: "2-storey houses (T = 0.20 s)" },
      { color: "#9ca3af", label: "6-storey mid-rise (T = 0.60 s — resonant)" },
      { color: "#475569", label: "20-storey towers (T = 2.00 s)" },
    ],
  },
  ofc: {
    title: "Fault Cutaway: A Stressed Plane Lets Go (Gutenberg–Richter)",
    blurb:
      "The 36×36 Olami–Feder–Christensen fault glows on the cutaway crust face from cool blue (low stress) to hot amber near failure. Slipping patches flash white-yellow and cascade to neighbours as hemispherical P and S shells expand from the hypocentre.",
    caption:
      "Orbit the cutaway block or click the terrain to inject stress and trigger a rupture. The 2D HUD plots the cumulative Gutenberg–Richter log-linear fit (Aki MLE b ≈ 1.0 at α ≈ 0.20).",
    legend: [
      { color: "#1e3a5f", label: "Low fault stress" },
      { color: "#f59e0b", label: "Near failure (F → Fth)" },
      { color: "#fef08a", label: "Active slipping patch flash" },
      { color: "#38bdf8", label: "G–R log-linear fit" },
    ],
  },
  triangulate: {
    title: "Triangulating the Epicentre on Real Terrain",
    blurb:
      "Three seismograph huts sit on the sunlit hills. After a rupture, P-waves arrive at 6.0 km/s and S-waves follow at 3.5 km/s; each station's S−P lag fixes a ground distance circle whose intersection pinpoints the epicentre.",
    caption:
      "Click the 3D terrain to trigger an earthquake, or switch the click tool to Move station to reposition a seismograph hut while watching the 2D seismograms update.",
    legend: [
      { color: "#38bdf8", label: "STA-A S−P ring & P-wave" },
      { color: "#a78bfa", label: "STA-B S−P ring" },
      { color: "#34d399", label: "STA-C S−P ring" },
      { color: "#f97316", label: "S-wave front (3.5 km/s)" },
    ],
  },
  block: {
    title: "Stick-Slip in 3D on a Spring-Block Fault",
    blurb:
      "A rigid tectonic plate drags a granite crust block (or 12-block Burridge–Knopoff chain) through elastic springs. Friction holds it stuck until force reaches Fs, then dynamic friction Fd lets it surge forward in sawtooth cycles matching T = 2(Fs−Fd)/(k·v).",
    caption:
      "Adjust plate speed v or switch to the 12-block chain to watch multi-block rupture cascades in 3D alongside the spring-force sawtooth trace.",
    legend: [
      { color: "#38bdf8", label: "Tectonic loader bar" },
      { color: "#ef4444", label: "Slipping fault block" },
      { color: "#94a3b8", label: "Stuck crust block" },
    ],
  },
  waves: {
    title: "Distance & Joyner–Boore Attenuation Across the Valley",
    blurb:
      "Geometric spreading and crustal attenuation (Joyner–Boore 1981) reduce peak ground velocity with distance while the S−P lag widens — compare the camera near the epicentre vs 40 km away where buildings barely sway.",
    caption:
      "Toggle Near epicentre vs 40 km far view or raise magnitude Mw to compare arrival lag and Joyner–Boore PGV across 10, 40, 100 and 200 km.",
    legend: [
      { color: "#38bdf8", label: "P-wave front (compressional)" },
      { color: "#f97316", label: "S-wave front (strong shear)" },
      { color: "#fbbf24", label: "Exaggerated ground heave" },
    ],
  },
});

/** Returns copy metadata and legend items for `scene`, falling back to `town`. */
export function copyForScene(scene) {
  return SCENE_COPY[scene] || SCENE_COPY.town;
}
