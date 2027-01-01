//! Undirected contact-graph builders (Erdős–Rényi, Barabási–Albert,
//! Watts–Strogatz, caller-supplied contact lists/edges) and graph metrics.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_core::Rng;
use simbiguity_math::{float, Vec3};

use crate::error::EpidemicsError;

use super::layout::{hub_radial_positions, relax_layout, ring_positions, sunflower_positions};
use super::PersonId;

/// An undirected, simple contact graph over `N` villagers (with optional 3D
/// layout coordinates for cheap spatial queries and rendering).
#[derive(Debug, Clone, PartialEq)]
pub struct ContactNetwork {
    adjacency: Vec<Vec<PersonId>>,
    positions: Vec<Vec3>,
    edge_count: usize,
}

impl ContactNetwork {
    /// Builds an Erdős–Rényi random graph `G(n, p)` with expected degree
    /// `mean_degree` (`p = mean_degree / (n - 1)`), seeded deterministically.
    pub fn erdos_renyi(n: usize, mean_degree: f64, rng: &mut Rng) -> Result<Self, EpidemicsError> {
        if n == 0 {
            return Err(EpidemicsError::EmptyPopulation);
        }
        if !mean_degree.is_finite() || mean_degree < 0.0 {
            return Err(EpidemicsError::InvalidParameter("mean_degree"));
        }
        let p = if n <= 1 {
            0.0
        } else {
            float::clamp_f64(mean_degree / (n - 1) as f64, 0.0, 1.0)
        };
        let (adjacency, edge_count) = if n > 256 && p > 0.0 && p < 0.5 {
            erdos_renyi_sparse(n, p, rng)
        } else {
            let mut adjacency = vec![Vec::new(); n];
            let mut edge_count = 0usize;
            for u in 0..n {
                for v in (u + 1)..n {
                    if rng.chance(p) {
                        adjacency[u].push(PersonId::new(v as u32));
                        adjacency[v].push(PersonId::new(u as u32));
                        edge_count += 1;
                    }
                }
            }
            (adjacency, edge_count)
        };
        let mut positions = sunflower_positions(n);
        if n <= 240 {
            relax_layout(&adjacency, &mut positions, 24);
        }
        Ok(Self {
            adjacency,
            positions,
            edge_count,
        })
    }

    /// Builds a Barabási–Albert scale-free preferential-attachment network
    /// where each new node attaches to `attachments` existing nodes in
    /// proportion to their current degree.
    ///
    /// Produces a heavy-tailed degree distribution with high-degree hubs.
    pub fn barabasi_albert(
        n: usize,
        attachments: usize,
        rng: &mut Rng,
    ) -> Result<Self, EpidemicsError> {
        if n == 0 {
            return Err(EpidemicsError::EmptyPopulation);
        }
        if attachments == 0 {
            return Err(EpidemicsError::InvalidNetwork(
                "attachments must be at least 1",
            ));
        }
        if n <= attachments {
            return Err(EpidemicsError::InvalidNetwork(
                "population n must exceed attachments per node",
            ));
        }

        let m0 = (attachments + 1).min(n);
        let mut adjacency = vec![Vec::new(); n];
        let mut stubs: Vec<u32> = Vec::with_capacity(n * attachments * 2 + m0 * m0);
        let mut edge_count = 0usize;

        for u in 0..m0 {
            for v in (u + 1)..m0 {
                adjacency[u].push(PersonId::new(v as u32));
                adjacency[v].push(PersonId::new(u as u32));
                stubs.push(u as u32);
                stubs.push(v as u32);
                edge_count += 1;
            }
        }

        let mut targets: Vec<u32> = Vec::with_capacity(attachments);
        for new_node in m0..n {
            targets.clear();
            let mut attempts = 0usize;
            while targets.len() < attachments && attempts < attachments * 32 {
                attempts += 1;
                let pick = if stubs.is_empty() {
                    rng.range_u32(0, new_node as u32)
                } else {
                    let idx = rng.range_u32(0, stubs.len() as u32) as usize;
                    stubs[idx]
                };
                if !targets.contains(&pick) {
                    targets.push(pick);
                }
            }
            if targets.len() < attachments {
                for cand in 0..(new_node as u32) {
                    if !targets.contains(&cand) {
                        targets.push(cand);
                        if targets.len() == attachments {
                            break;
                        }
                    }
                }
            }
            for &t in &targets {
                adjacency[new_node].push(PersonId::new(t));
                adjacency[t as usize].push(PersonId::new(new_node as u32));
                stubs.push(new_node as u32);
                stubs.push(t);
                edge_count += 1;
            }
        }

        for list in &mut adjacency {
            list.sort_unstable();
        }
        let mut positions = hub_radial_positions(&adjacency);
        if n <= 240 {
            relax_layout(&adjacency, &mut positions, 28);
        }
        Ok(Self {
            adjacency,
            positions,
            edge_count,
        })
    }

