//! N-body integrators: symplectic `Leapfrog` (KDK), `Yoshida4` (4th-order
//! triple-jump), `WisdomHolman` (democratic heliocentric Kepler-splitting),
//! and classical `Rk4` (included explicitly as a non-symplectic teaching
//! contrast).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{float::sqrt, Vec3};

use crate::error::OrbitsError;
use crate::kepler::propagate_universal;
use crate::system::{Body, TestParticle};

/// Time-stepping integrator for an n-body [`crate::System`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Integrator {
    /// Second-order symplectic kick–drift–kick leapfrog. Conserves angular
    /// momentum identically for central forces (Kepler's second law to round-off).
    Leapfrog,
    /// Fourth-order symplectic triple-jump composition of leapfrog (Yoshida 1990).
    /// Default integrator for accurate solar-system runs.
    #[default]
    Yoshida4,
    /// Second-order symplectic Kepler-splitting integrator (Wisdom & Holman 1991)
    /// in democratic heliocentric coordinates using universal-variable `f`/`g` drift.
    WisdomHolman,
    /// Classical fourth-order Runge–Kutta (non-symplectic). Included solely as a
    /// teaching contrast to demonstrate secular energy drift.
    Rk4,
}

// Yoshida (1990) 4th-order symplectic triple-jump coefficients:
//   cbrt(2) = 2^(1/3)
//   w1 = 1 / (2 - 2^(1/3))
//   w0 = -2^(1/3) * w1
const CBRT_2: f64 = 1.259_921_049_894_873_2;
const YOSHIDA_W1: f64 = 1.0 / (2.0 - CBRT_2);
const YOSHIDA_W0: f64 = -CBRT_2 * YOSHIDA_W1;
const YOSHIDA_C1: f64 = 0.5 * YOSHIDA_W1;
const YOSHIDA_C2: f64 = 0.5 * (YOSHIDA_W0 + YOSHIDA_W1);
const YOSHIDA_C3: f64 = YOSHIDA_C2;
const YOSHIDA_C4: f64 = YOSHIDA_C1;
const YOSHIDA_D1: f64 = YOSHIDA_W1;
const YOSHIDA_D2: f64 = YOSHIDA_W0;
const YOSHIDA_D3: f64 = YOSHIDA_W1;

/// Advances massive `bodies` and massless `particles` by fixed `dt` (seconds)
/// using `integrator`.
pub(crate) fn step_system(
    integrator: Integrator,
    bodies: &mut [Body],
    particles: &mut [TestParticle],
    dt: f64,
    acc_scratch: &mut Vec<Vec3>,
) -> Result<(), OrbitsError> {
    if bodies.is_empty() && particles.is_empty() {
        return Ok(());
    }
    match integrator {
        Integrator::Leapfrog => {
            step_leapfrog_kdk(bodies, particles, dt, acc_scratch);
            Ok(())
        }
        Integrator::Yoshida4 => {
            step_yoshida4_dkd(bodies, particles, dt, acc_scratch);
            Ok(())
        }
        Integrator::WisdomHolman => step_wisdom_holman(bodies, particles, dt, acc_scratch),
        Integrator::Rk4 => {
            step_rk4(bodies, particles, dt);
            Ok(())
        }
    }
}

/// Computes pairwise gravitational accelerations among massive `bodies` in
/// fixed index order `(i < j)` for bit-determinism.
#[inline]
fn compute_body_accelerations(bodies: &[Body], acc: &mut Vec<Vec3>) {
    let n = bodies.len();
    acc.clear();
    acc.resize(n, Vec3::ZERO);
    for i in 0..n {
        let pi = bodies[i].pos;
        let gmi = bodies[i].gm;
        for j in (i + 1)..n {
            let d = bodies[j].pos - pi;
            let r2 = d.length_squared();
            if r2 > 0.0 {
                let inv_r3 = 1.0 / (r2 * sqrt(r2));
                acc[i] += d * (bodies[j].gm * inv_r3);
                acc[j] -= d * (gmi * inv_r3);
            }
        }
    }
}

