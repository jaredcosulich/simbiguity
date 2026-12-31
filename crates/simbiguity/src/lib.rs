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
pub mod prelude {
    #[cfg(feature = "core")]
    pub use simbiguity_core::{
        FieldError, FixedClock, GridField2, Lockstep, Rng, ScalarField2, Seconds, Simulation,
        Snapshot, Steppable, VectorField2, VectorGrid2,
    };
    #[cfg(feature = "math")]
    pub use simbiguity_math::{Mat4, Quat, Vec2, Vec3};

    #[cfg(feature = "colour")]
    pub use simbiguity_colour::{ColourError, Pigment, Spectrum};
    #[cfg(feature = "geometry")]
    pub use simbiguity_geometry::{Aabb, GeometryError, Transform, TriMesh};
    #[cfg(feature = "materials")]
    pub use simbiguity_materials::{Material, MaterialError};
    #[cfg(feature = "signals")]
    pub use simbiguity_signals::{Biquad, Cascade, Coherence, Psd, Signal, SignalError, Window};

    #[cfg(feature = "aeolian")]
    pub use simbiguity_aeolian::{
        bagnold_flux, threshold_friction_velocity, AeolianError, AeolianInput, AeolianSnapshot,
        AeolianState, BoundaryMode, DuneField, GrainMaterial,
    };
    #[cfg(feature = "audio")]
    pub use simbiguity_audio::{AudioError, PortalId, RoomId};
    #[cfg(feature = "aurora")]
    pub use simbiguity_aurora::{
        AuroraConfig, AuroraCurtainSim, AuroraError, AuroraInput, AuroraSnapshot, AuroraState,
        ChargedParticle, CurtainRay, DipoleField, EmissionModel, EmissionSample,
        ThermosphereDensity, TrajectoryOutcome,
    };
    #[cfg(feature = "avalanche")]
    pub use simbiguity_avalanche::{
        apply_voellmy_friction, compute_bed_geometry, hll_flux_1d, impact_pressure_pa,
        optical_density, rankine_earth_pressure, slab_factor_of_safety, voellmy_basal_stress,
        voellmy_terminal_velocity, will_arrest, AvalancheError, AvalancheField, AvalancheInput,
        AvalancheSample, AvalancheSnapshot, AvalancheState, BedGeometry,
        Boundary as AvalancheBoundary, PowderParams, VoellmyParams,
    };
    #[cfg(feature = "bioelectric")]
    pub use simbiguity_bioelectric::{
        BioelectricError, ConcentricSpheres, CurrentDipole, EcgLeads, HomogeneousSphere, LeadField,
        LeadSwap, Reference, Shell, Torso, VolumeConductor,
    };
    #[cfg(feature = "circuits")]
    pub use simbiguity_circuits::{Circuit, CircuitError, CircuitInput, CircuitSim};
    #[cfg(feature = "epidemics")]
    pub use simbiguity_epidemics::{
        basic_reproduction_number, effective_reproduction_number, final_size,
        herd_immunity_threshold, ContactNetwork, EpidemicsError, GillespieInput, GillespieSir,
        GillespieSirParams, GillespieState, HealthStatus, InterventionAction, NetworkEpidemic,
        NetworkEpidemicInput, NetworkEpidemicParams, NetworkEpidemicSnapshot, NetworkEpidemicState,
        PersonId, Seir, SeirInput, SeirParams, SeirState, Sir, SirInput, SirParams, SirState,
        TimedIntervention, VaccinationStrategy,
    };
    #[cfg(feature = "evolution")]
    pub use simbiguity_evolution::{
        bark_lightness_from_soot, camouflage_fitness, chi_squared_hw, expected_genotypes,
        fixation_probability, haldane_sweep_generations, mean_fixation_time_neutral,
        predation_survival, random_mating, recessive_equilibrium, sample_binomial, Cline,
        ClineInput, ClineSnapshot, ClineState, EvolutionError, Fitness, GenotypeFreqs, HwTest,
        MothMorph, Mutation, PepperedMoth, PepperedMothInput, PepperedMothSnapshot,
        PepperedMothState, Population, PopulationInput, PopulationSnapshot, PopulationState,
        PredatorModel,
    };
    #[cfg(feature = "films")]
    pub use simbiguity_films::{
        bubble_pressure, catenoid_area, catenoid_neck_radius, critical_separation_ratio,
        drop_pressure, film_colour_d65, film_colour_srgb, film_reflectance,
        first_order_peak_thickness, goldschmidt_ratio, gravity_similarity_thickness, is_black,
        newton_sequence, two_discs_area, von_neumann_rate, young_laplace, DrainageInput,
        DrainageParams, DrainingFilm, DrainingFilmSnapshot, DrainingFilmState, FilmGeometry,
        FilmsError, Foam2d, Foam2dInput, Foam2dParams, Foam2dSnapshot, Foam2dState, FoamCell,
        FoamEdge, PlateauAngles, SoapMesh, SoapMeshInput, SoapMeshSnapshot, SoapMeshState,
    };
    #[cfg(feature = "flocks")]
    pub use simbiguity_flocks::{
        Boid, Bounds, Flock, FlockError, FlockInput, Obstacle, Predator, Species, SpeciesKind,
        VicsekInput, VicsekSim,
    };
    #[cfg(feature = "glaciers")]
    pub use simbiguity_glaciers::{
        abrasion_rate, basal_sliding_speed, halfar_t0, halfar_thickness, rate_factor_a,
        slab_surface_velocity, vialov_dome_height, vialov_thickness, Boundary as GlacierBoundary,
        Glacier, GlacierError, GlacierInput, GlacierParams, GlacierSnapshot, GlacierState,
        MassBalanceParams, SlidingParams, Terminus,
    };
    #[cfg(feature = "groundwater")]
    pub use simbiguity_groundwater::{
        borehole_head, calcite_solubility_closed_form, calcite_solubility_open_system,
        cubic_law_discharge, deposition_rate_m_per_s, deposition_rate_mm_per_yr,
        dreybrodt_alpha_m_s, harmonic_mean, peaceman_radius, thiem_drawdown, wall_retreat_m_per_s,
        wall_retreat_mm_per_yr, Aquifer, AquiferConfig, AquiferMode, AquiferSnapshot,
        CarbonateConstants, CarbonateSpeciation, DissolutionKinetics, FractureEdge,
        GroundwaterConfig, GroundwaterError, GroundwaterInput, GroundwaterSim, GroundwaterSnapshot,
        GroundwaterState, KarstConfig, KarstNetwork, KarstSnapshot, SolverMethod, SpeleothemConfig,
        SpeleothemSite, SpeleothemSnapshot, SpringOutflow, WaterBalance, Well, WellId,
    };
    #[cfg(feature = "hemodynamics")]
    pub use simbiguity_hemodynamics::{
        Balloon, BalloonInput, BalloonParams, BalloonState, CardiacWave, HemodynamicsError, Hrf,
        Windkessel, WindkesselInput, WindkesselParams, WindkesselState,
    };
    #[cfg(feature = "hurricanes")]
    pub use simbiguity_hurricanes::{
        atkinson_holliday_central_pressure_hpa, atkinson_holliday_vmax_kt, coriolis_parameter,
        cyclostrophic_wind, geostrophic_wind, gradient_wind, hydrostatic_warm_core_pressure_drop,
        inertial_period_s, inverse_barometer, kaplan_demaria_decay, potential_intensity,
        rossby_number, surface_drag_coefficient, surge_estimate, wind_setup, wind_stress,
        HollandVortex, HurricaneError, SaffirSimpson, Storm, StormConfig, StormEnvironment,
        StormInput, StormSnapshot, StormState, SurgeBreakdown,
    };
    #[cfg(feature = "ice")]
    pub use simbiguity_ice::{
        anderson_1961_thickness_cm, brine_volume_ppt, bulk_ice_salinity_psu,
        effective_thickness_cm, free_drift_velocity, free_drift_wind_factor, freeboard_m,
        freezing_point, fresh_water_density, gold_safe_load_kg, is_brine_permeable,
        lebedev_thickness_cm, load_class_for_ice, max_density_freezing_crossover_psu,
        seawater_density, snow_equivalent_ice_m, snow_flooding_threshold_m,
        stefan_thickness_from_fdd, temperature_of_max_density, ColumnConfig, ColumnForcing,
        ColumnInput, ColumnState, IceColumn, IceError, IcePack, LoadClass, PackForcing, PackInput,
        PackParams, PackState,
    };
    #[cfg(feature = "lava")]
    pub use simbiguity_lava::{
        bingham_flux, bingham_velocity, effective_viscosity, jeffreys_velocity, yield_stress,
        yield_thickness, Boundary as LavaBoundary, LavaError, LavaFlow, LavaInput, LavaKind,
        LavaParams, LavaSnapshot, LavaState, Vent,
    };
    #[cfg(feature = "learn")]
    pub use simbiguity_learn::{
        accuracy, apply_mask, check_no_leakage, cluster_purity, cross_validate, fit_power_law,
        generate_mask, k_fold_splits, least_squares, mean_pool, mse, r_squared, reconstruction_mse,
        reconstruction_r2, ridge, ridge_no_intercept, shuffled_labels, train_test_split,
        AttentiveProbe, AttentiveProbeConfig, AttentiveProbeInput, AttentiveProbeState,
        AttentiveProbeTrainer, CvReport, KMeans, LearnError, LinearModel, LinearProbe,
        LogisticConfig, LogisticInput, LogisticModel, LogisticState, LogisticTrainer,
        MaskedReconstructor, Mlp, MlpConfig, MlpInput, MlpState, MlpTrainer, Pca, PowerLawFit,
        ResidualVectorQuantizer, Split,
    };
    #[cfg(feature = "life")]
    pub use simbiguity_life::{
        chi_squared, cross, expected_ratios, offspring, Allele, Dominance, Garden, GardenInput,
        GardenParams, Gene, Genotype, LifeError, LotkaVolterra, LotkaVolterraInput,
        LotkaVolterraParams, Phenotype, PunnettSquare, Rational,
    };
    #[cfg(feature = "lightning")]
    pub use simbiguity_lightning::{
        box_counting_dimension_2d, rolling_sphere_height_2d, rolling_sphere_protected,
        strike_point, thunder_delay, thunder_profile, BoxCountResult, Discharge, GridConfig,
        GridKind, LaplaceGrid2d, LaplaceGrid3d, LightningError, LightningInput, LightningRod,
        LightningSnapshot, LightningState, StrikeOutcome, Structure, ThunderProfile,
        ROLLING_SPHERE_RADIUS_M, SPEED_OF_SOUND_M_S,
    };
    #[cfg(feature = "locomotion")]
    pub use simbiguity_locomotion::{
        allometric_leg_stiffness, froude_number, lighthill_thrust, max_walk_speed,
        minimum_flight_speed, pennycuick_wingbeat_frequency, solve_two_link_fk, solve_two_link_ik,
        strouhal_number, wing_loading, Animal, AnimalInput, AnimalState, BodyPlan,
        CentralPatternGenerator, FlightRegime, Flyer, FlyerInput, FlyerPlan, FlyerPreset,
        FlyerState, FootContact, Gait, InvertedPendulum, KneeBend, LegAngles, LegId,
        LimbArrangement, LocomotionError, SlipModel, SlipPhase, Swimmer, SwimmerInput, SwimmerPlan,
        SwimmerPreset, SwimmerState, SwimmingMode, TwoLinkAngles, TwoLinkPose, WingAngles,
    };
    #[cfg(feature = "moisture")]
    pub use simbiguity_moisture::{
        AmbientAir, Boundary, MoistureError, MoistureInput, Sheet, SheetMaterial,
    };
    #[cfg(feature = "morphogenesis")]
    pub use simbiguity_morphogenesis::{
        critical_diffusion_ratio, dispersion, fastest_wavelength, fastest_wavenumber,
        growth_rate_at, turing_unstable, unstable_band, DispersionPoint, Domain, DomainKind,
        GiererMeinhardt, GrayScott, Jacobian, Model, MorphogenesisError, Pattern, PatternInput,
        PatternSnapshot, PatternState, Preset, Schnakenberg,
    };
    #[cfg(feature = "neurons")]
    pub use simbiguity_neurons::{
        AxonParams, CompartmentKind, CompartmentSpec, Compartmental, CompartmentalInput,
        CompartmentalState, ConductionMeasurement, HelmholtzResult, HhInput, HhParams, HhState,
        HodgkinHuxley, Lif, LifInput, LifParams, LifState, MyelinatedAxonParams, Network,
        NetworkInput, NetworkState, NeuronError, NeuronId, SpikeEvent, Stimulus, Synapse,
        SynapseId, SynapseKind, SynapseParams, SynapseState,
    };
    #[cfg(feature = "optics")]
    pub use simbiguity_optics::{CameraObscura, OpticsError, ThinLens};
    #[cfg(feature = "orbits")]
    pub use simbiguity_orbits::{
        areal_velocity, circular_speed, classify_resonance, elements_to_state, hohmann,
        jacobi_constant, l1_distance_from_secondary, lagrange_points, period, period_ratio,
        propagate_universal, resonant_angle, routh_stable, solve_kepler, state_to_elements,
        stumpff_c, stumpff_s, synodic_period, vis_viva, Body, BodyId, Elements, HohmannTransfer,
        Integrator, LagrangePoints, OrbitsError, Planet, PlanetElementsJ2000, ResonanceBehaviour,
        System, SystemInput, SystemSnapshot, SystemState, TestParticle, TestParticleId, AU, DAY,
        GM_SUN, ROUTH_CRITICAL_MU,
    };
    #[cfg(feature = "perception")]
    pub use simbiguity_perception::{
        BlindSpot, CorticalLesion, CorticalPoint, DetectionInput, DetectionSim, DetectionState,
        DondersEstimate, ExGaussian, Eye, Hemisphere, Modality, Observer, PerceptionError,
        PsychometricFunction, PsychometricKind, ReactionInput, ReactionSim, ReactionState,
        RetinotopyParams, Staircase, StaircaseInput, StaircaseRule, StaircaseState,
        StaircaseStepMode, VisualPoint,
    };
    #[cfg(feature = "physics")]
    pub use simbiguity_physics::{
        rigid::RigidBody, ClothId, CouplingId, GrainId, GrainSetId, Ground, GroundFieldId, HandId,
        JointId, ParticleId, PhysicsError, PhysicsInput, RopeId, SoftBodyId, Substeps, World,
    };
    #[cfg(feature = "plants")]
    pub use simbiguity_plants::{
        BranchSegment, CrownEnvelope, Leaf, LeafOptics, LeafPigments, NeighbourCanopy, Plant,
        PlantError, PlantInput, PlantSnapshot, PlantState, SeasonState, ShadowGrid,
    };
    #[cfg(feature = "puzzle")]
    pub use simbiguity_puzzle::{Goal, Level, UndoStack};
    #[cfg(feature = "quakes")]
    pub use simbiguity_quakes::{
        aki_b_value, arrival_times, epicentre_from_sp, ground_shaking_at, moment_magnitude,
        peak_ground_velocity, BValueEstimate, BkBoundary, BkConfig, BkInput, BkSnapshot, BkState,
        BlockPhase, BurridgeKnopoff, EpicentreEstimate, Fault, FaultInput, FaultModel,
        FaultSnapshot, FaultState, FaultStateKind, GroundMotion, MagnitudeBin, OfcBoundary,
        OfcConfig, OfcFault, OfcInput, OfcSnapshot, OfcState, PowerLawFit as QuakesPowerLawFit,
        QuakeEvent, QuakesError, SingleBlock, SingleBlockConfig, SingleBlockInput,
        SingleBlockSnapshot, SingleBlockState, StationSpObservation, WaveArrivals, WaveModel,
    };
    #[cfg(feature = "rhythms")]
    pub use simbiguity_rhythms::{
        inverse_state_function, state_function, Coupling, FireflyParams, FrequencyDistribution,
        JansenRit, JansenRitInput, JansenRitParams, JansenRitState, LedId, LedSource, LineOccluder,
        OccluderId, OrderParameter, Pair, PairInput, PairMode, PairState, PhaseNetwork,
        PhaseNetworkInput, PhaseNetworkState, RhythmsError, Swarm, SwarmInput, SwarmState,
        WilsonCowan, WilsonCowanInput, WilsonCowanParams, WilsonCowanState,
    };
    #[cfg(feature = "rivers")]
    pub use simbiguity_rivers::{
        ManningSurface, RiverField, RiverInput, RiverSnapshot, RiverState, RiversError,
    };
    #[cfg(feature = "sky")]
    pub use simbiguity_sky::{Place, SkyError, UtcDateTime};
    #[cfg(feature = "snow")]
    pub use simbiguity_snow::{Ice, SnowCover, SnowElement, SnowError, SnowInput, WeatherInputs};
    #[cfg(feature = "stigmergy")]
    pub use simbiguity_stigmergy::{
        deneubourg_choice_probability, Ant, BridgeMonitor, Colony, ColonyConfig, ColonyInput,
        ColonySnapshot, ColonyState, FoodSource, Nest, OatFlake, SlimeAgent, SlimeMould,
        SlimeMouldConfig, SlimeMouldInput, SlimeMouldSnapshot, SlimeMouldState, StigmergyError,
        TrailField, TubeEdge, TubeEdgeId, TubeNetwork, TubeNetworkInput, TubeNetworkSnapshot,
        TubeNetworkState, TubeNode, TubeNodeId, CHANNEL_FOOD, CHANNEL_HOME,
    };
    #[cfg(feature = "surf")]
    pub use simbiguity_surf::{
        battjes_janssen_dissipation, battjes_janssen_fraction, breaking_onset_planar,
        classify_breaker, curl_profile, group_velocity, iribarren_from_period, iribarren_number,
        mccowan_max_height, phase_speed, planar_beach, radiation_stress, refract_angle,
        refraction_coefficient, sandbar_rip_beach, shoaling_coefficient, wave_energy_density,
        wave_setdown, wavelength, wavenumber, BreakerType, RadiationStress, SurfError, SurfInput,
        SurfParams, SurfSnapshot, SurfState, SurfZone,
    };
    #[cfg(feature = "terrain")]
    pub use simbiguity_terrain::{
        EvolutionMode, Heightfield, LandscapeInput, LandscapeParams, LandscapePreset, LandscapeSim,
        Layers, RockKind, RockLayer, TerrainError,
    };
    #[cfg(feature = "thermal")]
    pub use simbiguity_thermal::{ThermalError, ThermalInput, ThermalNetwork};
    #[cfg(feature = "turbid")]
    pub use simbiguity_turbid::{
        banana_sensitivity, differential_pathlength_factor, diffuse_reflectance,
        haemoglobin_isosbestic_nm, mean_photon_pathlength, run_monte_carlo, slab_transmittance,
        solve_mbll, subtract_short_channel, HaemoglobinChange, Layer, LayeredSlab,
        MonteCarloConfig, MonteCarloResult, OpticalMedium, PhotonOutcome, PhotonPath, RgbMedium,
        ShortChannelResult, TurbidError,
    };
    #[cfg(feature = "waves")]
    pub use simbiguity_waves::{Pipe, Tank, WaveError, WaveString};
    #[cfg(feature = "weather")]
    pub use simbiguity_weather::{WeatherError, WeatherInput, WeatherSim};
    #[cfg(feature = "wildfire")]
    pub use simbiguity_wildfire::{
        fireline_intensity, flame_length, spread_rate, spread_rate_2d, BurnSample, CellBurnState,
        FireEllipse, FrontCell, FuelModel, FuelMoisture, SpreadResult, TerrainGrid, Wildfire,
        WildfireError, WildfireInput, WildfireSnapshot, WildfireState,
    };
    #[cfg(feature = "wind")]
    pub use simbiguity_wind::{
        SurfaceCover, WindError, WindField, WindInput, WindSlice, WindSnapshot, WindState,
    };

    #[cfg(feature = "anim")]
    pub use simbiguity_anim::{Ease, Timeline, Tween};
    #[cfg(feature = "plot")]
    pub use simbiguity_plot::{Chart, Series};
    #[cfg(feature = "props")]
    pub use simbiguity_props::{ConvexPart, Imperfection, Prop, PropError, PropPart};
    #[cfg(feature = "reference")]
    pub use simbiguity_reference::{
        flip, flip_with_ppd, render_live, render_reference_with_seed, RgbImage,
    };
    #[cfg(feature = "render")]
    pub use simbiguity_render::{
        Camera, CommandBuffer, FirstPersonCamera, FrameBuf, Mesh, OrbitCamera,
    };
}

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