    /// Builds a Watts–Strogatz small-world network: a ring lattice where each
    /// node connects to `k_neighbors` nearest neighbours (`k_neighbors` even,
    /// `2 <= k_neighbors < n`), then each clockwise edge is rewired with
    /// probability `rewire_prob`.
    pub fn watts_strogatz(
        n: usize,
        k_neighbors: usize,
        rewire_prob: f64,
        rng: &mut Rng,
    ) -> Result<Self, EpidemicsError> {
        if n == 0 {
            return Err(EpidemicsError::EmptyPopulation);
        }
        if k_neighbors < 2 || k_neighbors % 2 != 0 || k_neighbors >= n {
            return Err(EpidemicsError::InvalidNetwork(
                "k_neighbors must be even and satisfy 2 <= k_neighbors < n",
            ));
        }
        if !rewire_prob.is_finite() || !(0.0..=1.0).contains(&rewire_prob) {
            return Err(EpidemicsError::InvalidParameter("rewire_prob"));
        }

        let half_k = k_neighbors / 2;
        let mut adjacency = vec![Vec::with_capacity(k_neighbors); n];
        for u in 0..n {
            for d in 1..=half_k {
                let v = (u + d) % n;
                adjacency[u].push(PersonId::new(v as u32));
                adjacency[v].push(PersonId::new(u as u32));
            }
        }

        for u in 0..n {
            for d in 1..=half_k {
                let old_v = (u + d) % n;
                if !rng.chance(rewire_prob) {
                    continue;
                }
                let u_id = PersonId::new(u as u32);
                let old_v_id = PersonId::new(old_v as u32);
                if !adjacency[u].contains(&old_v_id) {
                    continue;
                }
                let mut new_v = None;
                for _ in 0..32 {
                    let cand = rng.range_u32(0, n as u32) as usize;
                    let cand_id = PersonId::new(cand as u32);
                    if cand != u && cand != old_v && !adjacency[u].contains(&cand_id) {
                        new_v = Some(cand);
                        break;
                    }
                }
                if let Some(nv) = new_v {
                    adjacency[u].retain(|&x| x != old_v_id);
                    adjacency[old_v].retain(|&x| x != u_id);
                    let nv_id = PersonId::new(nv as u32);
                    adjacency[u].push(nv_id);
                    adjacency[nv].push(u_id);
                }
            }
        }

        let edge_count = finalize_adjacency(&mut adjacency);
        let positions = ring_positions(n);
        Ok(Self {
            adjacency,
            positions,
            edge_count,
        })
    }

    /// Builds an undirected contact network from caller-supplied per-person
    /// contact lists. Edges are symmetrised, self-loops are ignored, and
    /// duplicate edges are deduplicated.
    pub fn from_contact_lists(contacts: &[&[PersonId]]) -> Result<Self, EpidemicsError> {
        let n = contacts.len();
        if n == 0 {
            return Err(EpidemicsError::EmptyPopulation);
        }
        let mut adjacency = vec![Vec::new(); n];
        for (u, list) in contacts.iter().enumerate() {
            let u_id = PersonId::new(u as u32);
            for &v_id in *list {
                let v = v_id.index();
                if v >= n {
                    return Err(EpidemicsError::InvalidPerson(v_id.as_u32()));
                }
                if v == u {
                    continue;
                }
                adjacency[u].push(v_id);
                adjacency[v].push(u_id);
            }
        }
        let edge_count = finalize_adjacency(&mut adjacency);
        let positions = sunflower_positions(n);
        Ok(Self {
            adjacency,
            positions,
            edge_count,
        })
    }

    /// Builds an undirected contact network on `n` people from an edge list.
    pub fn from_edges(n: usize, edges: &[(PersonId, PersonId)]) -> Result<Self, EpidemicsError> {
        if n == 0 {
            return Err(EpidemicsError::EmptyPopulation);
        }
        let mut adjacency = vec![Vec::new(); n];
        for &(a, b) in edges {
            if a.index() >= n {
                return Err(EpidemicsError::InvalidPerson(a.as_u32()));
            }
            if b.index() >= n {
                return Err(EpidemicsError::InvalidPerson(b.as_u32()));
            }
            if a == b {
                continue;
            }
            adjacency[a.index()].push(b);
            adjacency[b.index()].push(a);
        }
        let edge_count = finalize_adjacency(&mut adjacency);
        let positions = sunflower_positions(n);
        Ok(Self {
            adjacency,
            positions,
            edge_count,
        })
    }

    /// Number of individuals in the network.
    pub fn person_count(&self) -> usize {
        self.adjacency.len()
    }

    /// Number of undirected contact edges in the network.
    pub fn edge_count(&self) -> usize {
        self.edge_count
    }

    /// Returns the sorted slice of direct contacts for `id` (empty if out of bounds).
    pub fn contacts(&self, id: PersonId) -> &[PersonId] {
        self.adjacency.get(id.index()).map_or(&[], Vec::as_slice)
    }

    /// Degree (number of contacts) of `id` (0 if out of bounds).
    pub fn degree(&self, id: PersonId) -> usize {
        self.contacts(id).len()
    }

