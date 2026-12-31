//! GPU compute parameter packing, vertical resolution scaling, and ray-march
//! step-count helpers shared by [`crate::room::RoomView`] and the 3D smoke
//! WebGPU driver (`site/js/gpu-smoke3d-sim.js`).

use std::vec::Vec;

use simbiguity_fluids::{Boundary, Emitter, FluidParams};

use crate::room::{RoomKind, ROOM_CELL, ROOM_NX, ROOM_NY};

/// Number of `f32` values in the flat GPU parameter block packed by [`crate::room::RoomView::gpu_params`].
pub const GPU_PARAMS_LEN: usize = 48;
/// Default fixed multigrid V-cycle count for standard GPU grids (`nx < 96`).
pub const GPU_DEFAULT_V_CYCLES: u32 = 6;
/// Fixed multigrid V-cycle count for large GPU grids (`nx >= 96`, e.g. 128×213×128).
pub const GPU_LARGE_V_CYCLES: u32 = 10;
/// 3D 2-stage Chebyshev damped-Jacobi smoother weights matching `simbiguity_fluids::multigrid`.
pub const GPU_OMEGA_3D: [f32; 2] = [0.569_501_3, 1.731_868_4];
/// Coarsest-level damped-Jacobi weight matching `simbiguity_fluids::multigrid`.
pub const GPU_COARSE_OMEGA_3D: f32 = 6.0 / 7.0;

/// Fixed multigrid V-cycle count for horizontal resolution `nx` (`6` for standard
/// grids, `10` for `nx >= 96` so 128×213×128 keeps `max |∇·u| <= 1e-3`).
pub fn gpu_v_cycles_for(nx: usize) -> u32 {
    if nx >= 96 {
        GPU_LARGE_V_CYCLES
    } else {
        GPU_DEFAULT_V_CYCLES
    }
}

/// Unclamped vertical cell count for GPU room resolutions (`0.80 / cell`, e.g.
/// `107` at `nx = 64` and `213` at `nx = 128`, preserving `40` at `nx = 24`).
pub fn room_ny_gpu(nx: usize, cell: f64) -> usize {
    if nx == ROOM_NX {
        ROOM_NY
    } else {
        (simbiguity_math::float::round(0.80 / cell) as usize).max(8)
    }
}

/// Ray-march step count derived from the volume's longest axis:
/// `clamp(round(1.5 * max_dim), 64, 320)`.
pub fn volume_march_steps(dims: [usize; 3]) -> u32 {
    let longest = dims[0].max(dims[1]).max(dims[2]) as f64;
    (simbiguity_math::float::round(1.5 * longest) as u32).clamp(64, 320)
}

/// Default emitter for scene `kind`.
#[inline(never)]
pub(crate) fn room_emitter(kind: RoomKind) -> Emitter {
    let half = ROOM_NX as f64 * ROOM_CELL * 0.5;
    match kind {
        RoomKind::Candle | RoomKind::Draught => Emitter {
            centre: [half, 0.125, half],
            radius: 0.022,
            smoke_rate: 6.0,
            temperature: 220.0,
            velocity: [0.0, 0.25, 0.0],
            jitter: 0.08,
        },
        RoomKind::Kettle => Emitter {
            centre: [half + 0.05, 0.14, half],
            radius: 0.022,
            smoke_rate: 8.0,
            temperature: 100.0,
            velocity: [0.35, 0.45, 0.0],
            jitter: 0.06,
        },
    }
}

/// Solid obstacle box `[lo, hi]` (metres in box-local coordinates) for scene `kind`.
#[inline(never)]
pub fn room_solid_box(kind: RoomKind) -> ([f64; 3], [f64; 3]) {
    let half = ROOM_NX as f64 * ROOM_CELL * 0.5;
    match kind {
        RoomKind::Candle | RoomKind::Draught => (
            [half - 0.018, 0.0, half - 0.018],
            [half + 0.018, 0.1, half + 0.018],
        ),
        RoomKind::Kettle => {
            let c = -0.1 + half;
            ([c - 0.07, 0.0, half - 0.07], [c + 0.07, 0.13, half + 0.07])
        }
    }
}

fn boundary_code(b: Boundary) -> f32 {
    match b {
        Boundary::Wall | Boundary::Sliding(_) => 0.0,
        Boundary::Open => 1.0,
        Boundary::Inflow(_) => 2.0,
        Boundary::Periodic => 3.0,
    }
}

fn inflow_speed(b: Boundary) -> f32 {
    match b {
        Boundary::Inflow(v) => v as f32,
        _ => 0.0,
    }
}

