//! Running scenes for `simbiguity-flocks-wasm`: 3D instanced rendering via
//! `simbiguity-render`, weather wind from `simbiguity-weather`, and the live
//! order-parameter time-series chart via `simbiguity-plot`.

use std::boxed::Box;
use std::string::String;
use std::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_flocks::{
    orientation_from_velocity, Bounds, Flock, FlockError, FlockInput, Obstacle, Predator, Species,
    VicsekSim, TRANSFORM_STRIDE,
};
use simbiguity_math::float::sin_cos;
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_plot::Series;
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, InstanceTransform, Look, Mesh, NodeId, OrbitCamera,
    Scene,
};
use simbiguity_weather::{Climate, WeatherSim};

use crate::hud::{
    build_chart, compute_vicsek_phase_curve, write_readouts_json, ReadoutSnapshot, CHART_SAMPLES,
};
pub use crate::scenes::SceneKind;
use crate::scenes::{
    angle_to_rgb, setup_dusk_scene, setup_underwater_scene, setup_vicsek_scene, VICSEK_ARENA_HALF,
};

pub(crate) enum Engine {
    Boids(Box<Flock>),
    Vicsek(Box<VicsekSim>),
}

/// Complete browser view for one collective-motion scene.
pub struct FlocksView {
    kind: SceneKind,
    pub(crate) engine: Engine,
    weather: WeatherSim,
    wind_scale: f64,
    /// 3D render scene using `InstanceSet` transform instancing.
    pub scene: Scene,
    /// Orbit camera looking at the flock or Vicsek arena.
    pub camera: OrbitCamera,
    predator_node: Option<NodeId>,
    buf: FrameBuf,
    cmds: CommandBuffer,
    /// Packed `f32` instance transform buffer (`12` floats per agent).
    pub transforms: Vec<f32>,
    scene_dirty: bool,
    phi_series: Series,
    guide_series: Series,
    pub(crate) elapsed_s: f64,
    pub(crate) step_count: u64,
    /// Chart draw outputs built by `simbiguity-plot`.
    pub chart_meshes: Vec<Mesh>,
    /// Encoded chart draw-command words.
    pub chart_commands: Vec<u32>,
    /// JSON tick labels for the chart overlay.
    pub chart_labels: String,
    text: String,
}

impl FlocksView {
    /// Creates a new collective-motion scene of `kind` with `count` agents
    /// (`0` selects the scene default) and deterministic `seed`.
    pub fn new(kind: SceneKind, count: usize, seed: u64) -> Result<FlocksView, FlockError> {
        let count = if count == 0 {
            kind.default_count()
        } else {
            count
        };

        let weather = WeatherSim::new(seed.wrapping_add(17), Climate::TEMPERATE_SPRING, 18.25)
            .map_err(|_| FlockError::InvalidParameter("weather"))?;

        let mut scene = Scene::new();

        let (engine, camera, predator_node, wind_scale) = match kind {
            SceneKind::Murmuration => {
                let flock = Flock::new(Species::starling(), count, Bounds::murmuration(), seed)?
                    .with_predator(Predator::falcon(Vec3::new(-28.0, 32.0, -18.0)));
                let (pred_node, cam) = setup_dusk_scene(&mut scene, true);
                (Engine::Boids(Box::new(flock)), cam, pred_node, 0.45)
            }
            SceneKind::Sardines => {
                let flock = Flock::new(Species::sardine(), count, Bounds::school(), seed)?
                    .with_predator(Predator::shark(Vec3::new(-12.0, 0.5, -10.0)))
                    .with_obstacle(Obstacle::Sphere {
                        center: Vec3::new(-6.0, -6.2, -3.0),
                        radius: 2.6,
                    })
                    .with_obstacle(Obstacle::Sphere {
                        center: Vec3::new(7.5, -6.5, 4.0),
                        radius: 2.3,
                    });
                let (pred_node, cam) = setup_underwater_scene(&mut scene);
                (Engine::Boids(Box::new(flock)), cam, pred_node, 0.0)
            }
            SceneKind::Vicsek => {
                let sim = VicsekSim::standard(count, 0.4, seed)?;
                let cam = setup_vicsek_scene(&mut scene);
                (Engine::Vicsek(Box::new(sim)), cam, None, 0.0)
            }
            SceneKind::Single => {
                let bounds = Bounds {
                    min: Vec3::new(-120.0, 6.0, -120.0),
                    max: Vec3::new(120.0, 60.0, 120.0),
                    margin: 8.0,
                    ground_y: 0.0,
                    ground_clearance: 6.0,
                };
                let flock = Flock::single(
                    Species::starling(),
                    Vec3::new(-18.0, 24.0, 0.0),
                    Vec3::new(12.5, 0.0, 0.0),
                    bounds,
                    seed,
                )?;
                let (_, mut cam) = setup_dusk_scene(&mut scene, false);
                cam.target = Vec3::new(-18.0, 24.0, 0.0);
                cam.distance = 13.0;
                cam.pitch = 0.04;
                cam.yaw = 0.35;
                (Engine::Boids(Box::new(flock)), cam, None, 0.0)
            }
        };
        Look::realistic().apply_to_scene(&mut scene);

        let phi_series = if kind == SceneKind::Vicsek {
            compute_vicsek_phase_curve(seed)
        } else {
            Series::new(CHART_SAMPLES)
        };
        let mut view = FlocksView {
            kind,
            engine,
            weather,
            wind_scale,
            scene,
            camera,
            predator_node,
            buf: FrameBuf::new(),
            cmds: CommandBuffer::new(),
            transforms: Vec::new(),
            scene_dirty: true,
            phi_series,
            guide_series: Series::new(CHART_SAMPLES),
            elapsed_s: 0.0,
            step_count: 0,
            chart_meshes: Vec::new(),
            chart_commands: Vec::new(),
            chart_labels: String::new(),
            text: String::new(),
        };
        view.sync_scene_instances();
        view.record_chart_sample();
        Ok(view)
    }

