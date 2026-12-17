//! Sparse nodal-analysis assembly and cached [`SparseLu`] solver for
//! [`crate::network::ThermalNetwork`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{SparseLu, SparseMatrix, SymbolicLu};

use crate::error::ThermalError;
use crate::laws::LinkKind;

/// How many Newton rounds [`crate::ThermalNetwork::steady_state`] takes when
/// the network radiates. A fixed count (not "until close") keeps the answer
/// bit-identical on every machine; Newton doubles its correct digits each
/// round once close, so 40 is far more than any scene here needs.
pub(crate) const RADIATION_ROUNDS: usize = 40;

/// One lump of the network.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Node {
    /// Heat capacity `C`, J/K (ignored for a boundary).
    pub capacity: f64,
    /// Held at its temperature regardless of heat flow.
    pub fixed: bool,
    /// Heat put in by a source (a fire, a bulb, a heater), W.
    pub power: f64,
}

/// A link between two nodes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Link {
    pub a: usize,
    pub b: usize,
    pub kind: LinkKind,
}

/// Which slope a link stamps into the system matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slope {
    /// The conductance `G` at the start of the step on both ends: the
    /// linearised backward-Euler step.
    Conductance,
    /// Each end's tangent [`LinkKind::slopes`]: one Newton round.
    Newton,
}

/// Cached symbolic ordering and numeric sparse LU factors for repeated time
/// steps on a fixed thermal network topology.
#[derive(Debug, Clone, Default)]
pub(crate) struct ThermalSolverCache {
    symbolic: Option<SymbolicLu>,
    lu: Option<SparseLu>,
}

