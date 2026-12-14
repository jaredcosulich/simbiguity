#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-plot
//!
//! A minimal rendering-side crate for 2D time-series plots.
//! It maps samples from data space to pixel space, computing "nice" axis ticks,
//! downsampling large datasets dynamically to match the screen's column count,
//! and building line-strip meshes for the existing WebGL executor to render.
#![no_std]
#![deny(missing_docs)]
extern crate alloc;

/// Axes: the rectangle that maps data coordinates onto screen pixels.
pub mod axes;
/// Chart: ties axes, series and tick labels together into draw commands.
pub mod chart;
/// JSON text a page reads beside a chart: quoted strings, colours, lists, tick labels.
pub mod json;
/// Line meshes: turns a list of points into a thick triangle strip the GPU can draw.
pub mod line;
mod num_fmt;
/// Series: a fixed-size ring buffer of `(time, value)` samples to plot.
pub mod series;
/// Ticks: picks "nice" round numbers (1, 2, 5 x 10^n) for axis labels.
pub mod ticks;

pub use axes::Axes;
pub use chart::{flip_winding, Chart};
pub use series::Series;
pub use ticks::NiceTicks;