    /// Advances the active engine by `dt` seconds (clamped to a safe fixed step
    /// for visual stability), coupling `WeatherSim` wind into outdoor flocks.
    pub fn step(&mut self, dt: f64) -> Result<(), FlockError> {
        if !dt.is_finite() || dt < 0.0 {
            return Err(FlockError::InvalidTimeStep);
        }
        if dt == 0.0 {
            return Ok(());
        }
        let step_dt = dt.min(0.05);
        self.weather.step(Seconds(step_dt));

        match &mut self.engine {
            Engine::Boids(flock) => {
                if self.wind_scale > 0.0 {
                    let w2 = self.weather.state().wind;
                    let wind = Vec3::new(w2.x * self.wind_scale, 0.0, w2.y * self.wind_scale);
                    flock.apply(FlockInput::SetWind(wind));
                } else {
                    flock.apply(FlockInput::SetWind(Vec3::ZERO));
                }
                flock.try_step(Seconds(step_dt))?;
                if self.kind == SceneKind::Single {
                    if let Some(first) = flock.boids().first() {
                        self.camera.target = first.position;
                    }
                }
            }
            Engine::Vicsek(sim) => sim.step_once(),
        }

        self.elapsed_s += step_dt;
        self.step_count += 1;
        self.scene_dirty = true;
        self.record_chart_sample();
        Ok(())
    }

    /// Ensures the packed `transforms` buffer and `scene.instance_sets` reflect
    /// the latest simulation step.
    pub fn ensure_synced(&mut self) {
        if self.scene_dirty {
            self.sync_scene_instances();
            self.scene_dirty = false;
        }
    }

    /// Current order parameter `φ ∈ [0, 1]`.
    pub fn order_parameter(&self) -> f64 {
        match &self.engine {
            Engine::Boids(f) => f.order_parameter(),
            Engine::Vicsek(v) => v.order_parameter(),
        }
    }

    /// Activates or deactivates the predator (boids scenes only).
    pub fn set_predator_active(&mut self, active: bool) {
        if let Engine::Boids(f) = &mut self.engine {
            f.apply(FlockInput::SetPredatorActive(active));
            self.sync_predator_node();
        }
    }

