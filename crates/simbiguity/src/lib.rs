//! # simbiguity
//!
//! An open source simulation engine by The Ambiguity Project.
//!
//! This is the umbrella crate. Each engine lives in its own small,
//! independently importable crate (`simbiguity-math`, `simbiguity-core`,
//! `simbiguity-circuits`, `simbiguity-anim`, …); this crate re-exports them
//! behind feature flags so a project can depend on one name and opt in to
//! just the engines it needs:
//!
//! ```toml
//! simbiguity = { version = "0.3", default-features = false, features = ["physics", "render"] }
//! ```
//!
//! Start with [`prelude`] for the common names. The crate's `examples/`
//! folder shows engines working together in one small world;
//! `room_with_a_falling_book.rs` loads a room once, takes oak, paper and
//! wool from the material catalog, drops a book onto a table and draws one
//! frame (`cargo run -p simbiguity --example room_with_a_falling_book
//! --features physics,render,geometry,materials`).
//!
//! **Combining engines is your program's job.** Engines never depend on one
//! another; your code steps them on one clock ([`core::Lockstep`]) and
//! passes plain numbers between them (a mass in kg, a friction
//! coefficient, a position in metres). The habits every crate shares (`new`
//! plus small builders, one error enum per crate, newtype ids, the
//! [`core::Simulation`] contract, SI units) are written down in
//! `ARCHITECTURE.md`, and the versioning promise is in `CHANGELOG.md`.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Vectors, quaternions, matrices, the dense linear solver and deterministic
/// float functions (`simbiguity-math`).
#[cfg(feature = "math")]
pub use simbiguity_math as math;

/// The `Simulation` contract, snapshots, the fixed clock, the seeded RNG and
/// the lockstep runner (`simbiguity-core`).
#[cfg(feature = "core")]
pub use simbiguity_core as core;

/// The DC circuit engine: batteries, resistors, bulbs, switches and wires,
/// solved by Modified Nodal Analysis ([`simbiguity_circuits`]).
#[cfg(feature = "circuits")]
pub use simbiguity_circuits as circuits;

/// The physics engine: particles, springs, rods ([`simbiguity_physics`]).
#[cfg(feature = "physics")]
pub use simbiguity_physics as physics;

/// The time-series plot rendering logic (`simbiguity-plot`).
#[cfg(feature = "plot")]
pub use simbiguity_plot as plot;

/// The wave engine: vibrating strings, organ pipes and a 2D ripple tank,
/// with audio out ([`simbiguity_waves`]).
#[cfg(feature = "waves")]
pub use simbiguity_waves as waves;

/// Room acoustics and spatial audio computed from the room: Sabine and
/// Eyring reverberation, sound through walls and doorways, distance, and
/// impulse responses ([`simbiguity_audio`]).
#[cfg(feature = "audio")]
pub use simbiguity_audio as audio;

/// Polar aurora and magnetospheric curtains: exact magnetic dipole field,
/// symplectic Boris particle trapping, loss-cone precipitation, altitude-layered
/// spectral emission (557.7 / 630.0 / 427.8 nm) and Kelvin-Helmholtz folding
/// curtains ([`simbiguity_aurora`]).
#[cfg(feature = "aurora")]
pub use simbiguity_aurora as aurora;

/// Snow avalanches and granular debris flows: depth-averaged Voellmy-Salm and
/// Savage-Hutter shallow granular flow, Rankine active/passive earth pressure,
/// basal snowpack entrainment, exact stick-stop runout arrest, and coupled
/// suspended powder-snow clouds (`simbiguity-avalanche`).
#[cfg(feature = "avalanche")]
pub use simbiguity_avalanche as avalanche;

/// Floating lake and sea ice covers: freshwater 4 °C density maximum and autumn
/// turnover, UNESCO EOS-80 seawater freezing and brine rejection, Stefan /
/// Anderson / Lebedev ice growth with snow insulation and flooding, Gold's
/// safe-load rule, and 2D pack-ice drift, pressure ridges, and leads
/// ([`simbiguity_ice`]).
#[cfg(feature = "ice")]
pub use simbiguity_ice as ice;

/// The sun and sky: solar position from date, time and place, sunlight
/// through the atmosphere, and clear-sky colour ([`simbiguity_sky`]).
#[cfg(feature = "sky")]
pub use simbiguity_sky as sky;

/// Geometric optics: images from lenses, pinholes and mirrors, with their
/// brightness and blur, and the camera obscura ([`simbiguity_optics`]).
#[cfg(feature = "optics")]
pub use simbiguity_optics as optics;

