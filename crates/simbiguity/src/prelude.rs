#[cfg(feature = "core")]
pub use simbiguity_core::{
    FieldError, FixedClock, GridField2, Lockstep, Rng, ScalarField2, Seconds, Simulation, Snapshot,
    Steppable, VectorField2, VectorGrid2,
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
    ChargedParticle, CurtainRay, DipoleField, EmissionModel, EmissionSample, ThermosphereDensity,
    TrajectoryOutcome,
};
#[cfg(feature = "avalanche")]
pub use simbiguity_avalanche::{
    apply_voellmy_friction, compute_bed_geometry, hll_flux_1d, impact_pressure_pa, optical_density,
    rankine_earth_pressure, slab_factor_of_safety, voellmy_basal_stress, voellmy_terminal_velocity,
    will_arrest, AvalancheError, AvalancheField, AvalancheInput, AvalancheSample,
    AvalancheSnapshot, AvalancheState, BedGeometry, Boundary as AvalancheBoundary, PowderParams,
    VoellmyParams,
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
    basic_reproduction_number, effective_reproduction_number, final_size, herd_immunity_threshold,
    ContactNetwork, EpidemicsError, GillespieInput, GillespieSir, GillespieSirParams,
    GillespieState, HealthStatus, InterventionAction, NetworkEpidemic, NetworkEpidemicInput,
    NetworkEpidemicParams, NetworkEpidemicSnapshot, NetworkEpidemicState, PersonId, Seir,
    SeirInput, SeirParams, SeirState, Sir, SirInput, SirParams, SirState, TimedIntervention,
    VaccinationStrategy,
};
#[cfg(feature = "evolution")]
pub use simbiguity_evolution::{
    bark_lightness_from_soot, camouflage_fitness, chi_squared_hw, expected_genotypes,
    fixation_probability, haldane_sweep_generations, mean_fixation_time_neutral,
    predation_survival, random_mating, recessive_equilibrium, sample_binomial,
    step_cline_frequency, step_cline_width, Cline, ClineInput, ClineSnapshot, ClineState,
    EvolutionError, Fitness, GenotypeFreqs, HwTest, MothMorph, Mutation, PepperedMoth,
    PepperedMothInput, PepperedMothSnapshot, PepperedMothState, Population, PopulationInput,
    PopulationSnapshot, PopulationState, PredatorModel,
};
#[cfg(feature = "films")]
pub use simbiguity_films::{
    bubble_pressure, catenoid_area, catenoid_neck_radius, critical_separation_ratio, drop_pressure,
    film_colour_d65, film_colour_srgb, film_reflectance, first_order_peak_thickness,
    goldschmidt_ratio, gravity_similarity_thickness, is_black, newton_sequence, two_discs_area,
    von_neumann_rate, young_laplace, DrainageInput, DrainageParams, DrainingFilm,
    DrainingFilmSnapshot, DrainingFilmState, FilmGeometry, FilmsError, Foam2d, Foam2dInput,
    Foam2dParams, Foam2dSnapshot, Foam2dState, FoamCell, FoamEdge, PlateauAngles, SoapMesh,
    SoapMeshInput, SoapMeshSnapshot, SoapMeshState,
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
    cubic_law_discharge, deposition_rate_m_per_s, deposition_rate_mm_per_yr, dreybrodt_alpha_m_s,
    harmonic_mean, peaceman_radius, thiem_drawdown, wall_retreat_m_per_s, wall_retreat_mm_per_yr,
    Aquifer, AquiferConfig, AquiferMode, AquiferSnapshot, CarbonateConstants, CarbonateSpeciation,
    DissolutionKinetics, FractureEdge, GroundwaterConfig, GroundwaterError, GroundwaterInput,
    GroundwaterSim, GroundwaterSnapshot, GroundwaterState, KarstConfig, KarstNetwork,
    KarstSnapshot, SolverMethod, SpeleothemConfig, SpeleothemSite, SpeleothemSnapshot,
    SpringOutflow, WaterBalance, Well, WellId,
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
    inertial_period_s, inverse_barometer, kaplan_demaria_decay, potential_intensity, rossby_number,
    surface_drag_coefficient, surge_estimate, wind_setup, wind_stress, HollandVortex,
    HurricaneError, SaffirSimpson, Storm, StormConfig, StormEnvironment, StormInput, StormSnapshot,
    StormState, SurgeBreakdown,
};
#[cfg(feature = "ice")]
pub use simbiguity_ice::{
    anderson_1961_thickness_cm, brine_volume_ppt, bulk_ice_salinity_psu, effective_thickness_cm,
    free_drift_velocity, free_drift_wind_factor, freeboard_m, freezing_point, fresh_water_density,
    gold_safe_load_kg, is_brine_permeable, lebedev_thickness_cm, load_class_for_ice,
    max_density_freezing_crossover_psu, seawater_density, snow_equivalent_ice_m,
    snow_flooding_threshold_m, stefan_thickness_from_fdd, temperature_of_max_density, ColumnConfig,
    ColumnForcing, ColumnInput, ColumnState, IceColumn, IceError, IcePack, LoadClass, PackForcing,
    PackInput, PackParams, PackState,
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
    AttentiveProbeTrainer, CvReport, KMeans, LearnError, LinearModel, LinearProbe, LogisticConfig,
    LogisticInput, LogisticModel, LogisticState, LogisticTrainer, MaskedReconstructor, Mlp,
    MlpConfig, MlpInput, MlpState, MlpTrainer, Pca, PowerLawFit, ResidualVectorQuantizer, Split,
};
#[cfg(feature = "life")]
pub use simbiguity_life::{
    chi_squared, cross, expected_ratios, offspring, Allele, Dominance, Garden, GardenInput,
    GardenParams, Gene, Genotype, LifeError, LotkaVolterra, LotkaVolterraInput,
    LotkaVolterraParams, Phenotype, PunnettSquare, Rational,
};
#[cfg(feature = "lightning")]
pub use simbiguity_lightning::{
    box_counting_dimension_2d, rolling_sphere_height_2d, rolling_sphere_protected, strike_point,
    thunder_delay, thunder_profile, BoxCountResult, Discharge, GridConfig, GridKind, LaplaceGrid2d,
    LaplaceGrid3d, LightningError, LightningInput, LightningRod, LightningSnapshot, LightningState,
    StrikeOutcome, Structure, ThunderProfile, ROLLING_SPHERE_RADIUS_M, SPEED_OF_SOUND_M_S,
};
#[cfg(feature = "locomotion")]
pub use simbiguity_locomotion::{
    allometric_leg_stiffness, froude_number, lighthill_thrust, max_walk_speed,
    minimum_flight_speed, pennycuick_wingbeat_frequency, solve_two_link_fk, solve_two_link_ik,
    strouhal_number, wing_loading, Animal, AnimalInput, AnimalState, BodyPlan,
    CentralPatternGenerator, FlightRegime, Flyer, FlyerInput, FlyerPlan, FlyerPreset, FlyerState,
    FootContact, Gait, InvertedPendulum, KneeBend, LegAngles, LegId, LimbArrangement,
    LocomotionError, SlipModel, SlipPhase, Swimmer, SwimmerInput, SwimmerPlan, SwimmerPreset,
    SwimmerState, SwimmingMode, TwoLinkAngles, TwoLinkPose, WingAngles,
};
#[cfg(feature = "moisture")]
pub use simbiguity_moisture::{
    AmbientAir, Boundary, MoistureError, MoistureInput, Sheet, SheetMaterial,
};
#[cfg(feature = "morphogenesis")]
pub use simbiguity_morphogenesis::{
    critical_diffusion_ratio, dispersion, fastest_wavelength, fastest_wavenumber, growth_rate_at,
    turing_unstable, unstable_band, DispersionPoint, Domain, DomainKind, GiererMeinhardt,
    GrayScott, Jacobian, Model, MorphogenesisError, Pattern, PatternInput, PatternSnapshot,
    PatternState, Preset, Schnakenberg,
};
#[cfg(feature = "neurons")]
pub use simbiguity_neurons::{
    AxonParams, CompartmentKind, CompartmentSpec, Compartmental, CompartmentalInput,
    CompartmentalState, ConductionMeasurement, HelmholtzResult, HhInput, HhParams, HhState,
    HodgkinHuxley, Lif, LifInput, LifParams, LifState, MyelinatedAxonParams, Network, NetworkInput,
    NetworkState, NeuronError, NeuronId, SpikeEvent, Stimulus, Synapse, SynapseId, SynapseKind,
    SynapseParams, SynapseState,
};
#[cfg(feature = "optics")]
pub use simbiguity_optics::{CameraObscura, OpticsError, ThinLens};
#[cfg(feature = "orbits")]
pub use simbiguity_orbits::{
    areal_velocity, circular_speed, classify_resonance, elements_to_state, hohmann,
    jacobi_constant, l1_distance_from_secondary, l4_libration_frequencies, lagrange_points, period,
    period_ratio, propagate_universal, resonant_angle, routh_stable, solve_kepler,
    state_to_elements, stumpff_c, stumpff_s, synodic_period, vis_viva, Body, BodyId, Elements,
    HohmannTransfer, Integrator, LagrangePoints, OrbitsError, Planet, PlanetElementsJ2000,
    ResonanceBehaviour, System, SystemInput, SystemSnapshot, SystemState, TestParticle,
    TestParticleId, AU, DAY, GM_SUN, ROUTH_CRITICAL_MU,
};
#[cfg(feature = "perception")]
pub use simbiguity_perception::{
    BlindSpot, CorticalLesion, CorticalPoint, DetectionInput, DetectionSim, DetectionState,
    DondersEstimate, ExGaussian, Eye, Hemisphere, Modality, Observer, PerceptionError,
    PsychometricFunction, PsychometricKind, ReactionInput, ReactionSim, ReactionState,
    RetinotopyParams, Staircase, StaircaseInput, StaircaseRule, StaircaseState, StaircaseStepMode,
    VisualPoint,
};
#[cfg(feature = "physics")]
pub use simbiguity_physics::{
    rigid::RigidBody, ClothId, CouplingId, GrainId, GrainSetId, Ground, GroundFieldId, HandId,
    JointId, ParticleId, PhysicsError, PhysicsInput, RopeId, SoftBodyId, StaticBodyId, Substeps,
    World,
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
    BlockPhase, BurridgeKnopoff, EpicentreEstimate, Fault, FaultInput, FaultModel, FaultSnapshot,
    FaultState, FaultStateKind, GroundMotion, MagnitudeBin, OfcBoundary, OfcConfig, OfcFault,
    OfcInput, OfcSnapshot, OfcState, PowerLawFit as QuakesPowerLawFit, QuakeEvent, QuakesError,
    SingleBlock, SingleBlockConfig, SingleBlockInput, SingleBlockSnapshot, SingleBlockState,
    StationSpObservation, WaveArrivals, WaveModel,
};
#[cfg(feature = "rhythms")]
pub use simbiguity_rhythms::{
    inverse_state_function, state_function, Coupling, FireflyParams, FrequencyDistribution,
    JansenRit, JansenRitInput, JansenRitParams, JansenRitState, LedId, LedSource, LineOccluder,
    OccluderId, OrderParameter, Pair, PairInput, PairMode, PairState, PhaseNetwork,
    PhaseNetworkInput, PhaseNetworkState, RhythmsError, Swarm, SwarmInput, SwarmState, WilsonCowan,
    WilsonCowanInput, WilsonCowanParams, WilsonCowanState,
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
    battjes_janssen_dissipation, battjes_janssen_fraction, breaking_onset_planar, classify_breaker,
    curl_profile, group_velocity, iribarren_from_period, iribarren_number, mccowan_max_height,
    phase_speed, planar_beach, radiation_stress, refract_angle, refraction_coefficient,
    sandbar_rip_beach, shoaling_coefficient, wave_energy_density, wave_setdown, wavelength,
    wavenumber, BreakerType, RadiationStress, SurfError, SurfInput, SurfParams, SurfSnapshot,
    SurfState, SurfZone,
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
    solve_mbll, subtract_short_channel, HaemoglobinChange, Layer, LayeredSlab, MonteCarloConfig,
    MonteCarloResult, OpticalMedium, PhotonOutcome, PhotonPath, RgbMedium, ShortChannelResult,
    TurbidError,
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
