# simbiguity

**An open source simulation engine by The Ambiguity Project.**

simbiguity is a family of small, independently importable Rust crates for
simulation, 3D rendering and animation — built from scratch, with zero external
dependencies in the engine crates, and designed first for education.

Take only what you need: just the circuit solver, just the physics, just the
animation library. Every engine shares the same small set of contracts, so they
compose: a circuit can drive a motor that spins a rigid body, all stepped in
lockstep on one clock.

## Crates

<!-- crates:start -->
### Foundation

| Crate | Purpose |
|---|---|
| [`simbiguity-colour`](crates/simbiguity-colour) | Colour as physics: spectra, standard illuminants and black bodies, the CIE 1931 observer, ΔE 2000, measured historical pigments and Kubelka–Munk paint mixing. |
| [`simbiguity-geometry`](crates/simbiguity-geometry) | Zero-dependency, no_std shared geometry for simbiguity: one triangle mesh, bounding boxes, rays, transforms, a BVH, measurements and the .sbmesh decoder, accepted by every engine and the renderer. |
| [`simbiguity-materials`](crates/simbiguity-materials) | One cited catalog of real materials for simbiguity: how oak, brick, brass or wool look, slide, hold heat and soak up sound, with a source for every number. |
| [`simbiguity-math`](crates/simbiguity-math) | Zero-dependency, no_std math for simbiguity: vectors, quaternions, matrices, a dense linear solver and deterministic float functions. |
| [`simbiguity-signals`](crates/simbiguity-signals) | Signal processing foundation: sampling and aliasing, RBJ biquad and zero-phase filters, Welch power spectra, trial epoching and averaging, cross-correlation, coherence, phase locking, and robust scaling. |

### Runtime

| Crate | Purpose |
|---|---|
| [`simbiguity-core`](crates/simbiguity-core) | Shared contracts for simbiguity engines: the Simulation trait, snapshots, a fixed-timestep clock, a seeded RNG and a lockstep runner. |

### Engine

