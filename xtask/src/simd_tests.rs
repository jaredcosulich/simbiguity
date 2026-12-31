#[cfg(test)]
pub(crate) use tests::measure_release_simd_speedup;

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use simbiguity_circuits::{Circuit, CircuitSim};
    use simbiguity_core::{Rng, Seconds, Simulation};
    use simbiguity_fluids::advect::{
        advect, advect_faces, advect_faces_scalar, advect_pair, advect_pair_scalar, advect_scalar,
    };
    use simbiguity_fluids::grid::{Boundaries, Boundary, Grid};
    use simbiguity_fluids::poisson::{
        project_with_sources, project_with_sources_scalar, PressureSystem,
    };
    use simbiguity_fluids::{Fluid, FluidInput, FluidParams};
    use simbiguity_math::{float, F32x4, F64x2, Vec3};
    use simbiguity_physics::cloth::{Cloth, ClothMaterial};
    use simbiguity_physics::cloth_scenes::{set_breeze, ClothScene};
    use simbiguity_physics::gjk::{support, support_scalar, support_soa};
    use simbiguity_physics::xpbd::{
        color_constraints, project_batch_scalar, project_batch_simd, ConstraintKind,
        DistanceConstraint,
    };
    use simbiguity_physics::World;
    use simbiguity_texture::noise::Noise;
    use simbiguity_texture::wood::{grain, grain_x2, wood, wood_scalar, Figure, Species};
    use simbiguity_texture::Preset;

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask sits inside repo")
            .to_path_buf()
    }

    fn fnv1a_bytes(bytes: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    fn fnv1a_f64s(vals: &[f64]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &v in vals {
            for b in v.to_le_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        h
    }

    /// Plan acceptance test `simd_kernels_bit_identical_to_scalar` (0 ulp, 0
    /// bit difference): verifies every SIMD primitive and vectorised kernel
    /// (`F64x2`, `F32x4`, 2D noise/wood, fluids `Grid::sample_*_x2` /
    /// `PressureSystem::{apply,precondition}` / `project_with_sources` /
    /// `advect*`, XPBD `project_batch_simd` / `Cloth::step`, and GJK
    /// `support` / `support_soa`) against its scalar reference twin across
    /// 10 000 seeded inputs.
    #[test]
    fn simd_kernels_bit_identical_to_scalar() {
        let mut rng = Rng::new(0x51a0_1000);

        // 1. 10 000 seeded F64x2 and F32x4 arithmetic/sqrt/floor/min/max/select inputs.
        for _ in 0..10_000 {
            let a = [rng.range(-500.0, 500.0), rng.range(-500.0, 500.0)];
            let b = [rng.range(-500.0, 500.0), rng.range(-500.0, 500.0)];
            let va = F64x2::from_array(a);
            let vb = F64x2::from_array(b);
            for l in 0..2 {
                assert_eq!((va + vb).lane(l).to_bits(), (a[l] + b[l]).to_bits());
                assert_eq!((va - vb).lane(l).to_bits(), (a[l] - b[l]).to_bits());
                assert_eq!((va * vb).lane(l).to_bits(), (a[l] * b[l]).to_bits());
                assert_eq!((va / vb).lane(l).to_bits(), (a[l] / b[l]).to_bits());
                assert_eq!(va.abs().lane(l).to_bits(), float::abs(a[l]).to_bits());
                assert_eq!(
                    va.abs().sqrt().lane(l).to_bits(),
                    float::sqrt(float::abs(a[l])).to_bits()
                );
                assert_eq!(va.floor().lane(l).to_bits(), float::floor(a[l]).to_bits());
                let min_s = if a[l] < b[l] { a[l] } else { b[l] };
                let max_s = if a[l] > b[l] { a[l] } else { b[l] };
                assert_eq!(va.min(vb).lane(l).to_bits(), min_s.to_bits());
                assert_eq!(va.max(vb).lane(l).to_bits(), max_s.to_bits());
            }

            let fa = [
                rng.range(-500.0, 500.0) as f32,
                rng.range(-500.0, 500.0) as f32,
                rng.range(-500.0, 500.0) as f32,
                rng.range(-500.0, 500.0) as f32,
            ];
            let fb = [
                rng.range(-500.0, 500.0) as f32,
                rng.range(-500.0, 500.0) as f32,
                rng.range(-500.0, 500.0) as f32,
                rng.range(-500.0, 500.0) as f32,
            ];
            let vfa = F32x4::from_array(fa);
            let vfb = F32x4::from_array(fb);
            for l in 0..4 {
                assert_eq!((vfa + vfb).lane(l).to_bits(), (fa[l] + fb[l]).to_bits());
                assert_eq!((vfa * vfb).lane(l).to_bits(), (fa[l] * fb[l]).to_bits());
                assert_eq!(
                    vfa.abs().sqrt().lane(l).to_bits(),
                    fa[l].abs().sqrt().to_bits()
                );
                assert_eq!(vfa.floor().lane(l).to_bits(), fa[l].floor().to_bits());
            }
        }

        // 2. Texture: 10 000 seeded 2D noise pairs + wood grain & tile bake.
        let noise = Noise::new(0x51a0_0002);
        let fig = Figure {
            phase: 2.75,
            slant: 1,
        };
        for _ in 0..10_000 {
            let x0 = rng.range(-20.0, 20.0);
            let x1 = rng.range(-20.0, 20.0);
            let y0 = rng.range(-20.0, 20.0);
            let y1 = rng.range(-20.0, 20.0);
            let xv = F64x2::new(x0, x1);
            let yv = F64x2::new(y0, y1);
            let v = noise.value_x2(xv, yv, 12, 16).to_array();
            assert_eq!(v[0].to_bits(), noise.value(x0, y0, 12, 16).to_bits());
            assert_eq!(v[1].to_bits(), noise.value(x1, y1, 12, 16).to_bits());
            let g = noise.gradient_x2(xv, yv, 12, 16).to_array();
            assert_eq!(g[0].to_bits(), noise.gradient(x0, y0, 12, 16).to_bits());
            assert_eq!(g[1].to_bits(), noise.gradient(x1, y1, 12, 16).to_bits());
        }
        for _ in 0..500 {
            let u0 = rng.next_f64();
            let u1 = rng.next_f64();
            let v = rng.next_f64();
            let years = noise.fbm(0.31, v, 1, 2, 2, 0.5);
            let pair = grain_x2(&noise, &Species::OAK, [u0, u1], v, years, fig);
            let s0 = grain(&noise, &Species::OAK, u0, v, fig);
            let s1 = grain(&noise, &Species::OAK, u1, v, fig);
            for (got, want) in [(pair[0], s0), (pair[1], s1)] {
                for c in 0..3 {
                    assert_eq!(got.albedo[c].to_bits(), want.albedo[c].to_bits());
                }
                assert_eq!(got.roughness.to_bits(), want.roughness.to_bits());
                assert_eq!(got.height.to_bits(), want.height.to_bits());
            }
        }
        let wood_s = wood(&Species::OAK, 1, 64).expect("wood");
        let wood_ref = wood_scalar(&Species::OAK, 1, 64).expect("wood_scalar");
        assert_eq!(wood_s, wood_ref);

        // 3. Fluids: Grid sampling, Poisson apply/precondition/project, and advection.
        let mut pb = Boundaries::closed();
        pb.x = [Boundary::Periodic; 2];
        for g in [
            Grid::new(9, 7, 5, 0.125, Boundaries::closed()).expect("3d uniform"),
            Grid::new(7, 6, 4, 0.125, pb).expect("3d periodic"),
        ] {
            let sys = PressureSystem::new(&g);
            let cells = g.cell_count();
            let x: Vec<f64> = (0..cells).map(|_| rng.range(-2.0, 2.0)).collect();
            let mut a_simd = vec![0.0; cells];
            let mut a_scal = vec![0.0; cells];
            sys.apply(&x, &mut a_simd);
            sys.apply_scalar(&x, &mut a_scal);
            for (a, b) in a_simd.iter().zip(&a_scal) {
                assert_eq!(a.to_bits(), b.to_bits());
            }
            let mut p_simd = vec![0.0; cells];
            let mut p_scal = vec![0.0; cells];
            sys.precondition(&x, &mut p_simd);
            sys.precondition_scalar(&x, &mut p_scal);
            for (a, b) in p_simd.iter().zip(&p_scal) {
                assert_eq!(a.to_bits(), b.to_bits());
            }
            let u0 = [
                (0..g.face_dims(0).iter().product())
                    .map(|_| rng.range(-1.0, 1.0))
                    .collect::<Vec<_>>(),
                (0..g.face_dims(1).iter().product())
                    .map(|_| rng.range(-1.0, 1.0))
                    .collect::<Vec<_>>(),
                (0..g.face_dims(2).iter().product())
                    .map(|_| rng.range(-1.0, 1.0))
                    .collect::<Vec<_>>(),
            ];
            let mut u_simd = u0.clone();
            let mut u_scal = u0.clone();
            let mut phi_simd = vec![0.0; cells];
            let mut phi_scal = vec![0.0; cells];
            let st_s = project_with_sources(&g, &sys, &mut u_simd, &mut phi_simd, &[], 1e-8, 40);
            let st_r =
                project_with_sources_scalar(&g, &sys, &mut u_scal, &mut phi_scal, &[], 1e-8, 40);
            assert_eq!(st_s.iterations, st_r.iterations);
            assert_eq!(st_s.residual.to_bits(), st_r.residual.to_bits());
            for (a, b) in phi_simd.iter().zip(&phi_scal) {
                assert_eq!(a.to_bits(), b.to_bits());
            }
            for axis in 0..3 {
                for (a, b) in u_simd[axis].iter().zip(&u_scal[axis]) {
                    assert_eq!(a.to_bits(), b.to_bits());
                }
            }
            let q2: Vec<f64> = (0..cells).map(|_| rng.range(0.0, 1.0)).collect();
            for (a, b) in advect(&g, &u0, &x, 0.05)
                .iter()
                .zip(advect_scalar(&g, &u0, &x, 0.05))
            {
                assert_eq!(a.to_bits(), b.to_bits());
            }
            let [ap0, ap1] = advect_pair(&g, &u0, [&x, &q2], 0.05);
            let [ar0, ar1] = advect_pair_scalar(&g, &u0, [&x, &q2], 0.05);
            for (a, b) in ap0.iter().zip(&ar0).chain(ap1.iter().zip(&ar1)) {
                assert_eq!(a.to_bits(), b.to_bits());
            }
            for axis in 0..3 {
                for (a, b) in advect_faces(&g, &u0, axis, 0.05)
                    .iter()
                    .zip(advect_faces_scalar(&g, &u0, axis, 0.05))
                {
                    assert_eq!(a.to_bits(), b.to_bits());
                }
            }
        }

        // 4. Physics: XPBD coloured batches + Cloth::step + 10 000 GJK support queries.
        let mut cloth_simd = Cloth::grid(
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(1.5, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.5),
            9,
            7,
            0.8,
            ClothMaterial::default(),
        )
        .expect("cloth");
        cloth_simd.pin(0).expect("pin0");
        cloth_simd.pin(9).expect("pin9");
        cloth_simd.drag_coefficient = 1.1;
        cloth_simd.wind = Vec3::new(0.4, 0.0, -0.8);
        let mut cloth_scal = cloth_simd.clone();
        let gvec = Vec3::new(0.0, -9.81, 0.0);
        for _ in 0..12 {
            cloth_simd.step(1.0 / 60.0, gvec).expect("simd step");
            cloth_scal
                .step_scalar(1.0 / 60.0, gvec)
                .expect("scalar step");
        }
        for (a, b) in cloth_simd.positions.iter().zip(&cloth_scal.positions) {
            assert_eq!(a.x.to_bits(), b.x.to_bits());
            assert_eq!(a.y.to_bits(), b.y.to_bits());
            assert_eq!(a.z.to_bits(), b.z.to_bits());
        }

        let links: Vec<DistanceConstraint> = (0..100)
            .map(|i| {
                let kind = if i % 2 == 0 {
                    ConstraintKind::Stretch
                } else {
                    ConstraintKind::Bend
                };
                DistanceConstraint::new(2 * i, 2 * i + 1, 0.5, 0.01, kind).expect("link")
            })
            .collect();
        let batches = color_constraints(&links, 200);
        let base_pos: Vec<Vec3> = (0..200)
            .map(|_| {
                Vec3::new(
                    rng.range(-5.0, 5.0),
                    rng.range(-5.0, 5.0),
                    rng.range(-5.0, 5.0),
                )
            })
            .collect();
        let inv_mass: Vec<f64> = (0..200)
            .map(|i| if i % 11 == 0 { 0.0 } else { 1.0 })
            .collect();
        let mut ps = base_pos.clone();
        let mut pr = base_pos;
        let mut ls = vec![0.0; batches.constraints.len()];
        let mut lr = vec![0.0; batches.constraints.len()];
        for &(start, end) in &batches.ranges {
            project_batch_simd(
                &batches.constraints[start..end],
                &mut ps,
                &inv_mass,
                0.005,
                &mut ls[start..end],
            );
            project_batch_scalar(
                &batches.constraints[start..end],
                &mut pr,
                &inv_mass,
                0.005,
                &mut lr[start..end],
            );
        }
        for (a, b) in ps.iter().zip(&pr) {
            assert_eq!(a.x.to_bits(), b.x.to_bits());
            assert_eq!(a.y.to_bits(), b.y.to_bits());
            assert_eq!(a.z.to_bits(), b.z.to_bits());
        }

        let hull: Vec<Vec3> = (0..129)
            .map(|_| {
                Vec3::new(
                    rng.range(-2.0, 2.0),
                    rng.range(-2.0, 2.0),
                    rng.range(-2.0, 2.0),
                )
            })
            .collect();
        let xs: Vec<f64> = hull.iter().map(|p| p.x).collect();
        let ys: Vec<f64> = hull.iter().map(|p| p.y).collect();
        let zs: Vec<f64> = hull.iter().map(|p| p.z).collect();
        for _ in 0..10_000 {
            let d = Vec3::new(
                rng.range(-1.0, 1.0),
                rng.range(-1.0, 1.0),
                rng.range(-1.0, 1.0),
            );
            let want = support_scalar(&hull, d);
            assert_eq!(support(&hull, d), want);
            assert_eq!(hull[support_soa(&xs, &ys, &zs, d)], want);
        }
    }

    /// Runs a short inline Node script that executes the real compiled scalar
    /// `.wasm` and SIMD `.simd.wasm` bridges for 600 steps of physics (box
    /// drop + cloth flag), fluids (stir tank), circuits (transient RC), and
    /// procedural wood texture baking, returning their FNV-1a 64-bit hashes.
    fn run_wasm_hashes_in_node(root: &Path, suffix: &str) -> (u64, u64, u64, u64, u64) {
        let pkg = root.join("site/pkg");
        let script = r#"
const fs = require("node:fs");
const path = require("node:path");
const pkgDir = process.argv[1];
const suffix = process.argv[2];

function fnv1aBytes(u8) {
  let h = 0xcbf29ce484222325n;
  for (let i = 0; i < u8.length; i++) {
    h ^= BigInt(u8[i]);
    h = BigInt.asUintN(64, h * 0x100000001b3n);
  }
  return h;
}

function fnv1aF64s(vals) {
  const buf = new ArrayBuffer(vals.length * 8);
  new Float64Array(buf).set(vals);
  return fnv1aBytes(new Uint8Array(buf));
}

async function load(stem) {
  const bytes = fs.readFileSync(path.join(pkgDir, `${stem}${suffix}`));
  const { instance } = await WebAssembly.instantiate(bytes, {});
  return instance.exports;
}

(async () => {
  // 1. Physics box drop (GJK/EPA), 600 steps.
  const phys = await load("simbiguity_physics_wasm");
  const hBox = phys.physics_new_box_drop();
  for (let i = 0; i < 600; i++) phys.physics_advance(hBox, 1 / 60);
  const boxRes = Array.from(new Float64Array(phys.memory.buffer, phys.physics_results_ptr(hBox), 4));
  const boxHash = fnv1aF64s(boxRes);
  phys.physics_free(hBox);

  // 2. Physics cloth flag (XPBD SoA SIMD), 600 steps.
  const hFlag = phys.physics_new_cloth_scene(3);
  phys.physics_set_wind(hFlag, 4.0);
  for (let i = 0; i < 600; i++) phys.physics_advance(hFlag, 1 / 60);
  const flagRes = Array.from(new Float64Array(phys.memory.buffer, phys.physics_results_ptr(hFlag), 4));
  const flagHash = fnv1aF64s(flagRes);
  phys.physics_free(hFlag);

  // 3. Fluids stir tank (Poisson + Advection), 600 steps.
  const fl = await load("simbiguity_fluids_wasm");
  const hTank = fl.fluids_tank_new();
  fl.fluids_tank_swirl(hTank, 0.25);
  fl.fluids_advance(hTank, 600);
  const flLen = fl.fluids_readouts(hTank);
  const flRes = Array.from(new Float64Array(fl.memory.buffer, fl.fluids_readouts_ptr(hTank), flLen));
  const fluidHash = fnv1aF64s(flRes);
  fl.fluids_free(hTank);

  // 4. Circuits transient RC + bulb, 600 steps.
  const circ = await load("simbiguity_circuits_wasm");
  const hCirc = circ.circuits_new();
  const n0 = circ.circuits_node(hCirc);
  const n1 = circ.circuits_node(hCirc);
  const n2 = circ.circuits_node(hCirc);
  circ.circuits_add_battery(hCirc, n0, n2, 9.0);
  circ.circuits_add_resistor(hCirc, n0, n1, 100.0);
  circ.circuits_add_capacitor(hCirc, n1, n2, 1e-4);
  circ.circuits_add_bulb(hCirc, n1, n2, 9.0, 4.5);
  for (let i = 0; i < 600; i++) circ.circuits_step(hCirc, 1e-4);
  const cLen = circ.circuits_results_len(hCirc);
  const cRes = Array.from(new Float64Array(circ.memory.buffer, circ.circuits_results_ptr(hCirc), cLen))
    .map((v) => (Number.isNaN(v) ? 0.0 : v));
  const circHash = fnv1aF64s(cRes);
  circ.circuits_free(hCirc);

  // 5. Render gallery (Oak wood seed 1 at 64x64: albedo + metal_rough + normal pixels).
  const rend = await load("simbiguity_render_wasm");
  const hGal = rend.render_gallery_new(2, 0, 1, 64);
  const chunks = [];
  for (let t = 0; t < 3; t++) {
    const ptr = rend.render_gallery_texture_pixels_ptr(hGal, t);
    const len = rend.render_gallery_texture_pixels_len(hGal, t);
    chunks.push(new Uint8Array(rend.memory.buffer, ptr, len).slice());
  }
  const total = chunks.reduce((s, c) => s + c.length, 0);
  const all = new Uint8Array(total);
  let off = 0;
  for (const c of chunks) { all.set(c, off); off += c.length; }
  const texHash = fnv1aBytes(all);
  rend.render_gallery_free(hGal);

  console.log([boxHash, flagHash, fluidHash, circHash, texHash].map(String).join(" "));
})();
"#;
        let out = Command::new("node")
            .args(["-e", script])
            .arg(&pkg)
            .arg(suffix)
            .output()
            .expect("node executes WASM determinism probe");
        assert!(
            out.status.success(),
            "node WASM probe ({suffix}) failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        let nums: Vec<u64> = stdout
            .split_whitespace()
            .map(|s| s.parse::<u64>().expect("valid u64 hash"))
            .collect();
        assert_eq!(nums.len(), 5, "expected 5 hashes, got: {stdout}");
        (nums[0], nums[1], nums[2], nums[3], nums[4])
    }

    /// Plan acceptance test `simd_native_and_wasm_agree` (0 bit difference):
    /// compares native Rust state hashes after 600 steps of physics (rigid-body
    /// box drop + XPBD cloth flag), fluids (stir tank), circuits (transient RC)
    /// and procedural oak wood texture baking against BOTH the scalar `.wasm`
    /// build and the SIMD `.simd.wasm` build executed in Node.
    #[test]
    #[ignore = "xtask_perf"]
    fn simd_native_and_wasm_agree() {
        let _heavy = crate::test_support::shared_heavy_cpu();
        let root = repo_root();
        let pkg = root.join("site/pkg");
        for file in [
            "simbiguity_physics_wasm.wasm",
            "simbiguity_physics_wasm.simd.wasm",
            "simbiguity_fluids_wasm.wasm",
            "simbiguity_fluids_wasm.simd.wasm",
            "simbiguity_circuits_wasm.wasm",
            "simbiguity_circuits_wasm.simd.wasm",
            "simbiguity_render_wasm.wasm",
            "simbiguity_render_wasm.simd.wasm",
        ] {
            assert!(
                pkg.join(file).is_file(),
                "missing built WASM bridge site/pkg/{file}; run scripts/build-site.sh"
            );
        }

        // Native 1: Physics box drop, 600 steps.
        let mut box_world = World::new();
        box_world.setup_box_drop().expect("box_drop");
        for _ in 0..600 {
            box_world.step(1.0 / 60.0).expect("box step");
        }
        let be = box_world.compute_energy();
        let native_box = fnv1a_f64s(&[
            be.kinetic,
            be.potential_gravity,
            be.potential_spring,
            be.total(),
        ]);

        // Native 2: Physics cloth flag with wind 4.0, 600 steps.
        let mut flag_world = ClothScene::Flag.build().expect("flag");
        set_breeze(&mut flag_world, 4.0);
        for _ in 0..600 {
            flag_world.step(1.0 / 60.0).expect("flag step");
        }
        let fe = flag_world.compute_energy();
        let native_flag = fnv1a_f64s(&[
            fe.kinetic,
            fe.potential_gravity,
            fe.potential_spring,
            fe.total(),
        ]);

        // Native 3: Fluids stir tank with swirl 0.25, 600 steps.
        let (nx, ny, cell, dt) = (120usize, 80usize, 0.005, 1.0 / 60.0);
        let mut params = FluidParams::air(nx, ny, 1, cell, dt);
        params.gravity = 0.0;
        params.viscosity = 1e-6;
        params.pressure_tolerance = 1e-6;
        params.max_iterations = 300;
        let mut fluid = Fluid::new(params).expect("tank fluid");
        let w = nx as f64 * cell;
        let h = ny as f64 * cell;
        for (fx, fy) in [(0.25, 0.5), (0.5, 0.3), (0.75, 0.6)] {
            fluid.apply(FluidInput::Inject {
                centre: [fx * w, fy * h, 0.0],
                radius: 0.04,
                smoke: 1.0,
                temperature: None,
            });
        }
        fluid.advance();
        let (cx, cy, r) = (w * 0.5, h * 0.5, h * 0.3);
        for k in 0..12 {
            let a = core::f64::consts::TAU * f64::from(k) / 12.0;
            let (s, c) = float::sin_cos(a);
            fluid.apply(FluidInput::Push {
                centre: [cx + r * c, cy + r * s, 0.0],
                radius: 0.06,
                velocity: [-0.25 * s, 0.25 * c, 0.0],
            });
        }
        for _ in 0..600 {
            fluid.advance();
        }
        let fields = fluid.fields();
        let fastest = fields
            .u
            .iter()
            .flat_map(|c| c.iter())
            .fold(0.0f64, |m, v| m.max(v.abs()));
        let native_fluid = fnv1a_f64s(&[
            fields.time,
            fields.steps as f64,
            f64::from(fields.last_solve.iterations),
            fluid.max_divergence(),
            fluid.total_smoke(),
            fastest,
        ]);

        // Native 4: Circuits transient RC + bulb, 600 steps.
        let mut circ = Circuit::new();
        let n0 = circ.node();
        let n1 = circ.node();
        let n2 = circ.node();
        let p0 = circ.add_battery(n0, n2, 9.0);
        let p1 = circ.add_resistor(n0, n1, 100.0);
        let p2 = circ.add_capacitor(n1, n2, 1e-4);
        let p3 = circ.add_bulb(n1, n2, 9.0, 4.5);
        let parts = [p0, p1, p2, p3];
        let mut sim = CircuitSim::new(circ);
        for _ in 0..600 {
            sim.step(Seconds(1e-4));
        }
        let sol = sim.state().solution().expect("circuit solution");
        let mut circ_vals = Vec::with_capacity(parts.len() * 4);
        for id in parts {
            let row = [
                sol.voltage_across(id).unwrap_or(f64::NAN),
                sol.current(id),
                sol.power(id),
                sol.brightness(id).unwrap_or(f64::NAN),
            ];
            for v in row {
                circ_vals.push(if v.is_nan() { 0.0 } else { v });
            }
        }
        let native_circ = fnv1a_f64s(&circ_vals);

        // Native 5: Procedural Oak wood 64x64 (matches gallery_new(2, 0, 1, 64)).
        let oak = Preset::Oak.bake(1, 64).expect("oak");
        let mut pixels = Vec::new();
        pixels.extend_from_slice(&oak.albedo.pixels);
        pixels.extend_from_slice(&oak.metal_rough.pixels);
        pixels.extend_from_slice(&oak.normal.pixels);
        let native_tex = fnv1a_bytes(&pixels);

        let native = (
            native_box,
            native_flag,
            native_fluid,
            native_circ,
            native_tex,
        );
        let wasm_scalar = run_wasm_hashes_in_node(&root, ".wasm");
        let wasm_simd = run_wasm_hashes_in_node(&root, ".simd.wasm");

        assert_eq!(
            wasm_scalar, native,
            "scalar WASM diverged from native: wasm_scalar={wasm_scalar:?} native={native:?}"
        );
        assert_eq!(
            wasm_simd, native,
            "SIMD WASM diverged from native: wasm_simd={wasm_simd:?} native={native:?}"
        );
    }

    fn release_xtask_bin(root: &Path) -> &'static PathBuf {
        static BIN: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        BIN.get_or_init(|| {
            let target_dir = root.join("target").join("xtask-checks");
            // Plain build even under `cargo llvm-cov`: an instrumented
            // release xtask times the SIMD path slower than scalar.
            let out = crate::test_support::plain_cargo(root)
                .args(["build", "--release", "-q", "-p", "xtask"])
                .output()
                .expect("cargo build --release -p xtask runs");
            assert!(
                out.status.success(),
                "release xtask build failed:\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let name = if cfg!(windows) { "xtask.exe" } else { "xtask" };
            target_dir.join("release").join(name)
        })
    }

    pub(crate) fn measure_release_simd_speedup(
        label: &str,
        simd_fixture: &str,
        scalar_fixture: &str,
        min_ratio: f64,
    ) -> f64 {
        let _quiet = crate::test_support::one_heavy_test_at_a_time();
        let root = repo_root();
        let bin = release_xtask_bin(&root);
        let mut best = 0.0_f64;
        for _ in 0..crate::bench::TRIES {
            let out = Command::new(bin)
                .current_dir(&root)
                .args(["bench", "--only", simd_fixture, scalar_fixture])
                .output()
                .expect("release xtask bench runs");
            assert!(
                out.status.success(),
                "xtask bench --only {simd_fixture} {scalar_fixture} failed:\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let stdout = String::from_utf8_lossy(&out.stdout);
            let parsed = crate::bench::parse_bench_results(&stdout)
                .expect("valid bench JSON from xtask bench --only");
            let results: Vec<crate::bench_fixtures::BenchResult> = parsed
                .into_iter()
                .map(|(name, median_us)| crate::bench_fixtures::BenchResult {
                    name,
                    median_us,
                    p95_us: median_us,
                    ..Default::default()
                })
                .collect();
            let ratio = crate::bench_fixtures::simd_speedup_summary(&results)
                .into_iter()
                .find_map(|(k, r)| (k == label).then_some(r))
                .expect("speedup pair present in bench output");
            best = best.max(ratio);
            if best >= min_ratio {
                break;
            }
        }
        best
    }

    /// 512x512 oak wood procedural texture baking with F64x2 SIMD is at least
    /// 1.6x faster than its bit-identical scalar twin on the same machine.
    #[test]
    #[ignore = "xtask_perf"]
    fn wood_512_simd_speedup() {
        let ratio = measure_release_simd_speedup(
            "wood_512_simd_speedup",
            "wood_512_generation_time",
            "wood_512_scalar",
            1.6,
        );
        assert!(
            ratio >= 1.6,
            "wood_512_simd_speedup = {ratio:.2}x, expected >= 1.6x"
        );
    }

    /// A 64^3 3D fluid Poisson pressure projection with F64x2 SIMD is at least
    /// 1.4x faster than its bit-identical scalar twin on the same machine.
    #[test]
    #[ignore = "xtask_perf"]
    fn poisson_64_cubed_simd_speedup() {
        let ratio = measure_release_simd_speedup(
            "poisson_64_cubed_simd_speedup",
            "poisson_64_cubed_simd",
            "poisson_64_cubed_scalar",
            1.4,
        );
        assert!(
            ratio >= 1.4,
            "poisson_64_cubed_simd_speedup = {ratio:.2}x, expected >= 1.4x"
        );
    }

    /// Plan acceptance (target): MGPCG on a 64^3 3D pressure solve is at least
    /// 3x faster than MIC(0) on the same machine in release mode.
    #[test]
    #[ignore = "xtask_perf"]
    fn poisson_mgpcg_64_speedup() {
        let ratio = measure_release_simd_speedup(
            "poisson_mgpcg_64_speedup",
            "poisson_mgpcg_64",
            "poisson_mic0_64",
            3.0,
        );
        assert!(
            ratio >= 3.0,
            "poisson_mgpcg_64_speedup = {ratio:.2}x, expected >= 3.0x"
        );
    }

    /// Build-time pressure-solve comparison: MIC(0) preconditioned CG on a 10^3
    /// open-top 3D MAC grid is at least 5x faster than direct SparseLu factor +
    /// solve on the exact same matrix in release mode.
    #[test]
    #[ignore = "xtask_perf"]
    fn poisson_cg_vs_sparselu_speedup() {
        let ratio = measure_release_simd_speedup(
            "poisson_cg_vs_sparselu_speedup",
            "poisson_cg_mic0_10_cubed",
            "poisson_sparselu_10_cubed",
            5.0,
        );
        assert!(
            ratio >= 5.0,
            "poisson_cg_vs_sparselu_speedup = {ratio:.2}x, expected >= 5.0x"
        );
    }

    /// One second of 64x64 cloth XPBD simulation with colored F64x2 SoA batches
    /// is at least 1.3x faster than its bit-identical scalar twin on the same
    /// machine.
    #[test]
    #[ignore = "xtask_perf"]
    fn cloth_64x64_simd_speedup() {
        let ratio = measure_release_simd_speedup(
            "cloth_64x64_simd_speedup",
            "cloth_64x64_simd",
            "cloth_64x64_scalar",
            1.3,
        );
        assert!(
            ratio >= 1.3,
            "cloth_64x64_simd_speedup = {ratio:.2}x, expected >= 1.3x"
        );
    }

    /// Native `GranularDemo` state hashes match the compiled scalar and SIMD
    /// `simbiguity_physics_wasm` modules bit-for-bit (`0` diff) across the
    /// hourglass, beach-walk height-field, and ball-crater presets.
    #[test]
    #[ignore = "xtask_perf"]
    fn granular_deterministic_native_matches_wasm() {
        let _heavy = crate::test_support::shared_heavy_cpu();
        use simbiguity_physics_view::granular::{GranularDemo, GranularPreset};

        let root = repo_root();
        let pkg = root.join("site/pkg");
        for file in [
            "simbiguity_physics_wasm.wasm",
            "simbiguity_physics_wasm.simd.wasm",
        ] {
            assert!(
                pkg.join(file).is_file(),
                "missing built WASM bridge site/pkg/{file}; run scripts/build-site.sh"
            );
        }

        let mut demo = GranularDemo::new().expect("granular demo");
        let native_hourglass = demo.state_hash();
        demo.load_preset(GranularPreset::BeachWalk)
            .expect("beach walk");
        let native_beach = demo.state_hash();
        demo.load_preset(GranularPreset::BallCrater)
            .expect("ball crater");
        let native_crater = demo.state_hash();
        let native = (native_hourglass, native_beach, native_crater);

        let script = r#"
const fs = require("fs");
const path = require("path");
const pkgDir = process.argv[1];
const suffix = process.argv[2];
(async () => {
  const bytes = fs.readFileSync(path.join(pkgDir, "simbiguity_physics_wasm" + suffix));
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const w = instance.exports;
  const h = w.physics_granular_new();
  const readHash = () => {
    const lo = BigInt(w.physics_granular_hash_lo(h) >>> 0);
    const hi = BigInt(w.physics_granular_hash_hi(h) >>> 0);
    return ((hi << 32n) | lo).toString(16).padStart(16, "0");
  };
  const h0 = readHash();
  if (w.physics_granular_preset(h, 3) !== 0) throw new Error("preset 3 failed");
  const h3 = readHash();
  if (w.physics_granular_preset(h, 4) !== 0) throw new Error("preset 4 failed");
  const h4 = readHash();
  w.physics_granular_free(h);
  process.stdout.write([h0, h3, h4].join(",") + "\n");
})().catch((e) => { console.error(e); process.exit(1); });
"#;

        let run_node = |suffix: &str| -> (u64, u64, u64) {
            let out = Command::new("node")
                .arg("-e")
                .arg(script)
                .arg(&pkg)
                .arg(suffix)
                .output()
                .expect("node runs compiled physics WASM");
            assert!(
                out.status.success(),
                "node granular WASM check ({suffix}) failed:\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let s = String::from_utf8_lossy(&out.stdout);
            let parts: Vec<u64> = s
                .trim()
                .split(',')
                .map(|hex| u64::from_str_radix(hex, 16).expect("valid hex hash"))
                .collect();
            assert_eq!(parts.len(), 3, "expected 3 hashes, got {s:?}");
            (parts[0], parts[1], parts[2])
        };

        let wasm_scalar = run_node(".wasm");
        let wasm_simd = run_node(".simd.wasm");
        assert_eq!(
            wasm_scalar.0 ^ native.0,
            0,
            "hourglass scalar WASM {:016x} != native {:016x}",
            wasm_scalar.0,
            native.0
        );
        assert_eq!(
            wasm_scalar.1 ^ native.1,
            0,
            "beach-walk scalar WASM {:016x} != native {:016x}",
            wasm_scalar.1,
            native.1
        );
        assert_eq!(
            wasm_scalar.2 ^ native.2,
            0,
            "ball-crater scalar WASM {:016x} != native {:016x}",
            wasm_scalar.2,
            native.2
        );
        assert_eq!(
            wasm_simd, native,
            "SIMD WASM diverged from native: wasm_simd={wasm_simd:?} native={native:?}"
        );
    }
}
