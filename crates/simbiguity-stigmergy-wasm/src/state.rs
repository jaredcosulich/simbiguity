//! Internal scene state, linear-memory packing, and FNV-1a fingerprinting
//! for the `simbiguity-stigmergy-wasm` browser bridge.

use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_stigmergy::{
    deneubourg_choice_probability, Colony, SlimeMould, TrailField, TubeNetwork, CHANNEL_FOOD,
    CHANNEL_HOME,
};

/// Active scene model held inside the bridge.
pub(crate) enum ActiveScene {
    /// Goss & Deneubourg (1989) asymmetric double-bridge experiment.
    DoubleBridge { colony: Colony, ratio: f64 },
    /// Open foraging arena with drawable obstacles and relocatable food.
    Foraging { colony: Colony },
    /// Jones (2010) *Physarum* oat-flake agent network.
    SlimeMould { mould: SlimeMould },
    /// Tero (2007) adaptive Poiseuille tube network solving Nakagaki's maze.
    Maze {
        network: TubeNetwork,
        trail: TrailField,
    },
}

pub(crate) struct BridgeState {
    pub(crate) scene: Option<ActiveScene>,
    pub(crate) last_error: &'static str,
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) trail_a: Vec<f64>,
    pub(crate) trail_b: Vec<f64>,
    pub(crate) obstacles: Vec<u8>,
    pub(crate) agents: Vec<f64>,
    pub(crate) markers: Vec<f64>,
    pub(crate) tubes: Vec<f64>,
    pub(crate) readouts: [f64; 16],
}

impl BridgeState {
    pub(crate) fn new() -> Self {
        Self {
            scene: None,
            last_error: "",
            width: 0,
            height: 0,
            trail_a: Vec::new(),
            trail_b: Vec::new(),
            obstacles: Vec::new(),
            agents: Vec::new(),
            markers: Vec::new(),
            tubes: Vec::new(),
            readouts: [0.0; 16],
        }
    }

    pub(crate) fn sync_buffers(&mut self) {
        self.agents.clear();
        self.markers.clear();
        self.tubes.clear();
        self.readouts = [0.0; 16];

        let Some(scene) = self.scene.take() else {
            return;
        };
        let mut scene = scene;
        match &mut scene {
            ActiveScene::DoubleBridge { colony, ratio } => self.sync_double_bridge(colony, *ratio),
            ActiveScene::Foraging { colony } => self.sync_foraging(colony),
            ActiveScene::SlimeMould { mould } => self.sync_slime_mould(mould),
            ActiveScene::Maze { network, trail } => self.sync_maze(network, trail),
        }
        self.scene = Some(scene);
    }

    fn sync_colony_common(&mut self, colony: &Colony) {
        self.width = colony.trail().width();
        self.height = colony.trail().height();
        copy_slice(
            colony.trail().channel_slice(CHANNEL_HOME).unwrap_or(&[]),
            &mut self.trail_a,
        );
        copy_slice(
            colony.trail().channel_slice(CHANNEL_FOOD).unwrap_or(&[]),
            &mut self.trail_b,
        );
        copy_obstacles(colony.obstacles(), &mut self.obstacles);
        pack_colony_agents(colony, &mut self.agents);
        pack_colony_markers(colony, &mut self.markers);
    }

    fn sync_double_bridge(&mut self, colony: &Colony, ratio: f64) {
        self.sync_colony_common(colony);
        let st = colony.state();
        let cfg = colony.config();
        let p_short = deneubourg_choice_probability(
            colony.food_trail_at(28.0, 12.0),
            colony.food_trail_at(25.0, 32.0),
            cfg.deneubourg_k,
            cfg.deneubourg_n,
        );
        self.readouts[0] = 0.0;
        self.readouts[1] = st.steps as f64;
        self.readouts[2] = colony.short_branch_share();
        self.readouts[3] = st.short_branch_ants as f64;
        self.readouts[4] = st.long_branch_ants as f64;
        self.readouts[5] = st.food_delivered as f64;
        self.readouts[6] = st.food_remaining;
        self.readouts[7] = st.carrying_count as f64;
        self.readouts[8] = p_short;
        self.readouts[9] = ratio;
        self.readouts[10] = cfg.evaporation;
        self.readouts[11] = colony.trail().total_mass(CHANNEL_FOOD);
        self.readouts[12] = colony.trail().total_mass(CHANNEL_HOME);
        self.readouts[13] = colony.ants().len() as f64;
    }

    fn sync_foraging(&mut self, colony: &Colony) {
        self.sync_colony_common(colony);
        let st = colony.state();
        let cfg = colony.config();
        self.readouts[0] = 1.0;
        self.readouts[1] = st.steps as f64;
        self.readouts[5] = st.food_delivered as f64;
        self.readouts[6] = st.food_remaining;
        self.readouts[7] = st.carrying_count as f64;
        self.readouts[10] = cfg.evaporation;
        self.readouts[11] = colony.trail().total_mass(CHANNEL_FOOD);
        self.readouts[12] = colony.trail().total_mass(CHANNEL_HOME);
        self.readouts[13] = colony.ants().len() as f64;
        if let Some(f) = colony.food_sources().first() {
            self.readouts[14] = f.x;
            self.readouts[15] = f.z;
        }
    }