/// Computes the gravitational acceleration on a massless particle at `pos` due
/// to all massive `bodies` in fixed index order.
#[inline]
fn particle_acceleration(pos: Vec3, bodies: &[Body]) -> Vec3 {
    let mut a = Vec3::ZERO;
    for b in bodies {
        let d = b.pos - pos;
        let r2 = d.length_squared();
        if r2 > 0.0 {
            let inv_r3 = 1.0 / (r2 * sqrt(r2));
            a += d * (b.gm * inv_r3);
        }
    }
    a
}

#[inline]
fn drift_all(bodies: &mut [Body], particles: &mut [TestParticle], dt: f64) {
    for b in bodies.iter_mut() {
        b.pos += b.vel * dt;
    }
    for p in particles.iter_mut() {
        p.pos += p.vel * dt;
    }
}

#[inline]
fn kick_all(bodies: &mut [Body], particles: &mut [TestParticle], dt: f64, acc: &mut Vec<Vec3>) {
    compute_body_accelerations(bodies, acc);
    for (b, &a) in bodies.iter_mut().zip(acc.iter()) {
        b.vel += a * dt;
    }
    for p in particles.iter_mut() {
        let a = particle_acceleration(p.pos, bodies);
        p.vel += a * dt;
    }
}

/// Kick–drift–kick symplectic leapfrog.
fn step_leapfrog_kdk(
    bodies: &mut [Body],
    particles: &mut [TestParticle],
    dt: f64,
    acc: &mut Vec<Vec3>,
) {
    let half = 0.5 * dt;
    kick_all(bodies, particles, half, acc);
    drift_all(bodies, particles, dt);
    kick_all(bodies, particles, half, acc);
}

/// Drift–kick–drift 4th-order symplectic Yoshida (1990) integrator (3 force evals).
fn step_yoshida4_dkd(
    bodies: &mut [Body],
    particles: &mut [TestParticle],
    dt: f64,
    acc: &mut Vec<Vec3>,
) {
    drift_all(bodies, particles, YOSHIDA_C1 * dt);
    kick_all(bodies, particles, YOSHIDA_D1 * dt, acc);
    drift_all(bodies, particles, YOSHIDA_C2 * dt);
    kick_all(bodies, particles, YOSHIDA_D2 * dt, acc);
    drift_all(bodies, particles, YOSHIDA_C3 * dt);
    kick_all(bodies, particles, YOSHIDA_D3 * dt, acc);
    drift_all(bodies, particles, YOSHIDA_C4 * dt);
}