| Crate | Purpose |
|---|---|
| [`simbiguity-aeolian`](crates/simbiguity-aeolian) | Wind-blown sand and snow transport: Bagnold threshold friction velocity and cube-law saltation flux, Werner cellular slab hopping, 15-degree lee shadow zones, and angle-of-repose avalanching for ripples, barchan dunes, and snow drifts. |
| [`simbiguity-audio`](crates/simbiguity-audio) | Room acoustics and spatial audio computed from the room: Sabine and Eyring reverberation, sound through walls and doorways, distance, and impulse responses. |
| [`simbiguity-aurora`](crates/simbiguity-aurora) | Polar aurora and magnetospheric curtains: exact magnetic dipole field, symplectic energy-conserving Boris charged-particle pusher, loss-cone pitch-angle trapping, altitude-stratified Chapman spectral emission (557.7 nm O, 630.0 nm O with collisional quenching, 427.8 nm N2+), and Kelvin-Helmholtz folding aurora curtain dynamics. |
| [`simbiguity-avalanche`](crates/simbiguity-avalanche) | Depth-averaged Voellmy-Salm and Savage-Hutter shallow granular flow over 3D terrain: slab fracture release, Coulomb friction, turbulent drag, Rankine active/passive earth pressure, basal snowpack entrainment, runout arrest, and coupled powder-snow clouds. |
| [`simbiguity-bioelectric`](crates/simbiguity-bioelectric) | Bioelectric fields: EEG scalp potentials, MEG magnetic fields (Sarvas), ECG limb leads (Einthoven), and the non-unique inverse problem. |
| [`simbiguity-chemistry`](crates/simbiguity-chemistry) | A deterministic reaction-rate engine: half-lives, Arrhenius temperature dependence and light-dose fading, for ink that browns, paper that scorches and paint that fades. |
| [`simbiguity-ciphers`](crates/simbiguity-ciphers) | Classical ciphers: Caesar shift, keyword substitution, Vigenere and frequency analysis. |
| [`simbiguity-circuits`](crates/simbiguity-circuits) | A DC circuit engine for education: batteries, resistors, bulbs, switches and wires, solved by Modified Nodal Analysis, with diagnostics a learner can understand. |
| [`simbiguity-epidemics`](crates/simbiguity-epidemics) | Epidemic spread on contact networks and populations: deterministic SIR and SEIR compartments, exact Kermack-McKendrick final size and herd immunity threshold, seeded stochastic Gillespie SIR, Erdős-Rényi / Barabási-Albert / Watts-Strogatz contact networks, and vaccination, isolation and distancing interventions. |
| [`simbiguity-evolution`](crates/simbiguity-evolution) | Evolution & Peppered Moth: Population genetics: Hardy-Weinberg, Wright-Fisher drift, Kimura selection, mutation-selection balance, spatial clines, and peppered moth camouflage |
| [`simbiguity-films`](crates/simbiguity-films) | Soap Films and Bubbles: Soap-film drainage to black film, Airy interference colours, catenoid minimal surfaces, Plateau's laws, and 2D von Neumann foam coarsening |
| [`simbiguity-flocks`](crates/simbiguity-flocks) | A deterministic collective motion engine: topological Reynolds boids (starlings, sardines, midges), predator flash-expansion, obstacle and wind responses, and the Vicsek phase-transition model. |
| [`simbiguity-fluids`](crates/simbiguity-fluids) | A deterministic stable-fluids solver for smoke, steam and air currents: semi-Lagrangian advection, implicit viscosity, a pressure projection and buoyancy. |
| [`simbiguity-glaciers`](crates/simbiguity-glaciers) | Shallow-ice glacier dynamics over arbitrary terrain: Glen's flow law (n = 3) with Cuffey & Paterson temperature-dependent rate factor, elevation mass balance around the equilibrium-line altitude (ELA), Weertman basal sliding, and glacial abrasion. |
| [`simbiguity-groundwater`](crates/simbiguity-groundwater) | Subsurface hydrology and karst speleogenesis: 2D Darcy aquifer flow with wells and springs, Plummer & Busenberg carbonate equilibrium, Dreybrodt-Palmer dissolution kinetics, cubic-law karst conduit breakthrough, and stalactite/stalagmite speleothem growth. |
| [`simbiguity-hemodynamics`](crates/simbiguity-hemodynamics) | A deterministic hemodynamics engine: the canonical fMRI hemodynamic response function, the four-state Balloon-Windkessel model and Otto Frank's arterial windkessel. |
| [`simbiguity-hurricanes`](crates/simbiguity-hurricanes) | Hurricanes: Coriolis, gradient-wind balance, the Holland eyewall, potential intensity, landfall decay and storm surge over a 3D ocean |
| [`simbiguity-ice`](crates/simbiguity-ice) | Floating lake and sea ice covers: freshwater 4 °C density maximum and autumn turnover, UNESCO EOS-80 seawater freezing and brine rejection, Stefan/Anderson/Lebedev ice growth with snow insulation and flooding, Gold's safe-load rule, and 2D wind-driven ice drift with pressure ridges and leads. |
| [`simbiguity-lava`](crates/simbiguity-lava) | Cooling Bingham gravity-current lava flow over terrain: depth-averaged Jeffreys/Bingham viscous flow with yield stress, Giordano et al. (2008) temperature-dependent viscosity, crystal suspension stiffening, radiative and conductive cooling, and crust growth. |
| [`simbiguity-learn`](crates/simbiguity-learn) | Small, deterministic learning machines: least squares, ridge, logistic regression, linear and attentive probes, k-means++, residual vector quantisation, PCA, masked reconstruction, two-layer MLP, cross-validation and scaling laws. |
| [`simbiguity-life`](crates/simbiguity-life) | A deterministic ecological and Mendelian genetics engine: Lotka–Volterra predator–prey cycles, a three-species logistic garden food chain with extinction thresholds, exact Punnett-square ratios, seeded offspring crosses, and Pearson chi-squared goodness-of-fit. |
| [`simbiguity-lightning`](crates/simbiguity-lightning) | 2D and 3D dielectric breakdown model (DBM) for lightning bolts, Lichtenberg figures, strike-point selection, rolling-sphere protection, and thunder timing. |
| [`simbiguity-locomotion`](crates/simbiguity-locomotion) | A deterministic legged-locomotion engine: inverted-pendulum walking, spring-loaded inverted pendulum (SLIP) running, coupled central pattern generators (CPGs), Froude-number gait switching, and two-link leg inverse kinematics. |
| [`simbiguity-moisture`](crates/simbiguity-moisture) | A deterministic moisture transport engine: capillary sorptivity, nonlinear Richards diffusion, Magnus evaporation, and advected solute staining (coffee rings) in porous sheets. |
| [`simbiguity-morphogenesis`](crates/simbiguity-morphogenesis) | Turing reaction-diffusion coat patterns: Gray-Scott, Schnakenberg and Gierer-Meinhardt kinetics on periodic planes, cylinders, tapering tails and growing domains, paired with linear-stability dispersion analysis. |
| [`simbiguity-neurons`](crates/simbiguity-neurons) | A deterministic excitable-cell engine: leaky integrate-and-fire, Hodgkin-Huxley squid axon with Q10 temperature dependence, passive and active compartmental cables, myelinated saltatory conduction, and alpha-synapse networks. |
| [`simbiguity-optics`](crates/simbiguity-optics) | Geometric optics: where lenses, pinholes and mirrors form images, how big, how bright and how sharp. |
| [`simbiguity-orbits`](crates/simbiguity-orbits) | Orbits & the solar system: Kepler's laws, symplectic n-body, Lagrange points, Hohmann transfers & resonances: integrate the solar system with symplectic leapfrog, Yoshida4, and Wisdom-Holman integrators, watch Mercury sweep equal areas, fly a Hohmann transfer to Mars, park Trojans at Jupiter's L4/L5, and watch Pluto's 3:2 resonance protect it from Neptune |
| [`simbiguity-perception`](crates/simbiguity-perception) | A deterministic perception and psychophysics engine: Weber-Fechner and Stevens laws, signal detection theory, psychometric functions and Levitt staircases, ex-Gaussian reaction times with Donders/Hick laws, and V1 cortical retinotopy. |
| [`simbiguity-physics`](crates/simbiguity-physics) | A deterministic 3D physics engine for point masses, springs, and constraints. |
| [`simbiguity-plants`](crates/simbiguity-plants) | A deterministic botanical growth and foliar optics engine: space colonisation (Runions et al. 2007), shadow-voxel light competition (Palubicki et al. 2009), phototropism, Leonardo's pipe model, golden-angle phyllotaxis, and PROSPECT-style seasonal leaf colour from pigment absorption spectra. |
| [`simbiguity-puzzle`](crates/simbiguity-puzzle) | Deterministic puzzle levels, goal checking against any Simulation, and snapshot-based undo/redo. |
| [`simbiguity-quakes`](crates/simbiguity-quakes) | Earthquake fault mechanics and seismic waves: single spring-block stick-slip, Olami-Feder-Christensen (OFC) cellular fault self-organized criticality, Burridge-Knopoff velocity-weakening block chains, Hanks-Kanamori moment magnitude, Aki b-value MLE, S-P epicentre triangulation, and analytic P/S ground-shaking attenuation. |
| [`simbiguity-rhythms`](crates/simbiguity-rhythms) | A deterministic coupled-oscillator and neural-rhythm engine: Kuramoto phase networks, two-oscillator Adler locking and beating, Wilson-Cowan excitatory-inhibitory populations, and the Jansen-Rit cortical column alpha rhythm. |
| [`simbiguity-rivers`](crates/simbiguity-rivers) | 2D shallow-water river and flood engine with Audusse hydrostatic reconstruction, HLL fluxes, Manning friction, and wetting and drying. |
| [`simbiguity-sky`](crates/simbiguity-sky) | Where the sun is for any date, time and place, how bright and what colour daylight is after the atmosphere, and the colour of the clear sky. |
| [`simbiguity-snow`](crates/simbiguity-snow) | Snowfall accumulation, snowpack densification, energy-balance melting, frost, and Stefan's law lake ice growth, zero-dependency and #![no_std]. |
| [`simbiguity-stigmergy`](crates/simbiguity-stigmergy) | Ant foraging and Physarum slime-mould transport networks through stigmergy: shared diffusing/evaporating trail fields, Deneubourg double-bridge ant colonies, Jones motorised slime-mould agents, and Tero tube-adaptation shortest-path flow networks. |
| [`simbiguity-surf`](crates/simbiguity-surf) | Coastal surf-zone hydrodynamics: exact gravity-wave dispersion and shoaling, Snell refraction, Iribarren breaker classification, McCowan and Battjes–Janssen wave breaking, Longuet-Higgins & Stewart radiation stress, wave setup, longshore and rip currents, and swash-zone wetness. |
| [`simbiguity-terrain`](crates/simbiguity-terrain) | Deterministic landscape evolution engine: tectonic uplift, Braun-Willett implicit stream-power river incision, priority-flood lakes, D8 and multiple-flow-direction accumulation, hillslope diffusion, talus slumping, layered bedrock, and shallow-water pipe storm gullies. |
| [`simbiguity-thermal`](crates/simbiguity-thermal) | A deterministic heat engine: objects and rooms as thermal masses joined by conduction, convection and radiation, the thermal twin of an RC circuit. |
| [`simbiguity-turbid`](crates/simbiguity-turbid) | Light transport in turbid media: diffusion theory, seeded Monte Carlo photon tracing, modified Beer-Lambert fNIRS spectroscopy, and cited biological chromophore spectra. |
| [`simbiguity-waves`](crates/simbiguity-waves) | A deterministic wave engine: vibrating strings, air columns in pipes and a 2D ripple tank, with audio out. |
| [`simbiguity-weather`](crates/simbiguity-weather) | The weather outside through a day: cloud cover, rain, wind and gusts, temperature and humidity, deterministic from a seed or scripted. |
| [`simbiguity-wildfire`](crates/simbiguity-wildfire) | Deterministic surface wildfire spread engine: Rothermel (1972) spread rates for Anderson 13 and Scott & Burgan 40 fuel models, Anderson (1983) elliptical expansion, Finney (2002) minimum-travel-time propagation, and Byram fireline intensity and flame length. |
| [`simbiguity-wind`](crates/simbiguity-wind) | 3D mass-consistent wind field over terrain: logarithmic boundary layer, Sherman variational projection over hills, aerodynamic roughness, and Kaimal frozen turbulence. |