/// Bioelectric fields: EEG scalp potentials, MEG magnetic fields (Sarvas),
/// ECG limb leads (Einthoven), and the non-unique inverse problem
/// ([`simbiguity_bioelectric`]).
#[cfg(feature = "bioelectric")]
pub use simbiguity_bioelectric as bioelectric;

/// The puzzle engine: levels, goals checked against any simulation, and
/// undo/redo built on snapshots ([`simbiguity_puzzle`]).
#[cfg(feature = "puzzle")]
pub use simbiguity_puzzle as puzzle;

/// The renderer: meshes, materials, lights and cameras compiled into a flat
/// draw-command buffer any backend can replay (`simbiguity-render`).
#[cfg(feature = "render")]
pub use simbiguity_render as render;

/// Perceptual image comparison (**FLIP**, Andersson et al. 2020), CPU live
/// shading, and deterministic path-traced reference rendering
/// (`simbiguity-reference`).
///
/// ```
/// # #[cfg(feature = "reference")] {
/// use simbiguity::reference::{flip, RgbImage};
///
/// let black = RgbImage::solid(8, 8, [0.0, 0.0, 0.0]);
/// let white = RgbImage::solid(8, 8, [1.0, 1.0, 1.0]);
/// let (same, _) = flip(&black, &black);
/// let (contrast, _) = flip(&black, &white);
/// assert!(same < 1e-9);
/// assert!((contrast - 1.0).abs() < 0.01);
/// # }
/// ```
#[cfg(feature = "reference")]
pub use simbiguity_reference as reference;

/// Animation maths: easing, tweens, keyframe tracks, timelines and springs
/// (`simbiguity-anim`).
#[cfg(feature = "anim")]
pub use simbiguity_anim as anim;

/// Procedural textures from a formula and a seed: noise, normal maps and a
/// small material library (`simbiguity-texture`).
#[cfg(feature = "texture")]
pub use simbiguity_texture as texture;

/// Procedural architectural prop kit: real-dimension furniture, mouldings,
/// fixtures, clutter and period rooms (`simbiguity-props`).
#[cfg(feature = "props")]
pub use simbiguity_props as props;

/// The weather: cloud cover, rain, wind and gusts, temperature and
/// humidity through a day, seeded or scripted ([`simbiguity_weather`]).
#[cfg(feature = "weather")]
pub use simbiguity_weather as weather;

/// The shared material catalog: how oak, brick, brass or wool look, slide,
/// hold heat and soak up sound, with a source for every number
/// (`simbiguity-materials`).
#[cfg(feature = "materials")]
pub use simbiguity_materials as materials;

/// Colour as physics: spectra, illuminants and black bodies, the CIE 1931
/// observer, ΔE 2000, measured historical pigments and Kubelka–Munk paint
/// mixing (`simbiguity-colour`).
#[cfg(feature = "colour")]
pub use simbiguity_colour as colour;

/// Signal processing: sampling and aliasing, RBJ biquad and zero-phase
/// filters, Welch power spectra, trial epoching and averaging, cross-correlation,
/// coherence, phase locking, and robust scaling (`simbiguity-signals`).
#[cfg(feature = "signals")]
pub use simbiguity_signals as signals;

/// The heat engine: cups, walls and rooms as thermal masses joined by
/// conduction, convection and radiation, the thermal twin of an RC circuit
/// ([`simbiguity_thermal`]).
#[cfg(feature = "thermal")]
pub use simbiguity_thermal as thermal;

/// The shared geometry every engine and the renderer accept: one triangle
/// mesh, boxes, rays, transforms, a BVH, surface area and volume, and the
/// `.sbmesh` model file (`simbiguity-geometry`).
#[cfg(feature = "geometry")]
pub use simbiguity_geometry as geometry;

/// The fluid engine: smoke, steam and air currents by Stam's stable
/// fluids, with buoyancy so hot air rises ([`simbiguity_fluids`]).
#[cfg(feature = "fluids")]
pub use simbiguity_fluids as fluids;

/// The classical ciphers engine ([`simbiguity_ciphers`]).
#[cfg(feature = "ciphers")]
pub use simbiguity_ciphers as ciphers;

/// The hemodynamics engine: the canonical fMRI hemodynamic response function,
/// the four-state Balloon–Windkessel model and Otto Frank's arterial
/// windkessel ([`simbiguity_hemodynamics`]).
#[cfg(feature = "hemodynamics")]
pub use simbiguity_hemodynamics as hemodynamics;