impl PartialEq for ThermalSolverCache {
    /// Memoised factorisation state does not affect physical equality between
    /// two thermal networks.
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl ThermalSolverCache {
    /// Drops cached symbolic and numeric factors after a topology or link edit.
    pub(crate) fn invalidate(&mut self) {
        self.symbolic = None;
        self.lu = None;
    }

    /// Solves `A·ΔT = b` for free-node changes, reusing cached symbolic
    /// ordering and attempting numeric [`SparseLu::refactor`] before falling
    /// back to a fresh [`SparseLu::factor`]. On error, leaves the cache
    /// untouched.
    pub(crate) fn solve_cached(
        &mut self,
        a: &SparseMatrix,
        b: &[f64],
    ) -> Result<Vec<f64>, ThermalError> {
        let n = b.len();
        if let Some(mut lu) = self.lu.clone().filter(|lu| lu.n == n) {
            if lu.refactor(a).is_ok() {
                let delta = lu.solve(b)?;
                self.lu = Some(lu);
                return Ok(delta);
            }
        }
        let sym = match &self.symbolic {
            Some(s) if s.n == n => s.clone(),
            _ => SymbolicLu::new(a),
        };
        let lu = SparseLu::factor(&sym, a)?;
        let delta = lu.solve(b)?;
        self.symbolic = Some(sym);
        self.lu = Some(lu);
        Ok(delta)
    }

    /// Borrows the cached symbolic ordering if its dimension matches `n`.
    pub(crate) fn symbolic_for(&self, n: usize) -> Option<&SymbolicLu> {
        self.symbolic.as_ref().filter(|s| s.n == n)
    }
}

/// Positions of the free nodes in the solve (boundaries are not unknowns).
pub(crate) fn free_slots(nodes: &[Node]) -> (Vec<Option<usize>>, usize) {
    let mut slot = vec![None; nodes.len()];
    let mut n = 0;
    for (i, node) in nodes.iter().enumerate() {
        if !node.fixed {
            slot[i] = Some(n);
            n += 1;
        }
    }
    (slot, n)
}

/// Builds the sparse heat-balance system `A·ΔT = b` over the `n` free nodes:
/// each node's storage term `C·storage` and source power, then every link's
/// stamp, with flows evaluated at `temps`.
pub(crate) fn assemble_system(
    nodes: &[Node],
    links: &[Link],
    slot: &[Option<usize>],
    n: usize,
    storage: f64,
    temps: &[f64],
    slope: Slope,
) -> (SparseMatrix, Vec<f64>) {
    let mut a = SparseMatrix::new(n, n);
    let mut b = vec![0.0; n];
    for (node, s) in nodes.iter().zip(slot) {
        if let Some(s) = *s {
            a.add(s, s, node.capacity * storage);
            b[s] += node.power;
        }
    }
    for l in links {
        let (ta, tb) = (temps[l.a], temps[l.b]);
        let g = l.kind.conductance(ta, tb);
        let k = match slope {
            Slope::Conductance => (g, g),
            Slope::Newton => l.kind.slopes(ta, tb),
        };
        stamp_link(&mut a, &mut b, (slot[l.a], slot[l.b]), k, g * (ta - tb));
    }
    (a, b)
}

/// Solves for the steady-state temperatures without mutating the network,
/// reusing the cached symbolic ordering (if any) and numeric factor pattern
/// across Newton radiation rounds.
pub(crate) fn solve_steady_state(
    nodes: &[Node],
    links: &[Link],
    initial_temps: &[f64],
    rounds: usize,
    cache: &ThermalSolverCache,
) -> Result<Vec<f64>, ThermalError> {
    let mut temps = initial_temps.to_vec();
    let (slot, n) = free_slots(nodes);
    let mut local_sym: Option<SymbolicLu> = cache.symbolic_for(n).cloned();
    let mut local_lu: Option<SparseLu> = None;

    for _ in 0..rounds {
        let (a, b) = assemble_system(nodes, links, &slot, n, 0.0, &temps, Slope::Newton);
        let delta = if let Some(ref mut lu) = local_lu {
            if lu.refactor(&a).is_ok() {
                lu.solve(&b)?
            } else {
                let sym = local_sym.get_or_insert_with(|| SymbolicLu::new(&a));
                let fresh = SparseLu::factor(sym, &a)?;
                let d = fresh.solve(&b)?;
                *lu = fresh;
                d
            }
        } else {
            let sym = local_sym.get_or_insert_with(|| SymbolicLu::new(&a));
            let fresh = SparseLu::factor(sym, &a)?;
            let d = fresh.solve(&b)?;
            local_lu = Some(fresh);
            d
        };
        let scattered = scatter(&slot, &delta);
        add_in_place(&mut temps, &scattered);
    }
    Ok(temps)
}

/// Adds one link into the sparse system `A·ΔT = b`: its slopes `k = (k1, k2)`
/// (how the flow changes as each end warms) and its flow `q` from its first
/// node to its second at the evaluation temperatures. `slots` are the two
/// nodes' rows, `None` for a boundary.
pub(crate) fn stamp_link(
    a: &mut SparseMatrix,
    b: &mut [f64],
    slots: (Option<usize>, Option<usize>),
    k: (f64, f64),
    q: f64,
) {
    let (k1, k2) = k;
    if let Some(sa) = slots.0 {
        a.add(sa, sa, k1);
        b[sa] -= q;
    }
    if let Some(sb) = slots.1 {
        a.add(sb, sb, k2);
        b[sb] += q;
    }
    if let (Some(sa), Some(sb)) = slots {
        a.add(sa, sb, -k2);
        a.add(sb, sa, -k1);
    }
}

/// Spreads the solved changes of the free nodes (`delta`, in solve order)
/// back over every node: a free node gets its change, a boundary `0`.
pub(crate) fn scatter(slot: &[Option<usize>], delta: &[f64]) -> Vec<f64> {
    slot.iter()
        .map(|s| s.and_then(|s| delta.get(s).copied()).unwrap_or(0.0))
        .collect()
}

/// `temps[i] += delta[i]` for every node.
pub(crate) fn add_in_place(temps: &mut [f64], delta: &[f64]) {
    for (t, d) in temps.iter_mut().zip(delta) {
        *t += d;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::{lu_solve, DenseMatrix};

    /// The link stamp of nodal analysis: between two free nodes it puts +g
    /// on both diagonals and −g off the diagonal, and moves the flow q out
    /// of the first node's right-hand side into the second's.
    #[test]
    fn stamp_link_between_two_free_nodes() {
        let mut a = SparseMatrix::new(2, 2);
        let mut b = vec![0.0; 2];
        stamp_link(&mut a, &mut b, (Some(0), Some(1)), (3.0, 3.0), 6.0);
        let csc = a.to_csc();
        assert_eq!(csc.values, vec![3.0, -3.0, -3.0, 3.0]);
        assert_eq!(b, vec![-6.0, 6.0]);
    }

    /// With unequal Newton slopes (a radiating link whose ends differ in
    /// temperature) each column carries its own end's slope, so each column in
    /// CSC order sums to zero and heat is neither made nor lost.
    #[test]
    fn stamp_link_with_unequal_slopes_keeps_each_column_balanced() {
        let mut a = SparseMatrix::new(2, 2);
        let mut b = vec![0.0; 2];
        stamp_link(&mut a, &mut b, (Some(0), Some(1)), (4.0, 1.0), 2.0);
        let csc = a.to_csc();
        // Column 0 holds rows (0, 1) -> [4.0, -4.0]; column 1 holds rows (0, 1) -> [-1.0, 1.0].
        assert_eq!(csc.values, vec![4.0, -4.0, -1.0, 1.0]);
        assert_eq!(csc.values[0] + csc.values[1], 0.0);
        assert_eq!(csc.values[2] + csc.values[3], 0.0);
    }

    /// A boundary end of a link is not an unknown, so only the free end's
    /// diagonal and right-hand side change; there is nothing off-diagonal.
    #[test]
    fn stamp_link_to_a_boundary_touches_only_the_free_end() {
        let mut a = SparseMatrix::new(1, 1);
        let mut b = vec![0.0; 1];
        stamp_link(&mut a, &mut b, (Some(0), None), (2.0, 2.0), 5.0);
        let csc1 = a.to_csc();
        assert_eq!(
            (csc1.values.first().copied().unwrap_or(0.0), b[0]),
            (2.0, -5.0)
        );
        let mut a = SparseMatrix::new(1, 1);
        let mut b = vec![0.0; 1];
        stamp_link(&mut a, &mut b, (None, Some(0)), (2.0, 2.0), 5.0);
        let csc2 = a.to_csc();
        assert_eq!(
            (csc2.values.first().copied().unwrap_or(0.0), b[0]),
            (2.0, 5.0)
        );
    }

    /// Scattering puts each solved change back on its own node and gives
    /// every boundary a change of zero.
    #[test]
    fn scatter_returns_changes_in_node_order() {
        let slot = [Some(0), None, Some(1)];
        assert_eq!(scatter(&slot, &[1.5, -2.0]), vec![1.5, 0.0, -2.0]);
        assert_eq!(scatter(&[None, None], &[]), vec![0.0, 0.0]);
    }

    /// Adding the changes in place moves each temperature by its own change.
    #[test]
    fn add_in_place_adds_element_by_element() {
        let mut t = vec![300.0, 310.0];
        add_in_place(&mut t, &[1.0, -2.5]);
        assert_eq!(t, vec![301.0, 307.5]);
    }

    /// Plan acceptance test: sparse LU (including cached symbolic reuse and
    /// numeric refactorisation) matches dense LU within 1e-10 max relative
    /// difference on a multi-node radiating and conducting thermal network.
    #[test]
    fn sparse_lu_matches_dense() {
        let n_free = 24usize;
        let mut nodes = Vec::with_capacity(n_free + 2);
        let mut temps = Vec::with_capacity(n_free + 2);
        // Boundary 0 (cold outside) and boundary 1 (warm ground).
        nodes.push(Node {
            capacity: 0.0,
            fixed: true,
            power: 0.0,
        });
        temps.push(275.0);
        nodes.push(Node {
            capacity: 0.0,
            fixed: true,
            power: 0.0,
        });
        temps.push(285.0);
        for i in 0..n_free {
            let cap = if i % 4 == 0 {
                0.0
            } else {
                500.0 + 100.0 * (i as f64)
            };
            let power = if i % 5 == 0 { 150.0 } else { 0.0 };
            nodes.push(Node {
                capacity: cap,
                fixed: false,
                power,
            });
            temps.push(290.0 + 4.0 * (i as f64));
        }
        let mut links = Vec::new();
        for i in 0..n_free {
            let curr = i + 2;
            if i + 1 < n_free {
                links.push(Link {
                    a: curr,
                    b: curr + 1,
                    kind: LinkKind::Conductance(2.5 + 0.2 * (i as f64)),
                });
            }
            if i + 3 < n_free {
                links.push(Link {
                    a: curr,
                    b: curr + 3,
                    kind: LinkKind::Radiation {
                        emissivity: 0.85,
                        area: 0.4,
                    },
                });
            }
            if i % 3 == 0 {
                links.push(Link {
                    a: curr,
                    b: 0,
                    kind: LinkKind::Convection {
                        coefficient: 12.0,
                        area: 1.5,
                    },
                });
            }
            if i % 4 == 1 {
                links.push(Link {
                    a: curr,
                    b: 1,
                    kind: LinkKind::Conductance(1.8),
                });
            }
        }

        let (slot, n) = free_slots(&nodes);
        let mut cache = ThermalSolverCache::default();
        for step_idx in 0..3 {
            let storage = if step_idx == 2 { 0.0 } else { 1.0 / 15.0 };
            let slope = if step_idx == 2 {
                Slope::Newton
            } else {
                Slope::Conductance
            };
            let (sparse_a, b) = assemble_system(&nodes, &links, &slot, n, storage, &temps, slope);

            // Build exact dense twin of the same sparse triplets.
            let mut dense_data = vec![0.0; n * n];
            for &(r, c, v) in &sparse_a.triplets {
                dense_data[r * n + c] += v;
            }
            let dense_mat = DenseMatrix::from_row_major(n, n, dense_data).expect("square matrix");
            let dense_delta = lu_solve(&dense_mat, &b).expect("dense LU solve");
            let sparse_delta = cache.solve_cached(&sparse_a, &b).expect("sparse LU solve");

            let mut max_rel_diff = 0.0_f64;
            for (&s, &d) in sparse_delta.iter().zip(&dense_delta) {
                let scale = d.abs().max(1.0);
                let rel = (s - d).abs() / scale;
                if rel > max_rel_diff {
                    max_rel_diff = rel;
                }
            }
            assert!(
                max_rel_diff <= 1e-10,
                "step {step_idx}: sparse LU max relative diff {max_rel_diff:.3e} exceeded 1e-10"
            );
            let scattered = scatter(&slot, &sparse_delta);
            add_in_place(&mut temps, &scattered);
        }

        // Verify failure path preserves cache state cleanly.
        let before_sym = cache.symbolic_for(n).is_some();
        let singular = SparseMatrix::new(1, 1);
        assert!(matches!(
            cache.solve_cached(&singular, &[1.0]),
            Err(ThermalError::Solve(_))
        ));
        assert_eq!(cache.symbolic_for(n).is_some(), before_sym);
        cache.invalidate();
        assert!(cache.symbolic_for(n).is_none());
    }
}