/// Democratic heliocentric Wisdom–Holman (1991) / Duncan–Levison–Lee (1998)
/// symplectic Kepler-splitting integrator.
fn step_wisdom_holman(
    bodies: &mut [Body],
    particles: &mut [TestParticle],
    dt: f64,
    acc: &mut Vec<Vec3>,
) -> Result<(), OrbitsError> {
    if bodies.is_empty() || (bodies.len() < 2 && particles.is_empty()) || bodies[0].gm <= 0.0 {
        step_leapfrog_kdk(bodies, particles, dt, acc);
        return Ok(());
    }

    let n = bodies.len();
    let gm0 = bodies[0].gm;

    // System barycentre and total GM.
    let mut gm_tot = 0.0;
    let mut r_bary = Vec3::ZERO;
    let mut v_bary = Vec3::ZERO;
    for b in bodies.iter() {
        gm_tot += b.gm;
        r_bary += b.pos * b.gm;
        v_bary += b.vel * b.gm;
    }
    r_bary = r_bary / gm_tot;
    v_bary = v_bary / gm_tot;

    // Democratic heliocentric coordinates for planets (indices 1..n):
    //   Q_i = r_i - r_0   (heliocentric positions)
    //   P_i = v_i - v_bary (barycentric velocities)
    let r0 = bodies[0].pos;
    let mut q_bodies: Vec<Vec3> = bodies[1..].iter().map(|b| b.pos - r0).collect();
    let mut p_bodies: Vec<Vec3> = bodies[1..].iter().map(|b| b.vel - v_bary).collect();
    let mut q_parts: Vec<Vec3> = particles.iter().map(|p| p.pos - r0).collect();
    let mut p_parts: Vec<Vec3> = particles.iter().map(|p| p.vel - v_bary).collect();

    let half = 0.5 * dt;

    // Half sun-drift S(dt/2)
    sun_drift(bodies, gm0, &mut q_bodies, &p_bodies, &mut q_parts, half);
    // Half interaction kick K(dt/2)
    interaction_kick(
        bodies,
        &q_bodies,
        &mut p_bodies,
        &q_parts,
        &mut p_parts,
        half,
    );

    // Full Kepler drift around GM_0 using universal variables.
    for i in 0..(n - 1) {
        let (qn, pn) = propagate_universal(q_bodies[i], p_bodies[i], gm0, dt)?;
        q_bodies[i] = qn;
        p_bodies[i] = pn;
    }
    for k in 0..particles.len() {
        let (qn, pn) = propagate_universal(q_parts[k], p_parts[k], gm0, dt)?;
        q_parts[k] = qn;
        p_parts[k] = pn;
    }

    // Half interaction kick K(dt/2)
    interaction_kick(
        bodies,
        &q_bodies,
        &mut p_bodies,
        &q_parts,
        &mut p_parts,
        half,
    );
    // Half sun-drift S(dt/2)
    sun_drift(bodies, gm0, &mut q_bodies, &p_bodies, &mut q_parts, half);

    // Advance barycentre and transform back to inertial Cartesian coordinates.
    let r_bary_new = r_bary + v_bary * dt;
    let mut sum_gm_q = Vec3::ZERO;
    let mut sum_gm_p = Vec3::ZERO;
    for i in 0..(n - 1) {
        let gmi = bodies[i + 1].gm;
        sum_gm_q += q_bodies[i] * gmi;
        sum_gm_p += p_bodies[i] * gmi;
    }

    let r_sun = r_bary_new - sum_gm_q / gm_tot;
    let v_sun = v_bary - sum_gm_p / gm0;

    bodies[0].pos = r_sun;
    bodies[0].vel = v_sun;
    for i in 0..(n - 1) {
        bodies[i + 1].pos = r_sun + q_bodies[i];
        bodies[i + 1].vel = v_bary + p_bodies[i];
    }
    for k in 0..particles.len() {
        particles[k].pos = r_sun + q_parts[k];
        particles[k].vel = v_bary + p_parts[k];
    }

    Ok(())
}

#[inline]
fn sun_drift(
    bodies: &[Body],
    gm0: f64,
    q_bodies: &mut [Vec3],
    p_bodies: &[Vec3],
    q_parts: &mut [Vec3],
    dt: f64,
) {
    let mut sum_gm_p = Vec3::ZERO;
    for (i, p) in p_bodies.iter().enumerate() {
        sum_gm_p += *p * bodies[i + 1].gm;
    }
    let shift = sum_gm_p * (dt / gm0);
    for q in q_bodies.iter_mut() {
        *q += shift;
    }
    for q in q_parts.iter_mut() {
        *q += shift;
    }
}

#[inline]
fn interaction_kick(
    bodies: &[Body],
    q_bodies: &[Vec3],
    p_bodies: &mut [Vec3],
    q_parts: &[Vec3],
    p_parts: &mut [Vec3],
    dt: f64,
) {
    let m = q_bodies.len();
    for i in 0..m {
        let qi = q_bodies[i];
        let gmi = bodies[i + 1].gm;
        for j in (i + 1)..m {
            let d = q_bodies[j] - qi;
            let r2 = d.length_squared();
            if r2 > 0.0 {
                let inv_r3 = dt / (r2 * sqrt(r2));
                p_bodies[i] += d * (bodies[j + 1].gm * inv_r3);
                p_bodies[j] -= d * (gmi * inv_r3);
            }
        }
    }
    for k in 0..q_parts.len() {
        let qp = q_parts[k];
        let mut dv = Vec3::ZERO;
        for i in 0..m {
            let d = q_bodies[i] - qp;
            let r2 = d.length_squared();
            if r2 > 0.0 {
                let inv_r3 = dt / (r2 * sqrt(r2));
                dv += d * (bodies[i + 1].gm * inv_r3);
            }
        }
        p_parts[k] += dv;
    }
}