/// The chemistry engine: reaction rates by half-life, Arrhenius and light
/// dose, for ink that browns, paper that scorches and paint that fades
/// ([`simbiguity_chemistry`]).
#[cfg(feature = "chemistry")]
pub use simbiguity_chemistry as chemistry;

/// The moisture engine: capillary uptake by sorptivity, nonlinear Richards
/// diffusion, Magnus evaporation and advected solute staining / coffee rings
/// in porous sheets ([`simbiguity_moisture`]).
#[cfg(feature = "moisture")]
pub use simbiguity_moisture as moisture;

/// The collective-motion engine: topological Reynolds boids (starlings,
/// sardines, midges), predator flash-expansion and the Vicsek phase-transition
/// model ([`simbiguity_flocks`]).
#[cfg(feature = "flocks")]
pub use simbiguity_flocks as flocks;

/// The landscape-evolution engine: tectonic uplift, Braun–Willett implicit
/// stream-power river incision, Priority-Flood lakes, hillslope diffusion,
/// talus slumping, layered rock strata, and shallow-water storm gullies
/// ([`simbiguity_terrain`]).
#[cfg(feature = "terrain")]
pub use simbiguity_terrain as terrain;

/// The botanical growth and foliar optics engine: space colonisation,
/// shadow-voxel light competition, phototropism, Leonardo's pipe model,
/// golden-angle phyllotaxis, and PROSPECT seasonal leaf pigments
/// ([`simbiguity_plants`]).
#[cfg(feature = "plants")]
pub use simbiguity_plants as plants;

/// The snow and ice engine: snowfall accumulation by exposure and slope,
/// Hedstrom–Pomeroy density and Anderson compaction, energy-balance melting,
/// hoarfrost, and Stefan's law lake ice ([`simbiguity_snow`]).
#[cfg(feature = "snow")]
pub use simbiguity_snow as snow;

/// The ecology and Mendelian inheritance engine: Lotka–Volterra predator–prey
/// cycles, a three-species Conservatory garden food chain with extinction,
/// exact Punnett-square ratios, seeded crosses, and Pearson's chi-squared
/// ([`simbiguity_life`]).
#[cfg(feature = "life")]
pub use simbiguity_life as life;

/// The excitable-cell engine: leaky integrate-and-fire, the 1952 Hodgkin–Huxley
/// squid axon with Q10 temperature scaling, passive and active compartmental
/// cables, myelinated saltatory conduction, and alpha-synapse networks
/// ([`simbiguity_neurons`]).
#[cfg(feature = "neurons")]
pub use simbiguity_neurons as neurons;

/// The perception and psychophysics engine: Weber–Fechner and Stevens laws,
/// signal detection theory, psychometric functions and Levitt staircases,
/// ex-Gaussian reaction times with Donders/Hick laws, and V1 cortical
/// retinotopy ([`simbiguity_perception`]).
#[cfg(feature = "perception")]
pub use simbiguity_perception as perception;

/// The coupled-oscillator and neural-rhythm engine: Kuramoto phase networks,
/// two-oscillator Adler locking and beating, Wilson–Cowan excitatory–inhibitory
/// populations, Jansen–Rit cortical column alpha rhythm, and spatial
/// pulse-coupled firefly swarms ([`simbiguity_rhythms`]).
#[cfg(feature = "rhythms")]
pub use simbiguity_rhythms as rhythms;

/// Small, deterministic learning machines: least squares, ridge and logistic
/// regression, linear and attentive probes, k-means++, residual vector
/// quantisation, PCA, masked reconstruction, two-layer MLP, cross-validation
/// and power-law scaling curves ([`simbiguity_learn`]).
#[cfg(feature = "learn")]
pub use simbiguity_learn as learn;

/// Light transport in turbid media: diffusion theory, seeded Monte Carlo
/// photon tracing, Modified Beer–Lambert fNIRS spectroscopy, and cited
/// biological chromophore spectra ([`simbiguity_turbid`]).
#[cfg(feature = "turbid")]
pub use simbiguity_turbid as turbid;

/// 3D mass-consistent wind fields over terrain: logarithmic boundary layer,
/// Sherman variational projection over hills, aerodynamic roughness tables, and
/// Kaimal frozen spectral turbulence ([`simbiguity_wind`]).
#[cfg(feature = "wind")]
pub use simbiguity_wind as wind;

