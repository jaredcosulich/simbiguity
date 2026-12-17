#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-math
//!
//! The zero-dependency math layer every simbiguity engine builds on:
//!
//! - [`Vec2`] / [`Vec3`] — positions, velocities, forces.
//! - [`Quat`] — 3D rotations without gimbal lock, with smooth interpolation.
//! - [`Mat4`] — 4×4 transforms for cameras and renderers (column-major, WebGL layout).
//! - [`DenseMatrix`] + [`lu_solve`] — runtime-sized linear systems, solved by
//!   LU decomposition with partial pivoting.
//! - [`float`] — `sqrt`, `sin`, `exp`, … computed in pure Rust so results are
//!   bit-identical on every platform, including WASM.
//! - [`simd`] — deterministic 128-bit SIMD vectors ([`F64x2`], [`F32x4`])
//!   wrapping `core::arch` without FMA so SIMD and scalar results match bit for bit.
//!
//! Everything is `f64`: simulation accuracy matters more than GPU size at
//! this layer, and renderers convert to `f32` at their own boundary.
//!
//! `#![no_std]` with `alloc`; enable the `std` feature for
//! `std::error::Error` impls.
#![no_std]
#![deny(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod cg;
pub mod fft;
pub mod float;
pub mod linsolve;
pub mod mat;
pub mod quat;
pub mod simd;
pub mod sparse;
pub mod stencil;
pub mod vec;

pub use cg::{conjugate_gradient, conjugate_gradient_with_scratch, CgScratch, SolveStats};
pub use fft::{fft2d, fft_in_place, ifft2d, ifft_in_place, Complex, FftError, FftPlan, FftPlanF32};
pub use float::{clamp_f32, clamp_f64};
pub use linsolve::{lu_solve, Lu, SolveError};
pub use mat::{DenseMatrix, Mat4};
pub use quat::Quat;
pub use simd::{F32x4, F64x2};
pub use sparse::{SparseLu, SparseLuScratch, SparseMatrix, SymbolicLu};
pub use stencil::{EdgeMode, Halo};
pub use vec::{Vec2, Vec3};