### Presentation

| Crate | Purpose |
|---|---|
| [`simbiguity-anim`](crates/simbiguity-anim) | Zero-dependency, no_std animation math for simbiguity: easing curves, tweens, keyframe tracks, timelines and springs. No renderer; usable anywhere. |
| [`simbiguity-plot`](crates/simbiguity-plot) | Time-series charts and 2D plotting compiled to simbiguity-render draw commands. |
| [`simbiguity-props`](crates/simbiguity-props) | Zero-dependency, no_std procedural prop kit for simbiguity: real-dimension furniture, architectural mouldings, lighting fixtures, clutter and period rooms built from catalog materials with seeded imperfection. |
| [`simbiguity-reference`](crates/simbiguity-reference) | Zero-dependency, no_std perceptual image comparison (FLIP), CPU live shading, and path-traced reference rendering for simbiguity. |
| [`simbiguity-render`](crates/simbiguity-render) | Zero-dependency, no_std, renderer-agnostic 3D for simbiguity: meshes, materials, lights, an orbit camera and picking rays, compiled into a flat draw-command buffer any backend can replay. |
| [`simbiguity-texture`](crates/simbiguity-texture) | Zero-dependency, no_std procedural textures for simbiguity: tileable seeded noise, normal maps from height maps, and a material library (oak, walnut, floorboards, plaster, damask wallpaper, brass). |
<!-- crates:end -->

Each engine also has a `-wasm` browser bridge (see the
[browser API guide](site/docs/browser-api.md)), and `*-view` crates pair an
engine with `simbiguity-render`; the umbrella crate `simbiguity` re-exports
them behind Cargo features below.

How the crates fit together, which may depend on which, and how to add a new
engine: see [ARCHITECTURE.md](ARCHITECTURE.md). Those rules are checked by
`cargo test -p repo-rules`.

## Use it from your own Rust program

Depend on `simbiguity` from crates.io and turn on the engines you need:

```toml
[dependencies]
simbiguity = { version = "0.6", default-features = false, features = ["physics", "render", "geometry", "materials"] }
```

```rust
use simbiguity::prelude::*;
```