    /// Steers the predator toward world position `(x, y, z)`.
    pub fn steer_predator(&mut self, x: f64, y: f64, z: f64) -> Result<(), FlockError> {
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            return Err(FlockError::InvalidParameter("predator target"));
        }
        if let Engine::Boids(f) = &mut self.engine {
            f.apply(FlockInput::SteerPredator(Vec3::new(x, y, z)));
            self.sync_predator_node();
        }
        Ok(())
    }

    /// Casts a ray from viewport pixel `(px, py)` (`width × height`) onto the
    /// plane passing through the camera target and steers the predator there.
    pub fn steer_predator_screen(
        &mut self,
        px: f64,
        py: f64,
        width: f64,
        height: f64,
    ) -> Result<(), FlockError> {
        if !px.is_finite()
            || !py.is_finite()
            || !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
        {
            return Err(FlockError::InvalidParameter("viewport"));
        }
        let ray = self.camera.ray(px, py, width, height);
        let plane_normal = (self.camera.eye() - self.camera.target)
            .normalize()
            .unwrap_or(Vec3::Z);
        let denom = ray.dir.dot(plane_normal);
        if denom.abs() < 1e-6 {
            return Ok(());
        }
        let t = (self.camera.target - ray.origin).dot(plane_normal) / denom;
        if t <= 0.0 {
            return Ok(());
        }
        let hit = ray.origin + ray.dir * t;
        if let Engine::Boids(f) = &mut self.engine {
            let b = f.state().bounds;
            let clamped = Vec3::new(
                simbiguity_math::clamp_f64(hit.x, b.min.x, b.max.x),
                simbiguity_math::clamp_f64(hit.y, b.min.y.max(b.ground_y + 2.0), b.max.y),
                simbiguity_math::clamp_f64(hit.z, b.min.z, b.max.z),
            );
            f.apply(FlockInput::SteerPredator(clamped));
            self.sync_predator_node();
        }
        Ok(())
    }

    /// Switches the predator back to autonomous swooping pursuit.
    pub fn set_predator_pursue(&mut self) {
        if let Engine::Boids(f) = &mut self.engine {
            f.apply(FlockInput::SetPredatorActive(true));
            f.apply(FlockInput::SetPredatorPursue);
            self.sync_predator_node();
        }
    }

    /// Updates Vicsek angular noise `η ∈ [0, 2π]` or boid wander noise.
    pub fn set_noise(&mut self, eta: f64) -> Result<(), FlockError> {
        if !eta.is_finite() || eta < 0.0 {
            return Err(FlockError::InvalidParameter("noise"));
        }
        match &mut self.engine {
            Engine::Vicsek(v) => {
                v.set_noise(eta.min(core::f64::consts::TAU))?;
                self.record_chart_sample();
                Ok(())
            }
            Engine::Boids(f) => {
                f.apply(FlockInput::SetWanderNoise(eta.min(4.0)));
                Ok(())
            }
        }
    }

    /// Sets the scale multiplier (`0..=3`) for wind pulled from `WeatherSim`.
    pub fn set_wind_scale(&mut self, scale: f64) -> Result<(), FlockError> {
        if !scale.is_finite() || !(0.0..=3.0).contains(&scale) {
            return Err(FlockError::InvalidParameter("wind_scale"));
        }
        self.wind_scale = scale;
        Ok(())
    }

    /// Encodes one 3D WebGL2 frame via `simbiguity-render` transform instancing.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        self.ensure_synced();
        encode_frame(
            &self.scene,
            &self.camera,
            width,
            height,
            &mut self.buf,
            &mut self.cmds,
        );
        self.cmds.words()
    }

    /// Pointer to the encoded 3D draw-command words.
    pub fn commands_ptr(&self) -> *const u32 {
        self.cmds.words().as_ptr()
    }

    /// Builds the `simbiguity-plot` order-parameter chart for a `width × height` canvas.
    pub fn draw_chart(&mut self, width: f64, height: f64) {
        let x_range = if self.kind == SceneKind::Vicsek {
            Some((0.0, core::f64::consts::TAU))
        } else {
            None
        };
        let built = build_chart(
            &self.phi_series,
            &self.guide_series,
            self.step_count,
            x_range,
            width,
            height,
        );
        self.chart_meshes = built.meshes;
        self.chart_commands = built.commands;
        self.chart_labels = built.labels;
    }

    /// Formats live JSON readouts for the demo sidebar and returns the UTF-8 bytes.
    pub fn format_readouts(&mut self) -> &[u8] {
        let phi = self.order_parameter();
        let snap = match &self.engine {
            Engine::Boids(f) => ReadoutSnapshot::from_flock(f),
            Engine::Vicsek(v) => ReadoutSnapshot::from_vicsek(v),
        };
        write_readouts_json(
            &mut self.text,
            self.kind.slug(),
            self.step_count,
            self.elapsed_s,
            phi,
            &snap,
        )
    }

    /// Pointer to the UTF-8 readout JSON buffer.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    fn record_chart_sample(&mut self) {
        match &self.engine {
            Engine::Vicsek(v) => {
                // Plot live operating point (η, φ) as a vertical marker over φ(η).
                let eta = v.noise();
                let phi = v.order_parameter();
                let mut marker = Series::new(4);
                marker.push(eta, 0.0);
                marker.push(eta, phi);
                self.guide_series = marker;
            }
            Engine::Boids(f) => {
                let x = self.step_count as f64;
                self.phi_series.push(x, f.order_parameter());
                self.guide_series.push(x, f.state().mean_agitation());
            }
        }
    }

    fn sync_scene_instances(&mut self) {
        match &self.engine {
            Engine::Boids(flock) => {
                flock.write_instance_transforms(&mut self.transforms);
                if let Some(set) = self.scene.instance_sets.first_mut() {
                    let count = self.transforms.len() / TRANSFORM_STRIDE;
                    set.transforms.clear();
                    set.transforms.reserve(count);
                    for chunk in self.transforms.chunks_exact(TRANSFORM_STRIDE) {
                        set.transforms.push(InstanceTransform {
                            translation: Vec3::new(
                                f64::from(chunk[0]),
                                f64::from(chunk[1]),
                                f64::from(chunk[2]),
                            ),
                            rotation: Quat::new(
                                f64::from(chunk[7]),
                                f64::from(chunk[4]),
                                f64::from(chunk[5]),
                                f64::from(chunk[6]),
                            ),
                            scale: f64::from(chunk[3]),
                            tint: [chunk[8], chunk[9], chunk[10], chunk[11]],
                        });
                    }
                }
                self.sync_predator_node();
            }
            Engine::Vicsek(sim) => {
                let l = sim.box_size();
                let map_scale = (2.0 * VICSEK_ARENA_HALF) / l;
                let agents = sim.agents();
                self.transforms.clear();
                self.transforms.reserve(agents.len() * TRANSFORM_STRIDE);

                if let Some(set) = self.scene.instance_sets.first_mut() {
                    set.transforms.clear();
                    set.transforms.reserve(agents.len());
                    for a in agents {
                        let wx = (a.x - 0.5 * l) * map_scale;
                        let wz = (a.y - 0.5 * l) * map_scale;
                        let (s, c) = sin_cos(a.theta);
                        let q = orientation_from_velocity(Vec3::new(c, 0.0, s), 0.0);
                        let tint = angle_to_rgb(a.theta);
                        let scale = 0.52;

                        self.transforms.extend_from_slice(&[
                            wx as f32,
                            0.12,
                            wz as f32,
                            scale as f32,
                            q.x as f32,
                            q.y as f32,
                            q.z as f32,
                            q.w as f32,
                            tint[0],
                            tint[1],
                            tint[2],
                            tint[3],
                        ]);
                        set.transforms.push(InstanceTransform {
                            translation: Vec3::new(wx, 0.12, wz),
                            rotation: q,
                            scale,
                            tint,
                        });
                    }
                }
            }
        }
    }

    fn sync_predator_node(&mut self) {
        let Some(node_id) = self.predator_node else {
            return;
        };
        let Engine::Boids(flock) = &self.engine else {
            return;
        };
        let pred = flock.state().predator;
        if let Some(node) = self.scene.nodes.get_mut(node_id.0) {
            node.visible = pred.active;
            let q = orientation_from_velocity(pred.velocity, 0.0);
            let scale = match self.kind {
                SceneKind::Sardines => 1.55,
                _ => 1.65,
            };
            node.transform = Mat4::translation(pred.position)
                * Mat4::rotation(q)
                * Mat4::scale(Vec3::new(scale, scale, scale));
        }
    }
}
