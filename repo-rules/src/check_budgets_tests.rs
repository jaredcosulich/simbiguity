#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    const ALL_SITE_BRIDGES: &[&str] = &[
        "simbiguity_circuits_wasm.wasm",
        "simbiguity_circuits_wasm.simd.wasm",
        "simbiguity_circuits_view_wasm.wasm",
        "simbiguity_circuits_view_wasm.simd.wasm",
        "simbiguity_render_wasm.wasm",
        "simbiguity_render_wasm.simd.wasm",
        "simbiguity_physics_wasm.wasm",
        "simbiguity_physics_wasm.simd.wasm",
        "simbiguity_waves_wasm.wasm",
        "simbiguity_waves_wasm.simd.wasm",
        "simbiguity_house_wasm.wasm",
        "simbiguity_house_wasm.simd.wasm",
        "simbiguity_ciphers_wasm.wasm",
        "simbiguity_ciphers_wasm.simd.wasm",
        "simbiguity_audio_wasm.wasm",
        "simbiguity_audio_wasm.simd.wasm",
        "simbiguity_thermal_wasm.wasm",
        "simbiguity_thermal_wasm.simd.wasm",
        "simbiguity_walk_wasm.wasm",
        "simbiguity_walk_wasm.simd.wasm",
        "simbiguity_fluids_wasm.wasm",
        "simbiguity_fluids_wasm.simd.wasm",
        "simbiguity_chemistry_wasm.wasm",
        "simbiguity_chemistry_wasm.simd.wasm",
        "simbiguity_colour_wasm.wasm",
        "simbiguity_colour_wasm.simd.wasm",
        "simbiguity_moisture_wasm.wasm",
        "simbiguity_moisture_wasm.simd.wasm",
        "simbiguity_flocks_wasm.wasm",
        "simbiguity_flocks_wasm.simd.wasm",
        "simbiguity_terrain_wasm.wasm",
        "simbiguity_terrain_wasm.simd.wasm",
        "simbiguity_plants_wasm.wasm",
        "simbiguity_plants_wasm.simd.wasm",
        "simbiguity_snow_wasm.wasm",
        "simbiguity_snow_wasm.simd.wasm",
        "simbiguity_life_wasm.wasm",
        "simbiguity_life_wasm.simd.wasm",
        "simbiguity_bioelectric_wasm.wasm",
        "simbiguity_bioelectric_wasm.simd.wasm",
        "simbiguity_hemodynamics_wasm.wasm",
        "simbiguity_hemodynamics_wasm.simd.wasm",
        "simbiguity_signals_wasm.wasm",
        "simbiguity_signals_wasm.simd.wasm",
        "simbiguity_neurons_wasm.wasm",
        "simbiguity_neurons_wasm.simd.wasm",
        "simbiguity_perception_wasm.wasm",
        "simbiguity_perception_wasm.simd.wasm",
        "simbiguity_rhythms_wasm.wasm",
        "simbiguity_rhythms_wasm.simd.wasm",
        "simbiguity_learn_wasm.wasm",
        "simbiguity_learn_wasm.simd.wasm",
        "simbiguity_turbid_wasm.wasm",
        "simbiguity_turbid_wasm.simd.wasm",
        "simbiguity_wind_wasm.wasm",
        "simbiguity_wind_wasm.simd.wasm",
        "simbiguity_optics_wasm.wasm",
        "simbiguity_optics_wasm.simd.wasm",
        "simbiguity_rivers_wasm.wasm",
        "simbiguity_rivers_wasm.simd.wasm",
        "simbiguity_weather_wasm.wasm",
        "simbiguity_weather_wasm.simd.wasm",
        "simbiguity_sky_wasm.wasm",
        "simbiguity_sky_wasm.simd.wasm",
        "simbiguity_locomotion_wasm.wasm",
        "simbiguity_locomotion_wasm.simd.wasm",
        "simbiguity_lightning_wasm.wasm",
        "simbiguity_lightning_wasm.simd.wasm",
        "simbiguity_aeolian_wasm.wasm",
        "simbiguity_aeolian_wasm.simd.wasm",
        "simbiguity_lava_wasm.wasm",
        "simbiguity_lava_wasm.simd.wasm",
        "simbiguity_morphogenesis_wasm.wasm",
        "simbiguity_morphogenesis_wasm.simd.wasm",
        "simbiguity_stigmergy_wasm.wasm",
        "simbiguity_stigmergy_wasm.simd.wasm",
        "simbiguity_wildfire_wasm.wasm",
        "simbiguity_wildfire_wasm.simd.wasm",
        "simbiguity_epidemics_wasm.wasm",
        "simbiguity_epidemics_wasm.simd.wasm",
        "simbiguity_quakes_wasm.wasm",
        "simbiguity_quakes_wasm.simd.wasm",
        "simbiguity_glaciers_wasm.wasm",
        "simbiguity_glaciers_wasm.simd.wasm",
        "simbiguity_aurora_wasm.wasm",
        "simbiguity_aurora_wasm.simd.wasm",
        "simbiguity_avalanche_wasm.wasm",
        "simbiguity_avalanche_wasm.simd.wasm",
        "simbiguity_surf_wasm.wasm",
        "simbiguity_surf_wasm.simd.wasm",
    ];

    use crate::repo_root;

    fn check_budgets_script() -> PathBuf {
        repo_root().join("scripts/check-budgets.sh")
    }

    struct BudgetFixture {
        dir: PathBuf,
        budget_path: PathBuf,
        build_script_path: Option<PathBuf>,
    }

    impl BudgetFixture {
        fn new(
            tag: &str,
            bridges_crates: Option<&[&str]>,
            budget_content: &str,
            artifacts: &[(&str, usize)],
        ) -> Self {
            let dir =
                std::env::temp_dir().join(format!("check-budgets-{}-{}", std::process::id(), tag));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();

            let budget_path = dir.join("pkg-budget.txt");
            fs::write(&budget_path, budget_content).unwrap();

            for (name, size) in artifacts {
                fs::write(dir.join(name), vec![b'a'; *size]).unwrap();
            }

            let build_script_path = bridges_crates.map(|crates| {
                let path = dir.join("build-site.sh");
                let content = format!("#!/usr/bin/env sh\nbridges=\"{}\"\n", crates.join(" "));
                fs::write(&path, content).unwrap();
                path
            });

            Self {
                dir,
                budget_path,
                build_script_path,
            }
        }

        fn run(&self) -> Output {
            run_check_budgets(
                &self.budget_path,
                &self.dir,
                self.build_script_path.as_deref(),
            )
        }
    }

    impl Drop for BudgetFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn run_check_budgets_with_env(
        cwd: Option<&Path>,
        path_prefix: Option<&Path>,
        budget_path: &Path,
        pkg_dir: &Path,
        build_script: Option<&Path>,
    ) -> Output {
        let mut cmd = Command::new("sh");
        cmd.arg(check_budgets_script())
            .arg(budget_path)
            .arg(pkg_dir);
        if let Some(script) = build_script {
            cmd.arg(script);
        }
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        if let Some(prefix) = path_prefix {
            let existing = std::env::var_os("PATH").unwrap_or_default();
            let mut paths = vec![prefix.to_path_buf()];
            paths.extend(std::env::split_paths(&existing));
            if let Ok(joined) = std::env::join_paths(paths) {
                cmd.env("PATH", joined);
            }
        }
        cmd.output().unwrap()
    }

    fn run_check_budgets(
        budget_path: &Path,
        pkg_dir: &Path,
        build_script: Option<&Path>,
    ) -> Output {
        run_check_budgets_with_env(None, None, budget_path, pkg_dir, build_script)
    }

    #[cfg(unix)]
    fn write_cargo_stub(dir: &Path, fail_on_check_bench: bool) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;

        let bin_dir = dir.join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let log_path = dir.join("cargo.log");
        let cargo_path = bin_dir.join("cargo");
        let fail_block = if fail_on_check_bench {
            "  *\"check-bench\"*) exit 1 ;;\n"
        } else {
            ""
        };
        let script = format!(
            "#!/usr/bin/env sh\n\
             set -eu\n\
             printf '%s\\n' \"$*\" >> \"{}\"\n\
             case \"$*\" in\n\
             {fail_block}\
               *\"--out \"*)\n\
                 out_path=\"$*\"\n\
                 out_path=\"${{out_path#*--out }}\"\n\
                 out_path=\"${{out_path%% *}}\"\n\
                 mkdir -p \"$(dirname \"$out_path\")\"\n\
                 printf '[]\\n' > \"$out_path\"\n\
                 ;;\n\
             esac\n",
            log_path.display()
        );
        fs::write(&cargo_path, script).unwrap();
        let mut perms = fs::metadata(&cargo_path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&cargo_path, perms).unwrap();
        (bin_dir, log_path)
    }

    fn all_bridges_budget_content(limit: usize) -> String {
        let mut out = String::from("# Leading comment\n\n");
        for name in ALL_SITE_BRIDGES {
            out.push_str(&format!(
                "# reason: test fixture for {name}\n{name} {limit}\n\n"
            ));
        }
        out
    }

    fn combined_output(output: &Output) -> String {
        format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    }

    /// Ensures `scripts/check-budgets.sh` remains valid POSIX sh syntax so it
    /// runs reliably under dash and any POSIX shell.
    #[test]
    fn test_check_budgets_script_is_valid_posix_sh() {
        let output = Command::new("sh")
            .arg("-n")
            .arg(check_budgets_script())
            .output()
            .expect("sh -n should execute");
        assert!(
            output.status.success(),
            "scripts/check-budgets.sh failed sh -n: {}",
            combined_output(&output)
        );
    }

    /// Verifies `scripts/check-budgets.sh` passes when all 12 bridges built by
    /// the real `scripts/build-site.sh` have budgets, comments/blank lines are
    /// ignored, and every artifact fits within its limit.
    #[test]
    fn test_check_budgets_passes_for_all_build_site_bridges_with_comments() {
        let artifacts: Vec<(&str, usize)> = ALL_SITE_BRIDGES.iter().map(|n| (*n, 20)).collect();
        let fixture = BudgetFixture::new(
            "all-pass",
            None,
            &all_bridges_budget_content(40),
            &artifacts,
        );

        let output = fixture.run();
        assert!(
            output.status.success(),
            "should succeed when all 12 bridges are under budget: {}",
            combined_output(&output)
        );
    }

    /// Verifies exceeding the budget on any of the three newly-enforced bridges
    /// (`thermal`, `chemistry`, `colour`) fails the check against the real
    /// `scripts/build-site.sh`.
    #[test]
    fn test_check_budgets_fails_when_newly_covered_bridges_exceed_budget() {
        for target in [
            "simbiguity_ciphers_wasm.wasm",
            "simbiguity_thermal_wasm.wasm",
            "simbiguity_chemistry_wasm.wasm",
            "simbiguity_colour_wasm.wasm",
        ] {
            let artifacts: Vec<(&str, usize)> = ALL_SITE_BRIDGES
                .iter()
                .map(|n| (*n, if *n == target { 41 } else { 20 }))
                .collect();
            let fixture = BudgetFixture::new(
                &format!("over-{target}"),
                None,
                &all_bridges_budget_content(40),
                &artifacts,
            );

            let output = fixture.run();
            assert!(
                !output.status.success(),
                "should fail when {target} exceeds budget"
            );
            let msg = combined_output(&output);
            assert!(
                msg.contains(target) && msg.contains("exceeds budget"),
                "error output should name {target} and exceed message, got: {msg}"
            );
        }
    }

    /// Verifies `scripts/check-budgets.sh` enforces any entry present in the
    /// budget file rather than relying on a hardcoded bridge list.
    #[test]
    fn test_check_budgets_enforces_arbitrary_budget_entry() {
        let fixture = BudgetFixture::new(
            "arbitrary-over",
            Some(&["simbiguity-future-wasm"]),
            "# reason: future bridge\nsimbiguity_future_wasm.wasm 10\n",
            &[("simbiguity_future_wasm.wasm", 11)],
        );

        let output = fixture.run();
        assert!(
            !output.status.success(),
            "should fail when an arbitrary budgeted bridge exceeds its limit"
        );
        let msg = combined_output(&output);
        assert!(
            msg.contains("simbiguity_future_wasm.wasm") && msg.contains("exceeds budget"),
            "expected arbitrary bridge error, got: {msg}"
        );
    }

    /// Verifies `scripts/check-budgets.sh` fails if a bridge listed in
    /// `build-site.sh` has no corresponding entry in `pkg-budget.txt`.
    #[test]
    fn test_check_budgets_fails_when_built_bridge_lacks_budget_entry() {
        let fixture = BudgetFixture::new(
            "missing-bridge-entry",
            Some(&["simbiguity-alpha-wasm", "simbiguity-beta-wasm"]),
            "# reason: alpha only\nsimbiguity_alpha_wasm.wasm 20\n",
            &[
                ("simbiguity_alpha_wasm.wasm", 10),
                ("simbiguity_beta_wasm.wasm", 10),
            ],
        );

        let output = fixture.run();
        assert!(
            !output.status.success(),
            "should fail when a built bridge lacks a budget entry"
        );
        let msg = combined_output(&output);
        assert!(
            msg.contains("Missing budget entry") && msg.contains("simbiguity_beta_wasm.wasm"),
            "expected missing budget entry message for beta bridge, got: {msg}"
        );
    }

    /// Verifies `scripts/check-budgets.sh` fails when a budgeted WASM artifact
    /// is missing from the output directory.
    #[test]
    fn test_check_budgets_fails_when_wasm_artifact_is_missing() {
        let fixture = BudgetFixture::new(
            "missing-artifact",
            Some(&["simbiguity-alpha-wasm"]),
            "# reason: alpha\nsimbiguity_alpha_wasm.wasm 20\n",
            &[],
        );

        let output = fixture.run();
        assert!(
            !output.status.success(),
            "should fail when budgeted WASM artifact is missing"
        );
        let msg = combined_output(&output);
        assert!(
            msg.contains("Missing WASM artifact") && msg.contains("simbiguity_alpha_wasm.wasm"),
            "expected missing artifact message, got: {msg}"
        );
    }

    /// Verifies `scripts/check-budgets.sh` rejects missing files, malformed
    /// lines, non-numeric budgets, and comment-only budget files.
    #[test]
    fn test_check_budgets_fails_on_invalid_inputs() {
        let valid_fixture = BudgetFixture::new(
            "invalid-inputs",
            Some(&["simbiguity-alpha-wasm"]),
            "# reason: alpha\nsimbiguity_alpha_wasm.wasm 20\n",
            &[("simbiguity_alpha_wasm.wasm", 10)],
        );

        let missing_budget = run_check_budgets(
            &valid_fixture.dir.join("missing.txt"),
            &valid_fixture.dir,
            valid_fixture.build_script_path.as_deref(),
        );
        assert!(
            !missing_budget.status.success(),
            "should fail when budget file is missing"
        );

        let missing_build = run_check_budgets(
            &valid_fixture.budget_path,
            &valid_fixture.dir,
            Some(&valid_fixture.dir.join("missing-build-site.sh")),
        );
        assert!(
            !missing_build.status.success(),
            "should fail when build-site.sh is missing"
        );

        let malformed = BudgetFixture::new(
            "malformed-line",
            Some(&["simbiguity-alpha-wasm"]),
            "simbiguity_alpha_wasm.wasm 20 extra\n",
            &[("simbiguity_alpha_wasm.wasm", 10)],
        );
        let malformed_out = malformed.run();
        assert!(
            !malformed_out.status.success()
                && combined_output(&malformed_out).contains("Malformed"),
            "should fail on malformed line, got: {}",
            combined_output(&malformed_out)
        );

        let non_numeric = BudgetFixture::new(
            "non-numeric",
            Some(&["simbiguity-alpha-wasm"]),
            "simbiguity_alpha_wasm.wasm 20KB\n",
            &[("simbiguity_alpha_wasm.wasm", 10)],
        );
        let non_numeric_out = non_numeric.run();
        assert!(
            !non_numeric_out.status.success()
                && combined_output(&non_numeric_out).contains("Non-numeric"),
            "should fail on non-numeric budget, got: {}",
            combined_output(&non_numeric_out)
        );

        let comment_only = BudgetFixture::new(
            "comment-only",
            Some(&["simbiguity-alpha-wasm"]),
            "# only comments\n\n",
            &[("simbiguity_alpha_wasm.wasm", 10)],
        );
        let comment_only_out = comment_only.run();
        assert!(
            !comment_only_out.status.success(),
            "should fail on comment-only budget file"
        );

        let no_bridges_script = valid_fixture.dir.join("no-bridges.sh");
        fs::write(&no_bridges_script, "#!/usr/bin/env sh\necho hi\n").unwrap();
        let no_bridges_out = run_check_budgets(
            &valid_fixture.budget_path,
            &valid_fixture.dir,
            Some(&no_bridges_script),
        );
        assert!(
            !no_bridges_out.status.success()
                && combined_output(&no_bridges_out).contains("Could not find bridges list"),
            "should fail when build script lacks bridges list, got: {}",
            combined_output(&no_bridges_out)
        );
    }

    /// Verifies `check_bench_budgets` writes benchmark timings to the gitignored
    /// `site/status/bench.json` path and passes that same path to `check-bench`,
    /// never writing the removed tracked `site/bench.json`.
    #[cfg(unix)]
    #[test]
    fn test_check_budgets_writes_bench_timings_to_status_bench_json() {
        let fixture = BudgetFixture::new(
            "bench-output-path",
            Some(&["simbiguity-alpha-wasm"]),
            "# reason: alpha\nsimbiguity_alpha_wasm.wasm 20\n",
            &[("simbiguity_alpha_wasm.wasm", 10)],
        );
        fs::create_dir_all(fixture.dir.join("site")).unwrap();
        fs::write(
            fixture.dir.join("site/bench-budget.txt"),
            "ladder_1000_dc 60000\n",
        )
        .unwrap();
        let (bin_dir, log_path) = write_cargo_stub(&fixture.dir, false);

        let output = run_check_budgets_with_env(
            Some(&fixture.dir),
            Some(&bin_dir),
            &fixture.budget_path,
            &fixture.dir,
            fixture.build_script_path.as_deref(),
        );
        assert!(
            output.status.success(),
            "check-budgets.sh should succeed with stub cargo: {}",
            combined_output(&output)
        );

        let log = fs::read_to_string(&log_path).expect("stub cargo should have recorded calls");
        let lines: Vec<&str> = log.lines().collect();
        assert_eq!(
            lines,
            vec![
                "run -q --release -p xtask -- bench --out site/status/bench.json",
                "run -q --release -p xtask -- check-bench site/bench-budget.txt site/status/bench.json",
            ],
            "bench invocations must target site/status/bench.json"
        );
        assert!(
            fixture.dir.join("site/status/bench.json").exists(),
            "benchmark output should be written to site/status/bench.json"
        );
        assert!(
            !fixture.dir.join("site/bench.json").exists(),
            "scripts/check-budgets.sh must not recreate site/bench.json"
        );
    }

    /// Verifies `check_bench_budgets` skips invoking `cargo` and writes no
    /// benchmark JSON files when `site/bench-budget.txt` is absent.
    #[cfg(unix)]
    #[test]
    fn test_check_budgets_skips_bench_when_budget_file_absent() {
        let fixture = BudgetFixture::new(
            "bench-absent",
            Some(&["simbiguity-alpha-wasm"]),
            "# reason: alpha\nsimbiguity_alpha_wasm.wasm 20\n",
            &[("simbiguity_alpha_wasm.wasm", 10)],
        );
        let (bin_dir, log_path) = write_cargo_stub(&fixture.dir, false);

        let output = run_check_budgets_with_env(
            Some(&fixture.dir),
            Some(&bin_dir),
            &fixture.budget_path,
            &fixture.dir,
            fixture.build_script_path.as_deref(),
        );
        assert!(
            output.status.success(),
            "check-budgets.sh should succeed when site/bench-budget.txt is absent: {}",
            combined_output(&output)
        );
        assert!(
            !log_path.exists(),
            "cargo should not be invoked when site/bench-budget.txt is absent"
        );
        assert!(!fixture.dir.join("site/bench.json").exists());
        assert!(!fixture.dir.join("site/status/bench.json").exists());
    }

    /// Verifies `check_bench_budgets` fails the script when `xtask check-bench`
    /// returns a non-zero exit status and still never creates `site/bench.json`.
    #[cfg(unix)]
    #[test]
    fn test_check_budgets_propagates_bench_check_failure() {
        let fixture = BudgetFixture::new(
            "bench-failure",
            Some(&["simbiguity-alpha-wasm"]),
            "# reason: alpha\nsimbiguity_alpha_wasm.wasm 20\n",
            &[("simbiguity_alpha_wasm.wasm", 10)],
        );
        fs::create_dir_all(fixture.dir.join("site")).unwrap();
        fs::write(
            fixture.dir.join("site/bench-budget.txt"),
            "ladder_1000_dc 60000\n",
        )
        .unwrap();
        let (bin_dir, _log_path) = write_cargo_stub(&fixture.dir, true);

        let output = run_check_budgets_with_env(
            Some(&fixture.dir),
            Some(&bin_dir),
            &fixture.budget_path,
            &fixture.dir,
            fixture.build_script_path.as_deref(),
        );
        assert!(
            !output.status.success(),
            "check-budgets.sh should fail when check-bench fails"
        );
        assert!(
            !fixture.dir.join("site/bench.json").exists(),
            "failed bench check must not create site/bench.json"
        );
    }

    /// Verifies `scripts/check-budgets.sh` requires a `.simd.wasm` budget entry
    /// for every bridge whenever the build script produces `.simd.wasm` outputs.
    #[test]
    fn test_check_budgets_requires_simd_budget_entry_when_build_script_emits_simd() {
        let dir =
            std::env::temp_dir().join(format!("check-budgets-{}-missing-simd", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let budget_path = dir.join("pkg-budget.txt");
        fs::write(
            &budget_path,
            "# reason: scalar only\nsimbiguity_alpha_wasm.wasm 20\n",
        )
        .unwrap();
        fs::write(dir.join("simbiguity_alpha_wasm.wasm"), vec![b'a'; 10]).unwrap();
        fs::write(dir.join("simbiguity_alpha_wasm.simd.wasm"), vec![b'a'; 10]).unwrap();
        let build_script = dir.join("build-site.sh");
        fs::write(
            &build_script,
            "#!/usr/bin/env sh\nbridges=\"simbiguity-alpha-wasm\"\nsimd_file=\"${stem}.simd.wasm\"\n",
        )
        .unwrap();

        let output = run_check_budgets(&budget_path, &dir, Some(&build_script));
        let _ = fs::remove_dir_all(&dir);
        assert!(
            !output.status.success(),
            "should fail when .simd.wasm budget entry is missing"
        );
        let msg = combined_output(&output);
        assert!(
            msg.contains("Missing budget entry") && msg.contains("simbiguity_alpha_wasm.simd.wasm"),
            "expected missing SIMD budget error, got: {msg}"
        );
    }

    /// Verifies `check_realism_floors` invokes `xtask check-realism` with
    /// `site/realism-floor.txt` when the floor file is present and propagates
    /// failures.
    #[cfg(unix)]
    #[test]
    fn test_check_budgets_invokes_check_realism_when_floor_file_present() {
        let fixture = BudgetFixture::new(
            "realism-floor-present",
            Some(&["simbiguity-alpha-wasm"]),
            "# reason: alpha\nsimbiguity_alpha_wasm.wasm 20\n",
            &[("simbiguity_alpha_wasm.wasm", 10)],
        );
        fs::create_dir_all(fixture.dir.join("site")).unwrap();
        fs::write(
            fixture.dir.join("site/realism-floor.txt"),
            "walk flip 0.15\n",
        )
        .unwrap();
        let (bin_dir, log_path) = write_cargo_stub(&fixture.dir, false);

        let output = run_check_budgets_with_env(
            Some(&fixture.dir),
            Some(&bin_dir),
            &fixture.budget_path,
            &fixture.dir,
            fixture.build_script_path.as_deref(),
        );
        assert!(
            output.status.success(),
            "check-budgets.sh should succeed with stub cargo: {}",
            combined_output(&output)
        );
        let log = fs::read_to_string(&log_path).expect("stub cargo should record check-realism");
        assert_eq!(
            log.lines().collect::<Vec<_>>(),
            vec!["run -q --release -p xtask -- check-realism site/realism-floor.txt"]
        );

        // Failing check-realism must fail check-budgets.sh.
        use std::os::unix::fs::PermissionsExt;
        let cargo_path = bin_dir.join("cargo");
        fs::write(
            &cargo_path,
            "#!/usr/bin/env sh\ncase \"$*\" in *\"check-realism\"*) exit 1 ;; esac\n",
        )
        .unwrap();
        let mut perms = fs::metadata(&cargo_path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&cargo_path, perms).unwrap();

        let fail_output = run_check_budgets_with_env(
            Some(&fixture.dir),
            Some(&bin_dir),
            &fixture.budget_path,
            &fixture.dir,
            fixture.build_script_path.as_deref(),
        );
        assert!(
            !fail_output.status.success(),
            "check-budgets.sh should fail when check-realism exits non-zero"
        );
    }

    /// Verifies `scripts/check-budgets.sh` accepts a per-bundle `pkg-budget/`
    /// directory, passes when within budget, refuses over-budget artifacts,
    /// refuses empty directories, and cleans up its temporary merged budget file.
    #[test]
    fn test_check_budgets_supports_per_bundle_directory_and_cleans_tmp() {
        let dir = std::env::temp_dir().join(format!(
            "check-budgets-{}-per-bundle-dir",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let budget_dir = dir.join("pkg-budget");
        let tmp_dir = dir.join("tmp");
        fs::create_dir_all(&budget_dir).unwrap();
        fs::create_dir_all(&tmp_dir).unwrap();

        fs::write(
            budget_dir.join("simbiguity_alpha_wasm.txt"),
            "# reason: alpha\nsimbiguity_alpha_wasm.wasm 50000\n",
        )
        .unwrap();
        fs::write(
            budget_dir.join("simbiguity_beta_wasm.txt"),
            "# reason: beta\nsimbiguity_beta_wasm.wasm 60000\n",
        )
        .unwrap();
        fs::write(dir.join("simbiguity_alpha_wasm.wasm"), vec![0u8; 49_000]).unwrap();
        fs::write(dir.join("simbiguity_beta_wasm.wasm"), vec![0u8; 59_000]).unwrap();

        let build_script = dir.join("build-site.sh");
        fs::write(
            &build_script,
            "#!/usr/bin/env sh\nbridges=\"simbiguity-alpha-wasm simbiguity-beta-wasm\"\n",
        )
        .unwrap();

        // Passing run over directory leaves zero temp files in TMPDIR.
        let out = std::process::Command::new("sh")
            .env("TMPDIR", &tmp_dir)
            .arg(repo_root().join("scripts/check-budgets.sh"))
            .arg(&budget_dir)
            .arg(&dir)
            .arg(&build_script)
            .output()
            .expect("run check-budgets.sh");
        assert!(
            out.status.success(),
            "directory budget check should pass: {}",
            combined_output(&out)
        );
        assert_eq!(
            fs::read_dir(&tmp_dir).unwrap().count(),
            0,
            "check-budgets.sh must clean up temporary merged budget file"
        );

        // Over-budget artifact fails and still cleans up TMPDIR.
        fs::write(dir.join("simbiguity_beta_wasm.wasm"), vec![0u8; 60_001]).unwrap();
        let fail_out = std::process::Command::new("sh")
            .env("TMPDIR", &tmp_dir)
            .arg(repo_root().join("scripts/check-budgets.sh"))
            .arg(&budget_dir)
            .arg(&dir)
            .arg(&build_script)
            .output()
            .expect("run check-budgets.sh over budget");
        assert!(!fail_out.status.success());
        assert!(combined_output(&fail_out).contains("exceeds budget"));
        assert_eq!(
            fs::read_dir(&tmp_dir).unwrap().count(),
            0,
            "failed check-budgets.sh must still clean up temporary merged budget file"
        );

        // Empty budget directory fails cleanly.
        let empty_budget_dir = dir.join("empty-budget");
        fs::create_dir_all(&empty_budget_dir).unwrap();
        let empty_out = std::process::Command::new("sh")
            .env("TMPDIR", &tmp_dir)
            .arg(repo_root().join("scripts/check-budgets.sh"))
            .arg(&empty_budget_dir)
            .arg(&dir)
            .arg(&build_script)
            .output()
            .expect("run check-budgets.sh on empty dir");
        assert!(!empty_out.status.success());
        assert!(combined_output(&empty_out).contains("No budget files found"));

        let _ = fs::remove_dir_all(&dir);
    }
}