Then read
[`room_with_a_falling_book.rs`](crates/simbiguity/examples/room_with_a_falling_book.rs),
a small world built from several engines (run it with
`cargo run -p simbiguity --all-features --example room_with_a_falling_book`).
Every engine has a headless quickstart: `cargo run -p simbiguity-<engine> --example <engine>_quickstart`.
Every public item is documented (`cargo doc --open -p simbiguity --all-features`),
the habits every crate shares are in [ARCHITECTURE.md](ARCHITECTURE.md#api-habits),
and the versioning promise is in [CHANGELOG.md](CHANGELOG.md).

## Design principles

- **Zero dependencies** in the engine crates — `std` only, `no_std + alloc` where possible.
- **Deterministic** — fixed timesteps and seeded randomness, so every run is reproducible
  and puzzle solutions can be checked exactly.
- **Readable** — the source is part of the lesson.
- **Portable** — engines run natively or in the browser. Web embedding uses a
  hand-written WASM interface (plain `extern "C"` exports and shared memory buffers)
  and a from-scratch WebGL2 renderer; no `wasm-bindgen`. To use the engines from your
  own page or game, see the [browser API guide](site/docs/browser-api.md) and the
  standalone [box-drop example](site/examples/box-drop/); tagged releases (`v*`) attach
  the `.wasm` files and JS modules as one download.

## Demos

Interactive demos live in [`site/`](site/) and are published to GitHub Pages. They
double as the reference for how your own project can embed the engines.

<!-- demos:start -->
- [Flagship period room](site/demos/flagship-room/) — one furnished period room built
  entirely from [`crates/simbiguity-props`](crates/simbiguity-props) with real architectural
  dimensions (2.04 × 0.82 m panelled oak door, 0.75 m writing table, 0.45 m turned-leg
  chair), swept mouldings, lathed fixtures and clutter, a live XPBD cloth curtain, four
  lighting presets (noon, golden hour, lamplight, moonlight), per-light path-traced baked
  lightmaps + reflection probes + irradiance volume mixed live (FLIP ≤ 0.05 vs reference),
  and a 3-seed chair showcase, lit with `Look::realistic()` and walkable in first person.
- [Hello, circuit](site/demos/hello-circuit/) — a battery, a switch and a bulb, solved
  live by `simbiguity-circuits` through the hand-written bridge in
  [`crates/simbiguity-circuits-wasm`](crates/simbiguity-circuits-wasm) and the
  ~150-line loader [`site/js/simbiguity.js`](site/js/simbiguity.js).
- [Circuit in 3D](site/demos/circuit-3d/) — the same circuit on a board you can orbit,
  with charge flowing as fast as the solved current and a bulb that warms up on a spring.
  `simbiguity-anim`, `simbiguity-render` and `simbiguity-circuits-view` build every frame
  as draw commands in Rust (bridge: [`crates/simbiguity-render-wasm`](crates/simbiguity-render-wasm));
  [`site/js/webgl2-executor.js`](site/js/webgl2-executor.js) only replays them with WebGL2.
  Each lit bulb is also a real light (watts × 15 lm/W) that brightens the wooden board.
- [Materials and light in real units](site/demos/materials/) — rough wood, polished brass
  and plaster under an 800 lm bulb, shaded with a physically based BRDF
  ([`crates/simbiguity-render/src/brdf.rs`](crates/simbiguity-render/src/brdf.rs)) and lit in
  lumens, candela and lux. Move the bulb twice as far and the readouts show a quarter of
  the light; ring the spheres with eight coloured bulbs, and watch a ninth get refused.
- [A procedural material library](site/demos/material-library/) — worn floorboards,
  damask wallpaper, plaster, oak, walnut and brass, every texel computed from a seed by
  [`crates/simbiguity-texture`](crates/simbiguity-texture): tileable noise, normal maps
  from height maps, and the same pixels on every machine.
- [Shared material catalog](site/demos/material-catalog/) — one cited source for how every material looks, moves, heats and sounds
  ([`crates/simbiguity-materials`](crates/simbiguity-materials)): every catalog entry as a
  swatch with its properties and handbook citations, oak, marble and wool carpet side by
  side, and one floor compared dry and wet.
- [Models from Blender](site/demos/imported-model/) — a dining chair exported as `.glb`,
  converted offline by `cargo run -p xtask -- import-mesh in.glb out.sbmesh` into a small
  `.sbmesh` file, and lit with PBR materials; a rigged cube shows the importer's warnings,
  and a damaged file shows a readable error instead of a crash.
- [Waves](site/demos/waves/) — pluck a string and hear its 110 Hz, compare an open
  organ pipe with a stopped one (an octave lower, odd harmonics only), and watch two-slit
  fringes form in a ripple tank at Young's λL/d. `simbiguity-waves` computes every sample
  and every pixel (bridge: [`crates/simbiguity-waves-wasm`](crates/simbiguity-waves-wasm)),
  and a time step past the CFL limit is refused with an explanation instead of blowing up.
- [Room acoustics](site/demos/acoustics/) — a stone hall and a carpeted library joined by
  an oak door. How long each room rings (Sabine's 0.161·V/A), how loud a ticking clock is
  where you stand, and how muffled it sounds through the shut door all come from the rooms'
  sizes and the shared material catalog; the reverb you hear is the room's own computed
  impulse response (bridge: [`crates/simbiguity-audio-wasm`](crates/simbiguity-audio-wasm)).
- [Fluids](site/demos/fluids/) — candle smoke rising and curling in still air, the same
  candle bent by a draught, steam billowing from a kettle, and a 2D tank of water to stir.
  `simbiguity-fluids` solves incompressible flow on a staggered grid with Stam's stable
  fluids, and hot air rises by the Boussinesq approximation (bridge:
  [`crates/simbiguity-fluids-wasm`](crates/simbiguity-fluids-wasm)); the smoke is
  ray-marched from a 3D density texture by
  [`site/js/shaders/volume.frag`](site/js/shaders/volume.frag).
- [A camera in a dark room](site/demos/camera/) — one bulb, a sunlit window, depth props
  and a spinning fan, seen through a physical camera's aperture, shutter, ISO and focus
  distance ([`crates/simbiguity-render/src/physical_camera.rs`](crates/simbiguity-render/src/physical_camera.rs)).
  The scene is drawn in high dynamic range, then thin-lens depth of field, shutter-scaled
  per-pixel motion blur, energy-preserving bloom
  ([`crates/simbiguity-render/src/bloom.rs`](crates/simbiguity-render/src/bloom.rs)),
  natural cos⁴ + aperture vignetting, a filmic tone curve, a 32³ 3D colour-grading LUT and
  deterministic ISO-scaled film grain
  ([`crates/simbiguity-render/src/tonemap.rs`](crates/simbiguity-render/src/tonemap.rs)) map
  it to the screen. Expose for the room and the window blows out, or hold exposure constant
  while trading bokeh, fan blur and grain. Needs a browser that can render into floating-point images.
- [Walk through a house](site/demos/house/) — ten rooms joined by doorways, walked with a
  first-person camera with optional continuous crosshair autofocus and shallow depth of field.
  Each frame draws only the rooms (and lamps) you could see through open doorways, and swaps
  far objects for simpler shapes; a map view shows the decision from above (bridge:
  [`crates/simbiguity-house-wasm`](crates/simbiguity-house-wasm)).
- [Soft shadows](site/demos/shadows/) — a chair under a bare bulb, sunlight through a
  window frame and a bulb inside a lattice. Each light draws the scene from where it
  stands into a shadow map (a cube of six for a bulb), and the shadow's soft edge widens
  with the light's size, by similar triangles
  ([`crates/simbiguity-render/src/shadow.rs`](crates/simbiguity-render/src/shadow.rs)).
  Needs a browser that can render into floating-point images.
- [Sun and sky](site/demos/sun/) — one room lit by the real sun and night sky for a chosen place, day
  and time. The engine [`crates/simbiguity-sky`](crates/simbiguity-sky) works out where
  the sun is (NOAA's solar calculator), how bright and what colour its beam is after the
  atmosphere (Kasten–Young air mass, Rayleigh and haze extinction), the colour of the
  clear sky (the Preetham model), and after sunset the Moon's position, phase and bright-limb
  orientation together with the Yale bright stars; the renderer draws them through the
  window from plain numbers. Compare London's noon sun in June and December to see the
  seasons, Tromsø for the polar night, or December 2025's full moon, evening crescent and
  moonless starfield.
  Needs a browser that can render into floating-point images.
- [Weather through the day](site/demos/weather/) — the same room with weather outside, now one coupled world where independent engines are
  coupled by a fixed schedule ([`weather_coupling.rs`](crates/simbiguity-render-wasm/src/weather_coupling.rs)).
  [`crates/simbiguity-weather`](crates/simbiguity-weather) runs a day of cloud, rain, wind,
  temperature, humidity and nocturnal dew (`NightSurface`) from one seed or a script
  (including an afternoon shower), using Kasten–Czeplak cloud dimming, the Magnus dew point,
  the wind-chill index and Gunn–Kinzer raindrop speeds. On the same 5-minute day clock,
  `simbiguity-moisture` soaks the sandstone sill during rain and dries it over the following
  hours by the Magnus–Tetens evaporation flux; on the 60 Hz real-time lockstep clock, a
  travelling `simbiguity-plants` wind field bends the garden grass outside the window moments
  before the same gust lifts the `simbiguity-physics` linen curtain. Needs a browser that can
  render into floating-point images.
- [Light in the air](site/demos/air/) — sun through a dusty window, a desk lamp in a
  smoky study and fog down a long hallway. Each pixel's line of sight is marched through
  the air, checking the shadow maps, so beams have edges; Beer–Lambert extinction and the
  Henyey–Greenstein phase function say how much light is lost and scattered toward you,
  and seeded dust motes sparkle only inside the beam
  ([`crates/simbiguity-render/src/media.rs`](crates/simbiguity-render/src/media.rs)).
  Switch the air off to compare. Needs a browser that can render into floating-point images.
- [Night vision](site/demos/night/) — a colour chart dimmed from office light to
  starlight, a lamp in a moonlit room and a walk in from a lit hall. The tone-map pass
  sees the scene's absolute luminance through a human eye: the CIE 191 mesopic blend of
  rods and cones, the Purkinje shift that turns reds black first, the blur of rod vision,
  and dark adaptation that takes minutes (sped up after the first one)
  ([`crates/simbiguity-render/src/vision.rs`](crates/simbiguity-render/src/vision.rs),
  [`eye.rs`](crates/simbiguity-render/src/eye.rs)). Needs a browser that can render into
  floating-point images.
- [Camera obscura](site/demos/obscura/) — a dark room with a hole in the shutter, and the
  garden outside painted upside down on a screen. Open the hole and the picture brightens
  by E = L·πd²/(4f²) but blurs; shrink it and diffraction blurs it again; Lord Rayleigh's
  d = 1.9·√(fλ) is the sharpest. By moonlight there is nothing to see
  ([`crates/simbiguity-optics/src/aperture.rs`](crates/simbiguity-optics/src/aperture.rs),
  projected by [`crates/simbiguity-render/src/projector.rs`](crates/simbiguity-render/src/projector.rs)).
- [Lenses and mirrors](site/demos/lenses/) — move a magnifying glass over engraved text to watch the virtual, upright image flip and blur
  past its focal length (`1/u + 1/v = 1/f`), prescribe `+3 D` reading or `−2 D` distance
  spectacles for a long- or short-sighted eye, and stand a shiny cylinder on an anamorphic
  smear to see the picture made whole
  ([`crates/simbiguity-optics/src/lens.rs`](crates/simbiguity-optics/src/lens.rs),
  [`crates/simbiguity-optics/src/mirror.rs`](crates/simbiguity-optics/src/mirror.rs);
  bridge: [`crates/simbiguity-optics-wasm/src/lenses.rs`](crates/simbiguity-optics-wasm/src/lenses.rs)).
- [Indirect light](site/demos/indirect/) — a foyer with red wallpaper under a chandelier,
  where most of the light has bounced at least once. A grid of irradiance probes traces
  rays through the room every frame and stores the bounce light it finds, so the white
  ceiling turns faintly pink and switching the chandelier off fades the bounce light
  within half a second. The probes are checked against a reference path tracer in a
  Cornell box ([`crates/simbiguity-render/src/probes.rs`](crates/simbiguity-render/src/probes.rs)).
  Ambient occlusion darkens the corners and screen-space reflections mirror the polished
  floor; switch each effect off to compare. Needs a browser that can render into
  floating-point images.
- [Walkable worlds](site/demos/walk/) — walk a room in first person as a person-sized
  capsule: climb ten 0.2 m stairs, walk up a 20° ramp, fail to climb a 50° slope, slide
  along a wall and walk off a 2 m ledge. Floors, walls and stairs are triangle-mesh
  colliders, and the controller sweeps the capsule through them by collide and slide
  ([`crates/simbiguity-physics/src/character.rs`](crates/simbiguity-physics/src/character.rs);
  bridge: [`crates/simbiguity-walk-wasm`](crates/simbiguity-walk-wasm)).
- [Outdoor worlds to the horizon](site/demos/landscape/) — a 4 km procedural mountain
  landscape rendered with seven concentric geometry clipmap rings whose vertex count never
  grows with world size ([`crates/simbiguity-render/src/clipmap.rs`](crates/simbiguity-render/src/clipmap.rs)),
  10,000 instanced boulders with per-instance 3D transforms, frustum culling, screen-size
  LOD and octahedral billboard impostors, and Rayleigh plus aerosol aerial perspective
  ([`crates/simbiguity-render/src/media.rs`](crates/simbiguity-render/src/media.rs)). Walk
  the hills in first person or fly high to inspect the crack-free rings. Needs a browser
  that can render into floating-point images.
- [One walkable world](site/demos/world/) — step out of a furnished cottage built from the prop kit onto a 4 km geometry-clipmap
  landscape under one live sun ([`crates/simbiguity-render-wasm/src/world.rs`](crates/simbiguity-render-wasm/src/world.rs)).
  Exterior portals cull the outdoor terrain and boulders when the front door is shut and
  hide the cottage interior when you walk away, while a single eye auto-exposure adapts
  smoothly across the threshold and outer rings, boulders, watershed fields and scanned
  textures stream in without dropping a frame.
- [Flocks and schools: emergence of collective motion](site/demos/flocks/) — five thousand
  starlings wheeling at dusk under `simbiguity-weather` wind while a steerable falcon drives
  flash-expansion waves, a school of sardines parting around a predator and reef boulders,
  the Vicsek (1995) order-to-chaos phase transition paired with a live `simbiguity-plot`
  order-parameter chart, and a lone starling baseline (`simbiguity-flocks` via
  [`crates/simbiguity-flocks-wasm`](crates/simbiguity-flocks-wasm)).
- [Botanical garden: trees that grow toward the light](site/demos/garden/) — oak, birch,
  maple, pine, apple and hedge shrubs grown from a seedling by space colonisation and
  shadow-voxel light competition, thickened by Leonardo's pipe model (`r² = Σrᵢ²`), clothed
  with golden-angle phyllotaxis leaves (137.508°), and coloured through the seasons from
  PROSPECT chlorophyll, carotenoid and anthocyanin spectra with back-lit PBR diffuse
  translucency, modal branch wind sway, ArchiSimple roots that bend toward wetter soil
  (hydrotropism) and draw Feddes water uptake from a coupled `simbiguity-moisture` Richards
  cut-away profile (wilting below −1.5 MPa), and a live 380–780 nm `simbiguity-plot`
  reflectance curve (`simbiguity-plants` via
  [`crates/simbiguity-plants-wasm`](crates/simbiguity-plants-wasm)).
- [Forests over centuries: gap dynamics & succession](site/demos/forest/) — photoreal 3D stand, sun shafts through gaps, seasonal colour — individual-based
  JABOWA / SORTIE forest gap model (`simbiguity-plants::forest` via
  [`crates/simbiguity-plants-wasm`](crates/simbiguity-plants-wasm)): scrub 500 years as
  pioneer birch and Scots pine flood a clearing, shade-tolerant beech overtake basal area
  under Beer–Lambert canopy extinction (`I/I₀ = exp(−k·LAI)`) with instanced sun shadows,
  froxel sun shafts, PROSPECT seasonal leaf colour, storm windthrow gaps with mossy logs,
  Yoda's −3/2 self-thinning, and on-demand `Forest::to_plant(id)` expansion.
- [Winter garden: snow, freezing ponds & six-armed snowflakes](site/demos/winter/) — a cottage, steep shed, fence,
  garden pond, and interactive snowflake crystal studio through winter weather.
  [`crates/simbiguity-snow`](crates/simbiguity-snow) accumulates snow by upward exposure
  `max(0, n·up)` below `+1 °C`, sheds slopes steeper than `50°`, compacts snowpack while
  conserving SWE (Hedstrom–Pomeroy & Anderson), melts south-facing roofs first by surface
  energy balance (`L_f = 334 kJ/kg`), freezes the pond by Stefan's law, and grows six-fold
  symmetric snow crystals by temperature and supersaturation via Reiter (2005) and
  Gravner–Griffeath (2009) along the Nakaya–Libbrecht morphology diagram
  (bridge: [`crates/simbiguity-snow-wasm`](crates/simbiguity-snow-wasm)).
- [Moist air: dew, fog, rising parcels & cumulus clouds](site/demos/clouds/) — drag surface
  temperature and dew point on a skew-T diagram to watch a lifted parcel cool at `9.77 K/km`
  dry and `~4.3 K/km` moist above its LCL (`125 m/°C` Espy rule), growing a shallow
  fair-weather cumulus under an inversion cap or a towering cumulonimbus anvil with large CAPE;
  step a clear calm night from dew before midnight (or hoar frost below `0 °C`) to radiation fog
  by dawn; and watch a sealed jar evaporate to `100%` RH and mist a cold lid
  ([`crates/simbiguity-weather/src/moist`](crates/simbiguity-weather/src/moist);
  bridge: [`crates/simbiguity-weather-wasm`](crates/simbiguity-weather-wasm)).
- [Sand, gravel and soil](site/demos/granular/) — dry sand pouring through an hourglass at
  a steady Beverloo rate regardless of fill height, cones piling at their static angle of
  repose, damp sandcastles held steeply by moisture-scaled capillary bridges, volume-conserving
  beach footprints on a 64×64 deformable height field, and a steel ball cratering a sand bed
  ([`crates/simbiguity-physics/src/granular.rs`](crates/simbiguity-physics/src/granular.rs),
  [`ground_field.rs`](crates/simbiguity-physics/src/ground_field.rs);
  bridge: [`crates/simbiguity-physics-wasm`](crates/simbiguity-physics-wasm)).
- [Hemodynamics: delayed blood flow & arterial pulse](site/demos/hemodynamics/) — click a
  neural timeline to watch the SPM canonical double-gamma HRF peak near 5 s and dip near
  15.5 s, compare two events 1 s apart (blurred into one bump) against 10 s apart (two
  peaks), inspect the nonlinear four-state Balloon–Windkessel compartments (Grubb's law
  `v = f^0.32` and Angelo Mosso's head-tipping blood volume in millilitres), and stiffen
  Otto Frank's arterial Windkessel to watch pulse pressure double at unchanged MAP
  ([`crates/simbiguity-hemodynamics`](crates/simbiguity-hemodynamics);
  bridge: [`crates/simbiguity-hemodynamics-wasm`](crates/simbiguity-hemodynamics-wasm)).
- [Neurons: membranes, axons & small networks](site/demos/neurons/) — inject subthreshold or
  suprathreshold pulses into a 1952 Hodgkin–Huxley membrane to watch the +40 mV spike, `m/h/n`
  gates, and refractory period beside a leaky integrate-and-fire `f–I` curve (1.5 nA rheobase,
  72.13 Hz at 2 nA); time a propagating spike along a squid giant axon with Helmholtz's 1850
  two-site latency subtraction, cool or warm it with Q10 = 3 kinetics, and toggle myelin to see
  saltatory conduction leap node to node at >5× bare speed; or couple two mutually inhibiting
  neurons into a 180° anti-phase half-centre oscillator
  ([`crates/simbiguity-neurons`](crates/simbiguity-neurons);
  bridge: [`crates/simbiguity-neurons-wasm`](crates/simbiguity-neurons-wasm)).
- [Turbid media: skin, blood, milk, wax & fNIRS](site/demos/turbid/) — trace seeded MCML photon
  paths inside a scattering slab alongside the analytic source–detector sensitivity banana and
  Farrell–Patterson–Wilson dipole reflectance; inspect a 4-layer head fNIRS probe where brain
  activation drives opposing 760 nm and 850 nm shifts across Prahl's ~800 nm isosbestic point
  and an 8 mm short channel strips scalp contamination; or hold a finger before a candle to see
  red pass through while blue dies at the surface beside Milk, Marble, and Skin halos
  cross-checked against `simbiguity-materials`
  ([`crates/simbiguity-turbid`](crates/simbiguity-turbid);
  bridge: [`crates/simbiguity-turbid-wasm`](crates/simbiguity-turbid-wasm)).
- [Wind field: boundary layer, ridge speed-up & travelling gusts](site/demos/wind/) — explore a
  seeded 3D mass-consistent wind field over a valley, ridge, and forest edge with the neutral
  logarithmic boundary layer (`u(z) = (u*/κ)·ln((z − d)/z₀)`), Sherman variational projection
  (`∇·v ≤ 10⁻⁶ s⁻¹`, Taylor–Lee crest speed-up `ΔS ≈ 1.6·H/L`), Kaimal-spectrum frozen turbulence
  rolling across swaying meadow grass via `GrassField::step_with`, and a live vertical speed
  profile chart
  ([`crates/simbiguity-wind`](crates/simbiguity-wind);
  bridge: [`crates/simbiguity-wind-wasm`](crates/simbiguity-wind-wasm)).
- [Caustics: dancing light on a pool floor](site/demos/caustics/) — touch or drag a live
  `simbiguity-waves` ripple tank to watch each wave crest refract sunlight by Snell's law
  (`n = 1.333`) with Fresnel transmission (`97.96%` at normal incidence) into bright moving
  caustic nets while conserving total floor power (`1.000×` mean irradiance), or switch to a
  single-bump spherical water lens (`R = 0.25 m`) to watch light focus sharply at
  `f = nR/(n−1) = 1.00 m` and blur beyond it
  ([`crates/simbiguity-optics/src/caustics.rs`](crates/simbiguity-optics/src/caustics.rs);
  bridge: [`crates/simbiguity-optics-wasm`](crates/simbiguity-optics-wasm)).
- [Wind-blown sand and snow: saltation, ripples & migrating dunes](site/demos/dunes/) — watch a
  flat desert sand sheet self-organise under Werner (1995) slab saltation, 15° lee shadow zones,
  and angle-of-repose slip-face avalanching into migrating barchan crescents whose speed scales
  inversely with height (`c ∝ Q / H`); drop wind below Bagnold's threshold (`u*t ≈ 0.22 m/s`)
  for zero transport; place a snow fence to grow a steep lee drift; or reverse wind 180° to
  watch crests invert, paired with a live Bagnold `Q ∝ (u* − u*t)³` flux chart
  ([`crates/simbiguity-aeolian`](crates/simbiguity-aeolian);
  bridge: [`crates/simbiguity-aeolian-wasm`](crates/simbiguity-aeolian-wasm)).
- [Lava flows that slow and freeze: cooling Bingham gravity currents](site/demos/lava/) — open a
  volcanic flank vent to watch hot tholeiitic basalt channel downslope under depth-averaged
  Jeffreys/Bingham flow (`uJ = ρgH²sinα/(3μ)`), cool by `εσT⁴` radiation and ground conduction
  into dark raised levées, shut off the vent to watch the glowing front cool from yellow to black
  and stall at its yield depth (`hc = τy/(ρg sin α)`), or compare runny basalt beside sticky
  andesite at identical effusion rates
  ([`crates/simbiguity-lava`](crates/simbiguity-lava);
  bridge: [`crates/simbiguity-lava-wasm`](crates/simbiguity-lava-wasm)).
- [Trails that organise a crowd: ant foraging & slime-mould networks](site/demos/ants/) — watch
  foraging ants solve Deneubourg's asymmetric double bridge (`> 80%` traffic on the short branch
  at 2:1 length ratio via `(k+A)ⁿ/((k+A)ⁿ+(k+B)ⁿ)`), paint obstacles or relocate food so old
  pheromone trails evaporate and reroute, drop oat flakes for 2,400 Jones (2010) *Physarum*
  agents to weave protoplasmic veins, and watch Tero (2007) adaptive Poiseuille tubes prune
  Nakagaki's maze to Dijkstra's exact shortest path (`1.000×`)
  ([`crates/simbiguity-stigmergy`](crates/simbiguity-stigmergy);
  bridge: [`crates/simbiguity-stigmergy-wasm`](crates/simbiguity-stigmergy-wasm)).
- [Epidemics on contact networks: SIR spread, R0, herd immunity & vaccination](site/demos/epidemics/) — watch an illness spread across a village of contacts beside the exact Kermack–McKendrick
  SIR differential equation (`z = 1 − exp(−R0 z)`, herd immunity `1 − 1/R0`), set `R0` just
  above 1 to see seeded Gillespie stochastic fade-outs vs full outbreaks, vaccinate hubs vs
  random villagers on a Barabási–Albert scale-free network, and flatten the peak with
  distancing and case isolation
  ([`crates/simbiguity-epidemics`](crates/simbiguity-epidemics);
  bridge: [`crates/simbiguity-epidemics-wasm`](crates/simbiguity-epidemics-wasm)).
- [Glaciers that flow and carve: shallow-ice flow, mass balance & valley carving](site/demos/glaciers/) — grow an alpine valley glacier from high-altitude snowfields under Glen's flow law
  (`n = 3`, Cuffey & Paterson rate factor `A(T)`) and linear elevation mass balance
  around the equilibrium-line altitude (ELA), warm the climate across a century to watch
  the glacier tongue retreat past dated historical moraine markers, and fast-forward
  millennia of Weertman basal sliding and bedrock abrasion to carve a steep V-shaped
  river valley into a broad U-shaped glacial trough
  ([`crates/simbiguity-glaciers`](crates/simbiguity-glaciers);
  bridge: [`crates/simbiguity-glaciers-wasm`](crates/simbiguity-glaciers-wasm)).
- [Animal coat patterns: Turing stripes, spots & ringed tails](site/demos/patterns/) — watch
  Schnakenberg, Gray–Scott, and Gierer–Meinhardt reaction–diffusion patterns self-organise from
  uniform noise into leopard spots whose 2D-FFT wavelength matches linear stability theory
  (`λ* = 2π / k_peak`); compare a spotted wide body against a tapering tail cylinder where
  circumferential modes exit the unstable band to force Murray's (1981) transverse rings; click
  the Pearson (1993) `(F, k)` map to explore dividing mitosis droplets, zebra stripes, pufferfish
  mazes, and giraffe polygons; or lower the diffusion ratio below `d_c` to watch the dispersion
  band close and spots dissolve back to uniform
  ([`crates/simbiguity-morphogenesis`](crates/simbiguity-morphogenesis);
  bridge: [`crates/simbiguity-morphogenesis-wasm`](crates/simbiguity-morphogenesis-wasm)).
- [Polar aurora & magnetospheric curtains: dipole particle trapping & spectral emission](site/demos/aurora/) — watch solar-wind electrons spiral along Earth's magnetic dipole field lines under
  the energy-conserving Boris pusher, mirror or precipitate through the analytical
  loss cone (`sin² α_lc = B_eq / B_atm`), and excite altitude-stratified atomic
  oxygen (`557.7 nm` green, collisionally quenched `630.0 nm` crimson) and molecular
  nitrogen (`427.8 nm` violet) aurora curtains folded by Kelvin-Helmholtz shear waves
  and reflected across a calm nocturnal arctic fjord
  ([`crates/simbiguity-aurora`](crates/simbiguity-aurora);
  bridge: [`crates/simbiguity-aurora-wasm`](crates/simbiguity-aurora-wasm)).
- [Photorealistic 3D earthquakes: fault cutaway, P/S wavefronts & resonating buildings](site/demos/quakes/) — orbit a photoreal 3D cutaway crust block beneath a sunlit valley town where 2-, 6- and
  20-storey buildings sway as Newmark-β SDOF oscillators (`T_n ≈ 0.1·N s`) so mid-rise rows
  resonate hardest under the 1.6 Hz S-wave carrier, watch slipping OFC fault patches flash
  and radiate P/S wavefronts (`Vp = 6.0`, `Vs = 3.5 km/s`), triangulate epicentres from
  three hillside seismographs, and compare Joyner–Boore attenuation across distance
  ([`crates/simbiguity-quakes`](crates/simbiguity-quakes);
  bridge: [`crates/simbiguity-quakes-wasm`](crates/simbiguity-quakes-wasm)).
- [Breaking ocean surf, rip currents & coastal swash](site/demos/surf/) — watch incoming ocean swell shoal over a 3D sloping beach under exact gravity-wave
  dispersion (`ω² = g·k·tanh(k·h)`) and Snell's law refraction, pitch into spilling
  or translucent backlit turquoise plunging barrels governed by the Iribarren number,
  drive radiation-stress wave setup and offshore rip-current jets through sandbar
  gaps (click the water to drop fluorescent Rhodamine dye and drifter buoys), and
  wash up glistening wet sand along the swash zone
  ([`crates/simbiguity-surf`](crates/simbiguity-surf);
  bridge: [`crates/simbiguity-surf-wasm`](crates/simbiguity-surf-wasm)).
- [Snow avalanches & granular debris flows: Voellmy-Salm & Savage-Hutter](site/demos/avalanche/) — trigger a crisp snow-slab crown fracture on a sunlit 38° alpine mountain face and watch
  depth-averaged Voellmy-Salm and Savage-Hutter shallow granular flow accelerate down a
  couloir, entrain basal snowpack, loft a billowing backlit powder-snow suspension cloud,
  split around clickable V-shaped village deflection berms, and arrest cleanly on the
  gentle valley runout fan
  ([`crates/simbiguity-avalanche`](crates/simbiguity-avalanche);
  bridge: [`crates/simbiguity-avalanche-wasm`](crates/simbiguity-avalanche-wasm)).
- [Wildfire: Rothermel spread with wind, slope & dry fuel](site/demos/wildfire/) — ignite a hillside of grass, chaparral, and timber driven by Rothermel's (1972) surface
  spread equation, Anderson's (1983) elliptical expansion, Finney's (2002) minimum travel
  time, and Byram's flame length — compare still-air circles, wind-driven ellipses, uphill
  runs, and firebreaks holding or breached by wind-borne embers
  ([`crates/simbiguity-wildfire`](crates/simbiguity-wildfire);
  bridge: [`crates/simbiguity-wildfire-wasm`](crates/simbiguity-wildfire-wasm)).
- [Evolution & Peppered Moth](site/demos/evolution/) — Population genetics in a 3D woodland: Hardy-Weinberg equilibrium, exact Wright-Fisher genetic drift, Kimura fixation, mutation-selection balance, spatial clines, and the peppered moth (*Biston betularia*) darkening on soot-blackened bark
  ([`crates/simbiguity-evolution`](crates/simbiguity-evolution);
  bridge: [`crates/simbiguity-evolution-wasm`](crates/simbiguity-evolution-wasm)).
- [Soap films and bubbles](site/demos/films/) — watch an iridescent soap bubble drain under gravity and capillary suction through
  exact Airy interference colours down to a 30 nm black film before popping, stretch
  a minimal-surface catenoid between two rings until it snaps to two flat discs at
  `h/R ≈ 1.3255`, inspect six tetrahedral films relaxing to Plateau's `120°` and
  `109.47°` laws, and watch a 2D foam coarsen under von Neumann's law
  `dA/dt = (π/3)κ(n − 6)`
  ([`crates/simbiguity-films`](crates/simbiguity-films);
  bridge: [`crates/simbiguity-films-wasm`](crates/simbiguity-films-wasm)).
- [Caves and groundwater: Darcy flow, wells and springs, karst dissolution & stalactites](site/demos/caves/) — infiltrate rain into a 3D cutaway limestone hillside to watch a Dupuit water-table
  mound rise and feed hill-foot springs, pump a well to pull down a logarithmic Thiem
  cone of depression, fast-forward ten thousand years of Dreybrodt–Palmer carbonate
  dissolution until one fracture breaks through into a cave passage, and explore a
  headlamp-lit cavern growing dripping stalactites and stalagmites over millennia
  ([`crates/simbiguity-groundwater`](crates/simbiguity-groundwater);
  bridge: [`crates/simbiguity-groundwater-wasm`](crates/simbiguity-groundwater-wasm)).
- [Freezing lakes and sea ice: 4 °C turnover, brine, safe loads, ridges & leads](site/demos/frozen-lake/) — watch a freshwater lake turn over at its 3.98 °C density maximum (Tanaka 2001) into
  inverse stratification under clear glassy black ice with trapped bubble strings and cracks,
  blanket the ice with insulating snow until negative freeboard floods into white snow-ice,
  slide ice thickness past Gold's safe-load limits (`P = A h²`) for a walker, snowmobile,
  and car, and switch to a 35 psu polar sea freezing at −1.92 °C (UNESCO 1983) with
  sinking brine plumes, wind-piled pressure ridges, and steaming open leads
  ([`crates/simbiguity-ice`](crates/simbiguity-ice);
  bridge: [`crates/simbiguity-ice-wasm`](crates/simbiguity-ice-wasm)).
- [Hurricanes: Coriolis, Holland eyewall, potential intensity, landfall decay & storm surge](site/demos/hurricanes/) — spin up a Category 4 tropical cyclone over a 3D sunlit Caribbean sea from first-principles
  Coriolis rotation, gradient-wind balance, and the Holland (1980) radial profile; drop into
  the calm eye stadium under blue sky; sweep sea-surface and outflow temperature to shift
  Emanuel potential intensity coupled via `simbiguity-weather`; cross the equator to flip spin;
  and steer the storm ashore to watch Kaplan–DeMaria (1995) landfall decay and first-order
  coastal storm surge climb
  ([`crates/simbiguity-hurricanes`](crates/simbiguity-hurricanes);
  bridge: [`crates/simbiguity-hurricanes-wasm`](crates/simbiguity-hurricanes-wasm)).
- [Orbits & the solar system: Kepler's laws, symplectic n-body, Lagrange points, Hohmann transfers & resonances](site/demos/orbits/) — integrate the solar system with symplectic leapfrog, Yoshida4, and Wisdom-Holman integrators, watch Mercury sweep equal areas, fly a Hohmann transfer to Mars, park Trojans at Jupiter's L4/L5, and watch Pluto's 3:2 resonance protect it from Neptune
  ([`crates/simbiguity-orbits`](crates/simbiguity-orbits);
  bridge: [`crates/simbiguity-orbits-wasm`](crates/simbiguity-orbits-wasm)).
<!-- demos:end -->

To run them locally you need the `wasm32-unknown-unknown` target
(`rustup target add wasm32-unknown-unknown`) and Python 3 for a static server:

```sh
sh scripts/build-site.sh            # builds the .wasm into site/pkg/
python3 -m http.server -d site 8000 # then open http://localhost:8000
```

The demo pages' logic has its own tests, run with Node 22 or newer (no npm install needed):
`node --test "site/**/*.test.js"`.

### Engine status page

[`site/status/`](site/status/) lists everything the engines can do, each with its live
demo and the tests that prove it, plus every test in the workspace with the comment written
above it. Its data, `site/status/report.json`, is generated on deploy and not committed. To
build it locally:

```sh
cargo run -p xtask -- site-report   # runs every crate's tests, writes site/status/report.json
```

Capabilities are declared next to the code in each crate's `capabilities.toml`.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

<!-- codeyam:run-and-edit:start d=e0ed0650698f -->
## Develop this project with codeyam-editor

This project is built with [codeyam-editor](https://codeyam.com) — code and runnable data scenarios are authored side by side against a live preview.

```bash
# Clone the repo
git clone https://github.com/jaredcosulich/simbiguity && cd simbiguity

# Install codeyam-editor
npm install -g @codeyam-editor/codeyam-editor@latest

# Launch the editor (split-screen terminal + live preview)
codeyam-editor start
```
<!-- codeyam:run-and-edit:end -->

### Git hooks

Run once after cloning to install the local pre-push guard that blocks unfinalized pushes to `main` (it chains cleanly alongside codeyam's managed hook without setting `core.hooksPath`):

```sh
sh scripts/install-git-hooks.sh
```

<!-- codeyam:scenario-gallery:start d=34e8f0bd9704 -->
## Scenario gallery

States captured as runnable scenarios with codeyam-editor:

### Acoustics - In the Library Door Open

<img src=".codeyam/scenarios/screenshots/acoustics-in-the-library-door-open--desktop.png" alt="Acoustics - In the Library Door Open" width="280">

The same spot with the door open: the clock is tens of decibels louder in every band and the tone is clear, because the doorway lets everything through.

### Circuit 3D Parallel - Working

<img src=".codeyam/scenarios/screenshots/circuit-3d-parallel-working.png" alt="Circuit 3D Parallel - Working" width="280">

Parallel branches with current visibly splitting, frozen at t=2.5 s so every capture shows the same frame: three bulbs glowing with bloom halos over a dark background.

### Analogies - Heavily Damped

<img src=".codeyam/scenarios/screenshots/analogies-heavily-damped--desktop.png" alt="Analogies - Heavily Damped" width="280">

Analogies demo heavily damped (c = 5).

### Physics Engine Demo

<img src=".codeyam/scenarios/screenshots/physics-engine-demo.png" alt="Physics Engine Demo" width="280">

Demonstrates physics features

### Ants - Double Bridge Short Branch Dominates

<img src=".codeyam/scenarios/screenshots/ants-double-bridge-short-branch-dominates--desktop.png" alt="Ants - Double Bridge Short Branch Dominates" width="280">

Goss & Deneubourg (1989) asymmetric double-bridge experiment (2:1 branch ratio): outbound and returning ants self-organise over the shared TrailField until >80% of traffic converges onto the upper short branch while the longer detour fades.

### Aurora - Dipole Magnetic Bottle

<img src=".codeyam/scenarios/screenshots/aurora-dipole-magnetic-bottle--desktop.png" alt="Aurora - Dipole Magnetic Bottle" width="280">

3D Earth magnetic dipole field-line cage (L = 3.5, 4.8, 6.2) with glowing polar auroral ovals, live Boris-integrated trapped electrons mirroring between hemispheres, and loss-cone electrons precipitating into the polar caps.

### Avalanche - Dry-Snow Slab and Powder Cloud

<img src=".codeyam/scenarios/screenshots/avalanche-dry-snow-slab-and-powder-cloud--desktop.png" alt="Avalanche - Dry-Snow Slab and Powder Cloud" width="280">

Crisp snow-slab fracture crown opening on a sunlit 38-degree alpine mountain face as a fast Voellmy-Salm dense core (mu = 0.155, xi = 2000 m/s^2) entrains basal snowpack and lofts a billowing backlit volumetric powder-snow suspension cloud toward the valley floor.

### Ball pit settled

<img src=".codeyam/scenarios/screenshots/ball-pit-settled--desktop.png" alt="Ball pit settled" width="280">

Ball pit settled.
<!-- codeyam:scenario-gallery:end -->
