#!/bin/sh
# Run every #[ignore = "xtask_perf"] heavy benchmark, walk-path, and CPU realism test in xtask.
set -eu
exec cargo test -p xtask -- --ignored --skip reference_has_converged --skip references_converged --skip new_engine_end_to_end_builds_and_tests --skip browser_bench_repeatability --skip remeasure_demo_ratio_measures_live_demo_in_chromium --skip realism_gpu_frame_matches_cpu_model --skip gpu_report_and_floor_gate_populate_temporal_stability --skip ocean_horizon_temporal_stability --skip taa_still_camera_stability "$@"