/// Classical 4th-order Runge–Kutta (non-symplectic teaching contrast).
fn step_rk4(bodies: &mut [Body], particles: &mut [TestParticle], dt: f64) {
    let n = bodies.len();
    let m = particles.len();

    let eval = |b_state: &[Body], p_state: &[TestParticle]| -> (Vec<Vec3>, Vec<Vec3>) {
        let mut ba = vec![Vec3::ZERO; n];
        for i in 0..n {
            let pi = b_state[i].pos;
            let gmi = b_state[i].gm;
            for j in (i + 1)..n {
                let d = b_state[j].pos - pi;
                let r2 = d.length_squared();
                if r2 > 0.0 {
                    let inv_r3 = 1.0 / (r2 * sqrt(r2));
                    ba[i] += d * (b_state[j].gm * inv_r3);
                    ba[j] -= d * (gmi * inv_r3);
                }
            }
        }
        let mut pa = Vec::with_capacity(m);
        for p in p_state {
            pa.push(particle_acceleration(p.pos, b_state));
        }
        (ba, pa)
    };

    // Stage 1
    let (k1_bv, k1_pv) = eval(bodies, particles);
    let k1_bx: Vec<Vec3> = bodies.iter().map(|b| b.vel).collect();
    let k1_px: Vec<Vec3> = particles.iter().map(|p| p.vel).collect();

    // Stage 2
    let half = 0.5 * dt;
    let b2: Vec<Body> = bodies
        .iter()
        .enumerate()
        .map(|(i, b)| Body {
            gm: b.gm,
            pos: b.pos + k1_bx[i] * half,
            vel: b.vel + k1_bv[i] * half,
        })
        .collect();
    let p2: Vec<TestParticle> = particles
        .iter()
        .enumerate()
        .map(|(i, p)| TestParticle {
            pos: p.pos + k1_px[i] * half,
            vel: p.vel + k1_pv[i] * half,
        })
        .collect();
    let (k2_bv, k2_pv) = eval(&b2, &p2);
    let k2_bx: Vec<Vec3> = b2.iter().map(|b| b.vel).collect();
    let k2_px: Vec<Vec3> = p2.iter().map(|p| p.vel).collect();

    // Stage 3
    let b3: Vec<Body> = bodies
        .iter()
        .enumerate()
        .map(|(i, b)| Body {
            gm: b.gm,
            pos: b.pos + k2_bx[i] * half,
            vel: b.vel + k2_bv[i] * half,
        })
        .collect();
    let p3: Vec<TestParticle> = particles
        .iter()
        .enumerate()
        .map(|(i, p)| TestParticle {
            pos: p.pos + k2_px[i] * half,
            vel: p.vel + k2_pv[i] * half,
        })
        .collect();
    let (k3_bv, k3_pv) = eval(&b3, &p3);
    let k3_bx: Vec<Vec3> = b3.iter().map(|b| b.vel).collect();
    let k3_px: Vec<Vec3> = p3.iter().map(|p| p.vel).collect();

    // Stage 4
    let b4: Vec<Body> = bodies
        .iter()
        .enumerate()
        .map(|(i, b)| Body {
            gm: b.gm,
            pos: b.pos + k3_bx[i] * dt,
            vel: b.vel + k3_bv[i] * dt,
        })
        .collect();
    let p4: Vec<TestParticle> = particles
        .iter()
        .enumerate()
        .map(|(i, p)| TestParticle {
            pos: p.pos + k3_px[i] * dt,
            vel: p.vel + k3_pv[i] * dt,
        })
        .collect();
    let (k4_bv, k4_pv) = eval(&b4, &p4);
    let k4_bx: Vec<Vec3> = b4.iter().map(|b| b.vel).collect();
    let k4_px: Vec<Vec3> = p4.iter().map(|p| p.vel).collect();

    let sixth = dt / 6.0;
    for i in 0..n {
        bodies[i].pos += (k1_bx[i] + k2_bx[i] * 2.0 + k3_bx[i] * 2.0 + k4_bx[i]) * sixth;
        bodies[i].vel += (k1_bv[i] + k2_bv[i] * 2.0 + k3_bv[i] * 2.0 + k4_bv[i]) * sixth;
    }
    for i in 0..m {
        particles[i].pos += (k1_px[i] + k2_px[i] * 2.0 + k3_px[i] * 2.0 + k4_px[i]) * sixth;
        particles[i].vel += (k1_pv[i] + k2_pv[i] * 2.0 + k3_pv[i] * 2.0 + k4_pv[i]) * sixth;
    }
}
