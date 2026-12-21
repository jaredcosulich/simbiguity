#!/bin/sh
# Run every #[ignore = "xtask_browser"] live headless-Chromium test in xtask serially.
set -eu
exec cargo test -p xtask -- --ignored --test-threads=1 browser_bench_repeatability remeasure_demo_ratio_measures_live_demo_in_chromium realism_gpu_frame_matches_cpu_model gpu_report_and_floor_gate_populate_temporal_stability ocean_horizon_temporal_stability taa_still_camera_stability "$@"