/// 2D shallow-water river and flood simulation over arbitrary terrain with
/// hydrostatic reconstruction, HLL fluxes, Manning friction, dam breaks, and
/// hydraulic jumps ([`simbiguity_rivers`]).
#[cfg(feature = "rivers")]
pub use simbiguity_rivers as rivers;

/// Legged locomotion for bipeds and quadrupeds: inverted-pendulum walking,
/// spring-loaded inverted pendulum (SLIP) running, coupled central pattern
/// generators, Froude-number gait transitions, and two-link leg IK
/// ([`simbiguity_locomotion`]).
#[cfg(feature = "locomotion")]
pub use simbiguity_locomotion as locomotion;

/// Dielectric breakdown model (DBM) for branching lightning bolts, Lichtenberg
/// figures, strike-point selection over terrain and buildings, rolling-sphere
/// protection zones, and thunder arrival timing ([`simbiguity_lightning`]).
#[cfg(feature = "lightning")]
pub use simbiguity_lightning as lightning;

/// Wind-blown sand and snow transport: Bagnold threshold friction velocity and
/// cube-law saltation flux, Werner cellular slab hopping, 15° lee shadow zones,
/// and angle-of-repose avalanching for ripples, barchan dunes and snow drifts
/// ([`simbiguity_aeolian`]).
#[cfg(feature = "aeolian")]
pub use simbiguity_aeolian as aeolian;

/// Cooling Bingham gravity-current lava flow over terrain: depth-averaged
/// Jeffreys/Bingham viscous flow with yield stress, Giordano et al. (2008)
/// VFT viscosity, radiative/conductive cooling, and crust growth
/// ([`simbiguity_lava`]).
#[cfg(feature = "lava")]
pub use simbiguity_lava as lava;

/// Turing reaction–diffusion coat patterns: Gray–Scott, Schnakenberg, and
/// Gierer–Meinhardt kinetics on periodic planes, cylinders, tapering tails,
/// and growing domains with linear-stability dispersion analysis
/// ([`simbiguity_morphogenesis`]).
#[cfg(feature = "morphogenesis")]
pub use simbiguity_morphogenesis as morphogenesis;

/// Ant foraging and *Physarum* slime-mould networks through stigmergy: shared
/// diffusing/evaporating pheromone trail fields, Deneubourg double-bridge ant
/// colonies, Jones motorised slime-mould agents, and Tero tube-adaptation
/// shortest-path flow networks ([`simbiguity_stigmergy`]).
#[cfg(feature = "stigmergy")]
pub use simbiguity_stigmergy as stigmergy;

/// Deterministic surface wildfire spread engine: Rothermel (1972) spread rates
/// across Anderson 13 and Scott & Burgan 40 fuel models, Anderson (1983)
/// elliptical fire shapes, Finney (2002) minimum-travel-time propagation, and
/// Byram fireline intensity and flame length ([`simbiguity_wildfire`]).
#[cfg(feature = "wildfire")]
pub use simbiguity_wildfire as wildfire;

/// Epidemics on populations and contact networks: deterministic SIR and SEIR
/// compartments, exact final size and herd immunity threshold, seeded
/// stochastic Gillespie SIR, Erdős–Rényi / Barabási–Albert / Watts–Strogatz
/// contact graphs, and vaccination, isolation, and distancing interventions
/// ([`simbiguity_epidemics`]).
#[cfg(feature = "epidemics")]
pub use simbiguity_epidemics as epidemics;

/// Earthquakes from sticking faults: single spring-block stick-slip,
/// Olami–Feder–Christensen (OFC) cellular faults, Burridge–Knopoff velocity-
/// weakening chains, Hanks–Kanamori moment magnitude, Aki *b*-value MLE,
/// S−P epicentre triangulation, and analytic P/S ground-shaking attenuation
/// ([`simbiguity_quakes`]).
#[cfg(feature = "quakes")]
pub use simbiguity_quakes as quakes;

/// Shallow-ice glacier dynamics over arbitrary terrain: Glen's flow law
/// (`n = 3`), Cuffey & Paterson rate factor `A(T)`, elevation mass balance
/// around the equilibrium-line altitude (ELA), Weertman basal sliding, and
/// glacial bedrock abrasion ([`simbiguity_glaciers`]).
#[cfg(feature = "glaciers")]
pub use simbiguity_glaciers as glaciers;