    /// Mean degree `<k>` across all individuals.
    pub fn mean_degree(&self) -> f64 {
        if self.adjacency.is_empty() {
            return 0.0;
        }
        (2 * self.edge_count) as f64 / self.adjacency.len() as f64
    }

    /// Second moment of the degree distribution `<k^2>`.
    pub fn degree_second_moment(&self) -> f64 {
        if self.adjacency.is_empty() {
            return 0.0;
        }
        let sum_sq: f64 = self
            .adjacency
            .iter()
            .map(|adj| {
                let k = adj.len() as f64;
                k * k
            })
            .sum();
        sum_sq / self.adjacency.len() as f64
    }

    /// Mean excess degree `<k^2 - k> / <k>`, which governs the epidemic
    /// threshold on heterogeneous networks (`R0_net = T * excess_degree`).
    pub fn excess_degree(&self) -> f64 {
        let mean_k = self.mean_degree();
        if mean_k <= 0.0 {
            return 0.0;
        }
        (self.degree_second_moment() - mean_k) / mean_k
    }

    /// Mean local Watts–Strogatz clustering coefficient in `[0, 1]`.
    pub fn clustering_coefficient(&self) -> f64 {
        if self.adjacency.is_empty() {
            return 0.0;
        }
        let mut total = 0.0;
        for adj in &self.adjacency {
            let k = adj.len();
            if k < 2 {
                continue;
            }
            let mut triangles = 0usize;
            for i in 0..k {
                let ni = adj[i].index();
                let ni_adj = &self.adjacency[ni];
                for &nj_id in &adj[(i + 1)..k] {
                    if ni_adj.binary_search(&nj_id).is_ok() {
                        triangles += 1;
                    }
                }
            }
            let possible = k * (k - 1) / 2;
            total += triangles as f64 / possible as f64;
        }
        total / self.adjacency.len() as f64
    }

    /// Returns up to `count` highest-degree individuals (ties broken by `PersonId`).
    pub fn top_hubs(&self, count: usize) -> Vec<PersonId> {
        let mut pairs: Vec<(usize, PersonId)> = self
            .adjacency
            .iter()
            .enumerate()
            .map(|(i, adj)| (adj.len(), PersonId::new(i as u32)))
            .collect();
        pairs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        pairs.into_iter().take(count).map(|(_, id)| id).collect()
    }

    /// Returns all unique undirected edges `(u, v)` with `u < v`.
    pub fn edges(&self) -> Vec<(PersonId, PersonId)> {
        let mut out = Vec::with_capacity(self.edge_count);
        for (u, adj) in self.adjacency.iter().enumerate() {
            let u_id = PersonId::new(u as u32);
            for &v_id in adj {
                if u_id < v_id {
                    out.push((u_id, v_id));
                }
            }
        }
        out
    }

    /// Returns the 3D layout coordinates of all individuals.
    pub fn positions(&self) -> &[Vec3] {
        &self.positions
    }

    /// Returns the 3D coordinate of `id`, if in bounds.
    pub fn position(&self, id: PersonId) -> Option<Vec3> {
        self.positions.get(id.index()).copied()
    }

    /// Replaces the 3D coordinates of all individuals (for embedding inside a
    /// game world or custom map layout).
    pub fn set_positions(&mut self, positions: &[Vec3]) -> Result<(), EpidemicsError> {
        if positions.len() != self.adjacency.len() {
            return Err(EpidemicsError::PositionCountMismatch {
                expected: self.adjacency.len(),
                actual: positions.len(),
            });
        }
        for p in positions {
            if !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite() {
                return Err(EpidemicsError::InvalidParameter("positions"));
            }
        }
        self.positions.clear();
        self.positions.extend_from_slice(positions);
        Ok(())
    }
}

fn finalize_adjacency(adjacency: &mut [Vec<PersonId>]) -> usize {
    let mut edge_double = 0usize;
    for list in adjacency {
        list.sort_unstable();
        list.dedup();
        edge_double += list.len();
    }
    edge_double / 2
}

/// Exact Batagelj–Brandes (2005) `O(n + m)` geometric-skip sampler for sparse
/// undirected `G(n, p)` graphs (`0 < p < 0.5`).
fn erdos_renyi_sparse(n: usize, p: f64, rng: &mut Rng) -> (Vec<Vec<PersonId>>, usize) {
    let mut adjacency = vec![Vec::new(); n];
    let mut edge_count = 0usize;
    let log_q = float::ln(1.0 - p);
    let max_pairs = (n as f64) * (n as f64);
    let mut u = 0usize;
    let mut v = 0usize;
    loop {
        let r = rng.next_f64();
        let skip_f = float::ln(1.0 - r) / log_q;
        if !skip_f.is_finite() || skip_f >= max_pairs {
            break;
        }
        v += 1 + (skip_f as usize);
        while v >= n && u + 1 < n {
            v = v - n + u + 2;
            u += 1;
        }
        if u + 1 >= n || v >= n {
            break;
        }
        adjacency[u].push(PersonId::new(v as u32));
        adjacency[v].push(PersonId::new(u as u32));
        edge_count += 1;
    }
    (adjacency, edge_count)
}