/// Packs a 3D smoke simulation's physics, boundaries, emitter, solid box,
/// multigrid weights, and shading parameters into a fixed [`GPU_PARAMS_LEN`]-float
/// array consumed by `site/js/gpu-smoke3d-sim.js` and `smoke3d.wgsl`.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub fn pack_gpu_params_array(
    dims: [usize; 3],
    cell: f64,
    params: &FluidParams,
    emitter: Option<&Emitter>,
    solid_box: Option<([f64; 3], [f64; 3])>,
    volume_scale: f32,
    light_box_pos: [f64; 3],
    extinction: f32,
    v_cycles: u32,
) -> [f32; GPU_PARAMS_LEN] {
    let (e_c, e_r, e_sr, e_t, e_j, e_on, e_v) = match emitter {
        Some(e) => (
            [e.centre[0] as f32, e.centre[1] as f32, e.centre[2] as f32],
            e.radius as f32,
            e.smoke_rate as f32,
            e.temperature as f32,
            e.jitter as f32,
            1.0,
            [
                e.velocity[0] as f32,
                e.velocity[1] as f32,
                e.velocity[2] as f32,
            ],
        ),
        None => ([0.0; 3], 0.0, 0.0, 0.0, 0.0, 0.0, [0.0; 3]),
    };
    let (s_lo, s_hi, s_on) = match solid_box {
        Some((lo, hi)) => (
            [lo[0] as f32, lo[1] as f32, lo[2] as f32],
            [hi[0] as f32, hi[1] as f32, hi[2] as f32],
            1.0,
        ),
        None => ([0.0; 3], [0.0; 3], 0.0),
    };
    [
        dims[0] as f32,
        dims[1] as f32,
        dims[2] as f32,
        cell as f32,
        params.dt as f32,
        params.gravity as f32,
        params.thermal_expansion as f32,
        params.ambient_temperature as f32,
        params.smoke_weight as f32,
        params.cooling_rate as f32,
        params.smoke_decay as f32,
        params.vorticity as f32,
        boundary_code(params.boundaries.x[0]),
        boundary_code(params.boundaries.x[1]),
        boundary_code(params.boundaries.y[0]),
        boundary_code(params.boundaries.y[1]),
        boundary_code(params.boundaries.z[0]),
        boundary_code(params.boundaries.z[1]),
        inflow_speed(params.boundaries.x[0]),
        inflow_speed(params.boundaries.x[1]),
        e_c[0],
        e_c[1],
        e_c[2],
        e_r,
        e_sr,
        e_t,
        e_j,
        e_on,
        e_v[0],
        e_v[1],
        e_v[2],
        params.seed as f32,
        s_lo[0],
        s_lo[1],
        s_lo[2],
        s_on,
        s_hi[0],
        s_hi[1],
        s_hi[2],
        volume_scale,
        v_cycles as f32,
        GPU_OMEGA_3D[0],
        GPU_OMEGA_3D[1],
        GPU_COARSE_OMEGA_3D,
        light_box_pos[0] as f32,
        light_box_pos[1] as f32,
        light_box_pos[2] as f32,
        extinction,
    ]
}

/// Packs a 3D smoke simulation's parameters into a `Vec<f32>` of length [`GPU_PARAMS_LEN`].
#[allow(clippy::too_many_arguments)]
pub fn pack_gpu_params(
    dims: [usize; 3],
    cell: f64,
    params: &FluidParams,
    emitter: Option<&Emitter>,
    solid_box: Option<([f64; 3], [f64; 3])>,
    volume_scale: f32,
    light_box_pos: [f64; 3],
    extinction: f32,
    v_cycles: u32,
) -> Vec<f32> {
    pack_gpu_params_array(
        dims,
        cell,
        params,
        emitter,
        solid_box,
        volume_scale,
        light_box_pos,
        extinction,
        v_cycles,
    )
    .to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies GPU resolution helpers, solid obstacle bounds, V-cycle tiering,
    /// and packed parameter array/vec equivalence across present and absent options.
    #[test]
    fn gpu_helpers_pack_boundaries_vcycles_and_optional_blocks() {
        assert_eq!(gpu_v_cycles_for(24), GPU_DEFAULT_V_CYCLES);
        assert_eq!(gpu_v_cycles_for(64), GPU_DEFAULT_V_CYCLES);
        assert_eq!(gpu_v_cycles_for(96), GPU_LARGE_V_CYCLES);
        assert_eq!(gpu_v_cycles_for(128), GPU_LARGE_V_CYCLES);
        assert_eq!(room_ny_gpu(ROOM_NX, ROOM_CELL), ROOM_NY);
        assert_eq!(room_ny_gpu(128, 0.48 / 128.0), 213);
        assert_eq!(volume_march_steps([8, 8, 8]), 64);
        assert_eq!(volume_march_steps([128, 213, 128]), 320);

        let (c_lo, c_hi) = room_solid_box(RoomKind::Candle);
        let (k_lo, k_hi) = room_solid_box(RoomKind::Kettle);
        assert!(c_hi[1] > c_lo[1] && k_hi[1] > k_lo[1]);

        let mut fp = FluidParams::air(24, 40, 24, ROOM_CELL, 1.0 / 30.0);
        fp.boundaries.z = [Boundary::Periodic, Boundary::Periodic];
        let arr = pack_gpu_params_array(
            [24, 40, 24],
            ROOM_CELL,
            &fp,
            None,
            None,
            0.5,
            [0.64, 0.9, 0.74],
            90.0,
            GPU_DEFAULT_V_CYCLES,
        );
        let vec = pack_gpu_params(
            [24, 40, 24],
            ROOM_CELL,
            &fp,
            None,
            None,
            0.5,
            [0.64, 0.9, 0.74],
            90.0,
            GPU_DEFAULT_V_CYCLES,
        );
        assert_eq!(vec, arr);
        assert_eq!(arr[16], 3.0);
        assert_eq!(arr[27], 0.0);
        assert_eq!(arr[35], 0.0);
    }
}