    fn sync_slime_mould(&mut self, mould: &SlimeMould) {
        let w = mould.trail().width();
        let h = mould.trail().height();
        self.width = w;
        self.height = h;
        copy_slice(
            mould.trail().channel_slice(0).unwrap_or(&[]),
            &mut self.trail_a,
        );
        self.trail_b.clear();
        self.obstacles.clear();
        self.obstacles.resize(w * h, 0);

        self.agents.reserve(mould.agents().len() * 4);
        for ag in mould.agents() {
            self.agents
                .extend_from_slice(&[ag.x, ag.z, ag.heading, 0.0]);
        }
        for f in mould.food_sources() {
            self.markers
                .extend_from_slice(&[f.x, f.z, f.radius, 2.0, f.emission]);
        }

        let st = mould.state();
        let cfg = mould.config();
        self.readouts[0] = 2.0;
        self.readouts[1] = st.steps as f64;
        self.readouts[2] = st.total_trail;
        self.readouts[3] = st.peak_trail;
        self.readouts[4] = st.food_count as f64;
        self.readouts[10] = cfg.evaporation;
        self.readouts[11] = cfg.sensor_distance;
        self.readouts[13] = mould.agents().len() as f64;
    }

    fn sync_maze(&mut self, network: &TubeNetwork, trail: &mut TrailField) {
        network.stamp_into_trail(trail, 0);
        self.width = trail.width();
        self.height = trail.height();
        copy_slice(trail.channel_slice(0).unwrap_or(&[]), &mut self.trail_a);
        self.trail_b.clear();
        self.obstacles.clear();
        self.obstacles.resize(self.width * self.height, 0);

        let nodes = network.nodes();
        let edges = network.edges();
        self.tubes.reserve(edges.len() * 7);
        for e in edges {
            if let (Some(a), Some(b)) = (nodes.get(e.u.index()), nodes.get(e.v.index())) {
                self.tubes.extend_from_slice(&[
                    a.x,
                    a.z,
                    b.x,
                    b.z,
                    e.conductivity,
                    e.flux,
                    e.length,
                ]);
            }
        }
        if let (Some(src), Some(snk)) = (
            nodes.get(network.source().index()),
            nodes.get(network.sink().index()),
        ) {
            self.markers
                .extend_from_slice(&[src.x, src.z, 3.2, 3.0, src.pressure]);
            self.markers
                .extend_from_slice(&[snk.x, snk.z, 3.2, 4.0, snk.pressure]);
        }

        let st = network.state();
        let dijkstra = st.shortest_path_length.unwrap_or(0.0);
        let converged_len = network
            .converged_path()
            .map_or(st.active_length, |(_, len)| len);
        let ratio = if dijkstra > 0.0 {
            st.active_length / dijkstra
        } else {
            0.0
        };
        self.readouts[0] = 3.0;
        self.readouts[1] = st.steps as f64;
        self.readouts[2] = st.active_length;
        self.readouts[3] = dijkstra;
        self.readouts[4] = ratio;
        self.readouts[5] = st.active_edges as f64;
        self.readouts[6] = edges.len() as f64;
        self.readouts[7] = st.max_conductivity;
        self.readouts[8] = converged_len;
        self.readouts[9] = network.mu();
        self.readouts[10] = network.gamma();
    }

    pub(crate) fn fingerprint(&self) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, bits: u64| {
            *h ^= bits;
            *h = h.wrapping_mul(0x0100_0000_01b3);
        };
        for &v in &self.trail_a {
            mix(&mut hash, v.to_bits());
        }
        for &v in &self.trail_b {
            mix(&mut hash, v.to_bits());
        }
        for &v in &self.agents {
            mix(&mut hash, v.to_bits());
        }
        for &v in &self.tubes {
            mix(&mut hash, v.to_bits());
        }
        hash
    }
}

fn copy_slice(src: &[f64], dst: &mut Vec<f64>) {
    dst.clear();
    dst.extend_from_slice(src);
}

fn copy_obstacles(src: &[bool], dst: &mut Vec<u8>) {
    dst.clear();
    dst.reserve(src.len());
    for &b in src {
        dst.push(u8::from(b));
    }
}

fn pack_colony_agents(colony: &Colony, out: &mut Vec<f64>) {
    let ants = colony.ants();
    out.reserve(ants.len() * 4);
    for a in ants {
        out.extend_from_slice(&[a.x, a.z, a.heading, if a.carrying_food { 1.0 } else { 0.0 }]);
    }
}

fn pack_colony_markers(colony: &Colony, out: &mut Vec<f64>) {
    let n = colony.nest();
    out.extend_from_slice(&[n.x, n.z, n.radius, 0.0, 0.0]);
    for f in colony.food_sources() {
        out.extend_from_slice(&[f.x, f.z, f.radius, 1.0, f.remaining]);
    }
}