/// Subsurface hydrology and karst speleogenesis: 2D confined and unconfined
/// (Dupuit) finite-volume Darcy flow, Peaceman/Thiem pumping wells,
/// seepage-face springs, Plummer & Busenberg carbonate equilibrium chemistry,
/// Dreybrodt–Palmer fourth-order limestone dissolution, cubic-law karst
/// conduit breakthrough, and thin-film stalactite/stalagmite growth
/// ([`simbiguity_groundwater`]).
#[cfg(feature = "groundwater")]
pub use simbiguity_groundwater as groundwater;

/// Coastal surf-zone hydrodynamics: exact gravity-wave dispersion and shoaling,
/// Snell refraction, Iribarren breaker classification, McCowan and
/// Battjes–Janssen breaking dissipation, radiation stress, wave setup,
/// longshore drift, rip currents, and swash wetness (`simbiguity-surf`).
#[cfg(feature = "surf")]
pub use simbiguity_surf as surf;

/// Evolution & Peppered Moth: Population genetics: Hardy-Weinberg, Wright-Fisher drift, Kimura selection, mutation-selection balance, spatial clines, and peppered moth camouflage ([`simbiguity_evolution`]).
#[cfg(feature = "evolution")]
pub use simbiguity_evolution as evolution;

/// Soap Films and Bubbles: Soap-film drainage to black film, Airy interference colours, catenoid minimal surfaces, Plateau's laws, and 2D von Neumann foam coarsening ([`simbiguity_films`]).
#[cfg(feature = "films")]
pub use simbiguity_films as films;

/// Orbits & the solar system: Kepler's laws, symplectic n-body, Lagrange points, Hohmann transfers & resonances: integrate the solar system with symplectic leapfrog, Yoshida4, and Wisdom-Holman integrators, watch Mercury sweep equal areas, fly a Hohmann transfer to Mars, park Trojans at Jupiter's L4/L5, and watch Pluto's 3:2 resonance protect it from Neptune ([`simbiguity_orbits`]).
#[cfg(feature = "orbits")]
pub use simbiguity_orbits as orbits;

/// Hurricanes: Coriolis, gradient-wind balance, the Holland eyewall, potential intensity, landfall decay and storm surge over a 3D ocean ([`simbiguity_hurricanes`]).
#[cfg(feature = "hurricanes")]
pub use simbiguity_hurricanes as hurricanes;

/// 3D visual view of a DC circuit: component meshes, wire tubes, moving charge
/// particles and glowing bulbs (`simbiguity-circuits-view`).
#[cfg(feature = "circuits-view")]
pub use simbiguity_circuits_view as circuits_view;

/// Visual view turning `simbiguity-physics` worlds into `simbiguity-render`
/// scenes (`simbiguity-physics-view`).
#[cfg(feature = "physics-view")]
pub use simbiguity_physics_view as physics_view;

/// Playable DC-circuit puzzle levels built on `simbiguity-circuits` and
/// `simbiguity-puzzle` (`simbiguity-circuits-puzzle`).
#[cfg(feature = "circuits-puzzle")]
pub use simbiguity_circuits_puzzle as circuits_puzzle;

/// The names most programs need, in one `use`.
///
/// ```
/// use simbiguity::prelude::*;
///
/// // A quarter second is exact in binary, so one second is exactly four
/// // ticks. (With 1/60 s ticks, 0.05 s comes out as 2.999… ticks, and the
/// // clock rightly takes only two: it never runs a step it hasn't earned.)
/// let dt = Seconds::from_hz(4.0);
/// let mut clock = FixedClock::new(dt);
/// assert_eq!(clock.advance(Seconds(1.0)).steps, 4);
/// ```
///
/// Each engine's common types appear only when its feature is on. Names two
/// engines share (`Scene`, `Keyframe`, `Source`, `Portal`, `BodyId` in
/// physics, the renderer's own `Material`, `Aabb` and `Ray`) are left out so
/// that turning on another feature never makes a name ambiguous: reach those
/// through the engine's module, e.g. `simbiguity::render::Material` or
/// `simbiguity::physics::BodyId`.
pub mod prelude;

/// The simbiguity version this build was compiled from (the crate's
/// `Cargo.toml` version), for embedding projects and the status page to report.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Smoke-checks that the top-level `simbiguity` umbrella crate compiles and
    /// links its test binary cleanly.
    #[test]
    fn test_simbiguity() {
        let x = 1;
        assert_eq!(x, 1);
    }

    /// The published version must match the crate manifest, so the engine
    /// status page and embedding projects can report exactly which simbiguity
    /// build they are running.
    #[test]
    fn version_matches_the_crate_manifest() {
        assert_eq!(version(), env!("CARGO_PKG_VERSION"));
        assert!(!version().is_empty());
    }
}
