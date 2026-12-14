//! Native-vs-WASM bit-for-bit determinism tests for `simbiguity-plants` via
//! `simbiguity-plants-wasm` (scalar `.wasm` and SIMD `.simd.wasm`).

use std::path::PathBuf;
use std::process::Command;
use std::string::String;
use std::vec::Vec;

use crate::{GardenView, SceneKind};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("simbiguity-plants-wasm sits two levels under repo root")
        .to_path_buf()
}

fn fnv1a_update(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn hash_native_garden(kind: SceneKind, species: u32, age: u32, seed: u64) -> (u64, u64, String) {
    let mut view = GardenView::new(kind, species, age, seed).expect("native garden view");
    let readout_len = view.write_readouts();
    let readouts = unsafe {
        let bytes = core::slice::from_raw_parts(view.text_ptr(), readout_len);
        String::from_utf8(bytes.to_vec()).expect("valid utf8 readouts")
    };

    let mut mesh_hash: u64 = 0xcbf2_9ce4_8422_2325;
    for mesh in &view.scene.meshes {
        for &v in &mesh.vertices {
            mesh_hash = fnv1a_update(mesh_hash, &v.to_le_bytes());
        }
        for &idx in &mesh.indices {
            mesh_hash = fnv1a_update(mesh_hash, &idx.to_le_bytes());
        }
    }

    let words = view.encode(320, 200);
    let cmd_words = unsafe { core::slice::from_raw_parts(view.commands_ptr(), words) };
    let mut cmd_hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &w in cmd_words {
        cmd_hash = fnv1a_update(cmd_hash, &w.to_le_bytes());
    }

    (mesh_hash, cmd_hash, readouts)
}

fn probe_wasm_garden(
    wasm_path: &std::path::Path,
    scene: u32,
    species: u32,
    age: u32,
    seed: u32,
) -> (u64, u64, String) {
    let script = r#"
const fs = require("fs");
const [wasmPath, sceneStr, speciesStr, ageStr, seedStr] = process.argv.slice(1);
const scene = Number(sceneStr), species = Number(speciesStr), age = Number(ageStr), seed = Number(seedStr);
const FNV_PRIME = 0x00000100000001b3n;
const MASK64 = 0xffffffffffffffffn;
function fnvUpdate(h, bytes) {
  for (let i = 0; i < bytes.length; i++) {
    h = ((h ^ BigInt(bytes[i])) * FNV_PRIME) & MASK64;
  }
  return h;
}
(async () => {
  const bytes = fs.readFileSync(wasmPath);
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const w = instance.exports;
  const h = w.plants_new(scene, species, age, seed);
  if (h <= 0) throw new Error("plants_new failed: " + h);

  const rLen = w.plants_readouts(h);
  const rPtr = w.plants_text_ptr(h);
  const readouts = Buffer.from(new Uint8Array(w.memory.buffer, rPtr, rLen)).toString("utf8");

  let meshHash = 0xcbf29ce484222325n;
  const count = w.plants_mesh_count(h);
  for (let id = 0; id < count; id++) {
    const vPtr = w.plants_mesh_vertices_ptr(h, id);
    const vLen = w.plants_mesh_vertices_len(h, id);
    meshHash = fnvUpdate(meshHash, new Uint8Array(w.memory.buffer, vPtr, vLen * 4));
    const iPtr = w.plants_mesh_indices_ptr(h, id);
    const iLen = w.plants_mesh_indices_len(h, id);
    meshHash = fnvUpdate(meshHash, new Uint8Array(w.memory.buffer, iPtr, iLen * 4));
  }

  const words = w.plants_encode(h, 320, 200);
  const cPtr = w.plants_commands_ptr(h);
  let cmdHash = 0xcbf29ce484222325n;
  cmdHash = fnvUpdate(cmdHash, new Uint8Array(w.memory.buffer, cPtr, words * 4));

  w.plants_free(h);
  console.log(meshHash.toString());
  console.log(cmdHash.toString());
  console.log(readouts);
})();
"#;
    let out = Command::new("node")
        .args(["-e", script])
        .arg(wasm_path)
        .arg(scene.to_string())
        .arg(species.to_string())
        .arg(age.to_string())
        .arg(seed.to_string())
        .output()
        .expect("node executes plants WASM determinism probe");
    assert!(
        out.status.success(),
        "node WASM probe ({}) failed:\nstdout: {}\nstderr: {}",
        wasm_path.display(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).expect("utf8 stdout");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 3, "expected 3 lines from node probe: {stdout}");
    let mesh_hash: u64 = lines[0].parse().expect("mesh u64 hash");
    let cmd_hash: u64 = lines[1].parse().expect("cmd u64 hash");
    (mesh_hash, cmd_hash, String::from(lines[2]))
}

/// Acceptance test (`plant_growth_deterministic`, native vs WASM, 0 diff):
/// verifies that native Rust `GardenView` (using `simbiguity_plants`) produces
/// bit-identical branch/wood meshes, leaf instance command streams, and
/// botanical readouts compared to BOTH the compiled scalar `.wasm` and SIMD
/// `.simd.wasm` builds for open-field and crowded-stand trees.
#[test]
fn plant_growth_native_and_wasm_agree() {
    let pkg = repo_root().join("site/pkg");
    let builds = [
        pkg.join("simbiguity_plants_wasm.wasm"),
        pkg.join("simbiguity_plants_wasm.simd.wasm"),
    ];
    for path in &builds {
        assert!(
            path.is_file(),
            "missing compiled WASM bridge {}; run scripts/build-site.sh",
            path.display()
        );
    }

    let cases = [
        (SceneKind::FieldOak, 0u32, 0u32, 30u32, 42u32),
        (SceneKind::CrowdedStand, 1u32, 0u32, 20u32, 42u32),
    ];

    for (kind, scene_code, species_code, age, seed) in cases {
        let (native_mesh, native_cmd, native_readouts) =
            hash_native_garden(kind, species_code, age, u64::from(seed));
        for wasm_path in &builds {
            let (wasm_mesh, wasm_cmd, wasm_readouts) =
                probe_wasm_garden(wasm_path, scene_code, species_code, age, seed);
            assert_eq!(
                native_mesh ^ wasm_mesh,
                0,
                "native vs {} branch/scene mesh bits differed for {:?}",
                wasm_path.display(),
                kind
            );
            assert_eq!(
                native_cmd ^ wasm_cmd,
                0,
                "native vs {} encoded draw-command/leaf-instance bits differed for {:?}",
                wasm_path.display(),
                kind
            );
            assert_eq!(
                native_readouts,
                wasm_readouts,
                "native vs {} readouts differed for {:?}",
                wasm_path.display(),
                kind
            );
        }
    }
}

fn hash_native_sway(
    kind: SceneKind,
    wind_speed: f64,
    steps: u32,
    dt: f64,
    seed: u64,
) -> (u64, u64, String) {
    let mut view = GardenView::new(kind, u32::MAX, 0, seed).expect("native sway view");
    view.set_wind_speed(wind_speed).expect("set wind");
    for _ in 0..steps {
        view.step_wind(dt).expect("step wind");
    }
    let readout_len = view.write_readouts();
    let readouts = unsafe {
        let bytes = core::slice::from_raw_parts(view.text_ptr(), readout_len);
        String::from_utf8(bytes.to_vec()).expect("valid utf8 readouts")
    };
    let mut mesh_hash: u64 = 0xcbf2_9ce4_8422_2325;
    for mesh in &view.scene.meshes {
        for &v in &mesh.vertices {
            mesh_hash = fnv1a_update(mesh_hash, &v.to_le_bytes());
        }
        for &idx in &mesh.indices {
            mesh_hash = fnv1a_update(mesh_hash, &idx.to_le_bytes());
        }
    }
    let words = view.encode(320, 200);
    let cmd_words = unsafe { core::slice::from_raw_parts(view.commands_ptr(), words) };
    let mut cmd_hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &w in cmd_words {
        cmd_hash = fnv1a_update(cmd_hash, &w.to_le_bytes());
    }
    (mesh_hash, cmd_hash, readouts)
}

fn probe_wasm_sway(
    wasm_path: &std::path::Path,
    scene: u32,
    wind_speed: f64,
    steps: u32,
    dt: f64,
    seed: u32,
) -> (u64, u64, String) {
    let script = r#"
const fs = require("fs");
const [wasmPath, sceneStr, windStr, stepsStr, dtStr, seedStr] = process.argv.slice(1);
const scene = Number(sceneStr), wind = Number(windStr), steps = Number(stepsStr), dt = Number(dtStr), seed = Number(seedStr);
const FNV_PRIME = 0x00000100000001b3n;
const MASK64 = 0xffffffffffffffffn;
function fnvUpdate(h, bytes) {
  for (let i = 0; i < bytes.length; i++) {
    h = ((h ^ BigInt(bytes[i])) * FNV_PRIME) & MASK64;
  }
  return h;
}
(async () => {
  const bytes = fs.readFileSync(wasmPath);
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const w = instance.exports;
  const h = w.plants_new(scene, 0xffffffff, 0, seed);
  if (h <= 0) throw new Error("plants_new failed: " + h);
  if (w.plants_set_wind(h, wind) < 0) throw new Error("plants_set_wind failed");
  for (let i = 0; i < steps; i++) {
    if (w.plants_step_wind(h, dt) < 0) throw new Error("plants_step_wind failed");
  }
  const rLen = w.plants_readouts(h);
  const rPtr = w.plants_text_ptr(h);
  const readouts = Buffer.from(new Uint8Array(w.memory.buffer, rPtr, rLen)).toString("utf8");

  let meshHash = 0xcbf29ce484222325n;
  const count = w.plants_mesh_count(h);
  for (let id = 0; id < count; id++) {
    const vPtr = w.plants_mesh_vertices_ptr(h, id);
    const vLen = w.plants_mesh_vertices_len(h, id);
    meshHash = fnvUpdate(meshHash, new Uint8Array(w.memory.buffer, vPtr, vLen * 4));
    const iPtr = w.plants_mesh_indices_ptr(h, id);
    const iLen = w.plants_mesh_indices_len(h, id);
    meshHash = fnvUpdate(meshHash, new Uint8Array(w.memory.buffer, iPtr, iLen * 4));
  }

  const words = w.plants_encode(h, 320, 200);
  const cPtr = w.plants_commands_ptr(h);
  let cmdHash = 0xcbf29ce484222325n;
  cmdHash = fnvUpdate(cmdHash, new Uint8Array(w.memory.buffer, cPtr, words * 4));

  w.plants_free(h);
  console.log(meshHash.toString());
  console.log(cmdHash.toString());
  console.log(readouts);
})();
"#;
    let out = Command::new("node")
        .args(["-e", script])
        .arg(wasm_path)
        .arg(scene.to_string())
        .arg(format!("{wind_speed}"))
        .arg(steps.to_string())
        .arg(format!("{dt}"))
        .arg(seed.to_string())
        .output()
        .expect("node executes plants sway WASM determinism probe");
    assert!(
        out.status.success(),
        "node sway WASM probe ({}) failed:\nstdout: {}\nstderr: {}",
        wasm_path.display(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).expect("utf8 stdout");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 3, "expected 3 lines from node probe: {stdout}");
    let mesh_hash: u64 = lines[0].parse().expect("mesh u64 hash");
    let cmd_hash: u64 = lines[1].parse().expect("cmd u64 hash");
    (mesh_hash, cmd_hash, String::from(lines[2]))
}

/// Acceptance test (`sway_deterministic`, native vs WASM, 0 diff):
/// verifies that modal branch sway, dynamic wood mesh vertex deformation,
/// leaf flutter, and the 2D grass bend texture produce bit-identical native
/// and WASM (scalar + SIMD) outputs across wind presets and stepping.
#[test]
fn sway_deterministic() {
    let pkg = repo_root().join("site/pkg");
    let builds = [
        pkg.join("simbiguity_plants_wasm.wasm"),
        pkg.join("simbiguity_plants_wasm.simd.wasm"),
    ];
    for path in &builds {
        assert!(
            path.is_file(),
            "missing compiled WASM bridge {}; run scripts/build-site.sh",
            path.display()
        );
    }

    let cases = [
        (SceneKind::BirchBreeze, 4u32, 5.5, 6u32, 0.05, 42u32),
        (SceneKind::StormSapling, 5u32, 24.0, 4u32, 0.05, 42u32),
        (SceneKind::MeadowGusts, 6u32, 7.5, 6u32, 0.05, 42u32),
    ];

    for (kind, scene_code, wind_speed, steps, dt, seed) in cases {
        let (native_mesh, native_cmd, native_readouts) =
            hash_native_sway(kind, wind_speed, steps, dt, u64::from(seed));
        for wasm_path in &builds {
            let (wasm_mesh, wasm_cmd, wasm_readouts) =
                probe_wasm_sway(wasm_path, scene_code, wind_speed, steps, dt, seed);
            assert_eq!(
                native_mesh ^ wasm_mesh,
                0,
                "native vs {} deformed wood mesh bits differed for {:?}",
                wasm_path.display(),
                kind
            );
            assert_eq!(
                native_cmd ^ wasm_cmd,
                0,
                "native vs {} sway/grass command buffer bits differed for {:?}",
                wasm_path.display(),
                kind
            );
            assert_eq!(
                native_readouts,
                wasm_readouts,
                "native vs {} sway readouts differed for {:?}",
                wasm_path.display(),
                kind
            );
        }
    }
}

/// Verifies that coupled root architecture, Richards soil moisture, and
/// Feddes water uptake agree bit-for-bit between native Rust and both
/// compiled WASM builds (scalar `.wasm` and SIMD `.simd.wasm`).
#[test]
fn roots_native_and_wasm_agree() {
    let pkg = repo_root().join("site/pkg");
    let builds = [
        pkg.join("simbiguity_plants_wasm.wasm"),
        pkg.join("simbiguity_plants_wasm.simd.wasm"),
    ];
    for path in &builds {
        assert!(
            path.is_file(),
            "missing compiled WASM bridge {}; run scripts/build-site.sh",
            path.display()
        );
    }

    let cases = [
        (SceneKind::RootTaproot, 9u32, 42u32),
        (SceneKind::RootHydrotropism, 10u32, 42u32),
        (SceneKind::RootDrought, 11u32, 42u32),
        (SceneKind::RootCompetition, 12u32, 42u32),
    ];

    for (kind, scene_code, seed) in cases {
        let mut native =
            GardenView::new(kind, u32::MAX, 0, u64::from(seed)).expect("native root view");
        let len = native.write_readouts();
        let native_readouts = unsafe {
            let bytes = core::slice::from_raw_parts(native.text_ptr(), len);
            String::from_utf8(bytes.to_vec()).expect("utf8")
        };
        let mut native_hash: u64 = 0xcbf2_9ce4_8422_2325;
        for &v in &native.roots.soil_moisture_f32 {
            native_hash = fnv1a_update(native_hash, &v.to_le_bytes());
        }
        for &v in &native.roots.root_segments_f32 {
            native_hash = fnv1a_update(native_hash, &v.to_le_bytes());
        }

        let script = r#"
const fs = require("fs");
const [wasmPath, sceneStr, seedStr] = process.argv.slice(1);
const scene = Number(sceneStr), seed = Number(seedStr);
const FNV_PRIME = 0x00000100000001b3n;
const MASK64 = 0xffffffffffffffffn;
function fnvUpdate(h, bytes) {
  for (let i = 0; i < bytes.length; i++) h = ((h ^ BigInt(bytes[i])) * FNV_PRIME) & MASK64;
  return h;
}
(async () => {
  const { instance } = await WebAssembly.instantiate(fs.readFileSync(wasmPath), {});
  const w = instance.exports;
  const h = w.plants_new(scene, 0xffffffff, 0, seed);
  if (h <= 0) throw new Error("plants_new failed");
  const rLen = w.plants_readouts(h);
  const readouts = Buffer.from(new Uint8Array(w.memory.buffer, w.plants_text_ptr(h), rLen)).toString("utf8");
  let hash = 0xcbf29ce484222325n;
  hash = fnvUpdate(hash, new Uint8Array(w.memory.buffer, w.plants_soil_moisture_ptr(h), w.plants_soil_moisture_len(h) * 4));
  hash = fnvUpdate(hash, new Uint8Array(w.memory.buffer, w.plants_root_segments_ptr(h), w.plants_root_segments_len(h) * 4));
  w.plants_free(h);
  console.log(hash.toString());
  console.log(readouts);
})();
"#;
        for wasm_path in &builds {
            let out = Command::new("node")
                .args(["-e", script])
                .arg(wasm_path)
                .arg(scene_code.to_string())
                .arg(seed.to_string())
                .output()
                .expect("node roots probe");
            assert!(
                out.status.success(),
                "node roots probe failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let stdout = String::from_utf8(out.stdout).expect("utf8");
            let lines: Vec<&str> = stdout.lines().collect();
            let wasm_hash: u64 = lines[0].parse().expect("u64");
            assert_eq!(
                native_hash ^ wasm_hash,
                0,
                "native vs {} soil/root buffers differed for {:?}",
                wasm_path.display(),
                kind
            );
            assert_eq!(
                native_readouts,
                lines[1],
                "native vs {} root readouts differed for {:?}",
                wasm_path.display(),
                kind
            );
        }
    }
}
