//! WebAssembly browser bridge for [`simbiguity_evolution`].
//!
//! Exports a flat C-ABI (`evolution_*`) over shared linear memory for the
//! interactive 3D peppered moth woodland, Wright-Fisher genetic drift lab, and
//! city-to-countryside cline showcase (`site/demos/evolution/`), plus
//! bit-exact native-vs-WASM determinism checks (`evolution_fingerprint`).
#![deny(missing_docs)]

mod determinism;
mod moths;
mod presets;
mod readouts;
mod scene;
mod scene_presets;
mod scene_visuals;
mod status;
#[cfg(test)]
mod tests;
mod textures;
mod woodland;

use std::cell::RefCell;
use std::format;
use std::vec::Vec;

pub use determinism::{evolution_det_probe, evolution_det_replay};
pub use moths::MOTH_COUNT;
pub use presets::{HistoricalMarker, PresetKind, MANCHESTER_MARKERS};
pub use scene::EvolutionView;
pub use status::ABI_VERSION;
pub use textures::{BARK_TEX_SIZE, FLOOR_TEX_SIZE};

thread_local! {
    static INSTANCES: RefCell<Vec<Option<EvolutionView>>> = const { RefCell::new(Vec::new()) };
}

fn with_view<R>(handle: usize, f: impl FnOnce(&EvolutionView) -> R) -> Option<R> {
    if handle == 0 {
        status::set_error("null evolution handle");
        return None;
    }
    INSTANCES.with(|slots| {
        let guard = slots.borrow();
        match guard.get(handle - 1).and_then(Option::as_ref) {
            Some(view) => Some(f(view)),
            None => {
                status::set_error("invalid or freed evolution handle");
                None
            }
        }
    })
}

fn with_view_mut<R>(handle: usize, f: impl FnOnce(&mut EvolutionView) -> R) -> Option<R> {
    if handle == 0 {
        status::set_error("null evolution handle");
        return None;
    }
    INSTANCES.with(|slots| {
        let mut guard = slots.borrow_mut();
        match guard.get_mut(handle - 1).and_then(Option::as_mut) {
            Some(view) => Some(f(view)),
            None => {
                status::set_error("invalid or freed evolution handle");
                None
            }
        }
    })
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn evolution_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn evolution_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn evolution_last_error_len() -> usize {
    status::last_error_len()
}

/// Allocates a woodland showcase scene for `preset_code` (`0 = clean-1848`,
/// `1 = industrial-1895`, `2 = recovery-2000`, `3 = drift-lab`, `4 = cline`)
/// and returns its non-zero opaque handle (or `0` on error).
#[no_mangle]
pub extern "C" fn evolution_new(preset_code: u32) -> usize {
    status::clear_error();
    let Some(kind) = PresetKind::from_code(preset_code) else {
        status::set_error(&format!("unknown evolution preset code {preset_code}"));
        return 0;
    };
    match EvolutionView::new(kind) {
        Ok(view) => INSTANCES.with(|slots| {
            let mut guard = slots.borrow_mut();
            if let Some(pos) = guard.iter().position(Option::is_none) {
                guard[pos] = Some(view);
                pos + 1
            } else {
                guard.push(Some(view));
                guard.len()
            }
        }),
        Err(e) => {
            status::set_error(&format!("{e}"));
            0
        }
    }
}

/// Releases a scene allocated by [`evolution_new`].
#[no_mangle]
pub extern "C" fn evolution_free(handle: usize) {
    status::clear_error();
    if handle == 0 {
        return;
    }
    INSTANCES.with(|slots| {
        let mut guard = slots.borrow_mut();
        if let Some(slot) = guard.get_mut(handle - 1) {
            *slot = None;
        }
    });
}

/// Sets the woodland soot index (`0.0` = pale lichen bark, `1.0` = coal-black bark).
#[no_mangle]
pub extern "C" fn evolution_set_soot(handle: usize, soot: f64) -> i32 {
    status::clear_error();
    let Some(res) = with_view_mut(handle, |v| v.set_soot(soot)) else {
        return -1;
    };
    match res {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(&format!("{e}"));
            -1
        }
    }
}

/// Scrubs the historical Manchester timeline (`1800..=2020`).
#[no_mangle]
pub extern "C" fn evolution_set_year(handle: usize, year: f64) -> i32 {
    status::clear_error();
    let Some(res) = with_view_mut(handle, |v| v.set_year(year)) else {
        return -1;
    };
    match res {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(&format!("{e}"));
            -1
        }
    }
}

/// Sets maximum avian predation mortality `m_max ∈ [0, 0.95]`.
#[no_mangle]
pub extern "C" fn evolution_set_predation(handle: usize, max_mortality: f64) -> i32 {
    status::clear_error();
    let Some(res) = with_view_mut(handle, |v| v.set_predation(max_mortality)) else {
        return -1;
    };
    match res {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(&format!("{e}"));
            -1
        }
    }
}

/// Sets diploid population size `N` (`2..=2000`).
#[no_mangle]
pub extern "C" fn evolution_set_population(handle: usize, n: u32) -> i32 {
    status::clear_error();
    let Some(res) = with_view_mut(handle, |v| v.set_population(n)) else {
        return -1;
    };
    match res {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(&format!("{e}"));
            -1
        }
    }
}

/// Sets dominance `h ∈ [0, 1]` of *carbonaria*.
#[no_mangle]
pub extern "C" fn evolution_set_dominance(handle: usize, dominance: f64) -> i32 {
    status::clear_error();
    let Some(res) = with_view_mut(handle, |v| v.set_dominance(dominance)) else {
        return -1;
    };
    match res {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(&format!("{e}"));
            -1
        }
    }
}

/// Sets nearest-neighbour migration rate `m ∈ [0, 0.5]` for spatial clines.
#[no_mangle]
pub extern "C" fn evolution_set_migration(handle: usize, migration: f64) -> i32 {
    status::clear_error();
    let Some(res) = with_view_mut(handle, |v| v.set_migration(migration)) else {
        return -1;
    };
    match res {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(&format!("{e}"));
            -1
        }
    }
}

/// Advances the active population simulation by `generations` generations.
#[no_mangle]
pub extern "C" fn evolution_advance(handle: usize, generations: u32) -> i32 {
    status::clear_error();
    if with_view_mut(handle, |v| v.advance(generations)).is_some() {
        0
    } else {
        -1
    }
}

/// Orbits the 3D woodland camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn evolution_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    status::clear_error();
    if with_view_mut(handle, |v| v.camera.orbit(d_yaw, d_pitch)).is_some() {
        0
    } else {
        -1
    }
}

/// Zooms the 3D woodland camera by multiplicative `factor`.
#[no_mangle]
pub extern "C" fn evolution_zoom(handle: usize, factor: f64) -> i32 {
    status::clear_error();
    if with_view_mut(handle, |v| v.camera.zoom(factor)).is_some() {
        0
    } else {
        -1
    }
}

/// Returns the mesh/texture revision counter.
#[no_mangle]
pub extern "C" fn evolution_mesh_version(handle: usize) -> u32 {
    with_view(handle, EvolutionView::mesh_version).unwrap_or(0)
}

/// Returns the bit-exact 64-bit state fingerprint for determinism checks.
#[no_mangle]
pub extern "C" fn evolution_fingerprint(handle: usize) -> u64 {
    with_view(handle, EvolutionView::fingerprint).unwrap_or(0)
}

/// Number of meshes in the woodland scene.
#[no_mangle]
pub extern "C" fn evolution_mesh_count(handle: usize) -> i32 {
    with_view(handle, |v| v.scene.meshes.len() as i32).unwrap_or(-1)
}

/// Pointer to mesh `id` vertex buffer (`[px, py, pz, nx, ny, nz]`).
#[no_mangle]
pub extern "C" fn evolution_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
    })
    .unwrap_or(core::ptr::null())
}

/// Length (in `f32` elements) of mesh `id` vertex buffer.
#[no_mangle]
pub extern "C" fn evolution_mesh_vertices_len(handle: usize, id: u32) -> usize {
    with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(0, |m| m.vertices.len())
    })
    .unwrap_or(0)
}

/// Pointer to mesh `id` surface attribute buffer (`u, v, tx, ty, tz, sign`).
#[no_mangle]
pub extern "C" fn evolution_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.surface.as_ptr())
    })
    .unwrap_or(core::ptr::null())
}

/// Length (in `f32` elements) of mesh `id` surface attribute buffer.
#[no_mangle]
pub extern "C" fn evolution_mesh_surface_len(handle: usize, id: u32) -> usize {
    with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(0, |m| m.surface.len())
    })
    .unwrap_or(0)
}

/// Pointer to mesh `id` GPU skinning buffer (`8` floats per vertex: 4 joints + 4 weights).
#[no_mangle]
pub extern "C" fn evolution_mesh_skin_ptr(handle: usize, id: u32) -> *const f32 {
    with_view(handle, |v| {
        let s = v.scene.mesh_skin_weights(simbiguity_render::MeshId(id));
        if s.is_empty() {
            core::ptr::null()
        } else {
            s.as_ptr()
        }
    })
    .unwrap_or(core::ptr::null())
}

/// Length (in `f32` elements) of mesh `id` GPU skinning buffer (`0` for unskinned meshes).
#[no_mangle]
pub extern "C" fn evolution_mesh_skin_len(handle: usize, id: u32) -> usize {
    with_view(handle, |v| {
        v.scene
            .mesh_skin_weights(simbiguity_render::MeshId(id))
            .len()
    })
    .unwrap_or(0)
}

/// Pointer to mesh `id` triangle index buffer.
#[no_mangle]
pub extern "C" fn evolution_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.indices.as_ptr())
    })
    .unwrap_or(core::ptr::null())
}

/// Length (in `u32` elements) of mesh `id` triangle index buffer.
#[no_mangle]
pub extern "C" fn evolution_mesh_indices_len(handle: usize, id: u32) -> usize {
    with_view(handle, |v| {
        v.scene
            .meshes
            .get(id as usize)
            .map_or(0, |m| m.indices.len())
    })
    .unwrap_or(0)
}

/// Number of textures in the woodland scene.
#[no_mangle]
pub extern "C" fn evolution_texture_count(handle: usize) -> i32 {
    with_view(handle, |v| v.scene.textures.len() as i32).unwrap_or(-1)
}

/// Width in pixels of texture `id`.
#[no_mangle]
pub extern "C" fn evolution_texture_width(handle: usize, id: u32) -> u32 {
    with_view(handle, |v| {
        v.scene.textures.get(id as usize).map_or(0, |t| t.width)
    })
    .unwrap_or(0)
}

/// Height in pixels of texture `id`.
#[no_mangle]
pub extern "C" fn evolution_texture_height(handle: usize, id: u32) -> u32 {
    with_view(handle, |v| {
        v.scene.textures.get(id as usize).map_or(0, |t| t.height)
    })
    .unwrap_or(0)
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or `-1` on invalid handle/id.
#[no_mangle]
pub extern "C" fn evolution_texture_srgb(handle: usize, id: u32) -> i32 {
    with_view(handle, |v| {
        v.scene
            .textures
            .get(id as usize)
            .map_or(-1, |t| i32::from(t.srgb))
    })
    .unwrap_or(-1)
}

/// Pointer to RGBA8 pixel buffer of texture `id`.
#[no_mangle]
pub extern "C" fn evolution_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    with_view(handle, |v| {
        v.scene
            .textures
            .get(id as usize)
            .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
    })
    .unwrap_or(core::ptr::null())
}

/// Byte length of RGBA8 pixel buffer of texture `id`.
#[no_mangle]
pub extern "C" fn evolution_texture_pixels_len(handle: usize, id: u32) -> usize {
    with_view(handle, |v| {
        v.scene
            .textures
            .get(id as usize)
            .map_or(0, |t| t.pixels.len())
    })
    .unwrap_or(0)
}

/// Encodes one WebGL2 command-buffer frame and returns its word count.
#[no_mangle]
pub extern "C" fn evolution_encode(handle: usize, width: u32, height: u32) -> i32 {
    status::clear_error();
    with_view_mut(handle, |v| v.encode(width, height) as i32).unwrap_or(-1)
}

/// Pointer to the encoded frame command buffer words.
#[no_mangle]
pub extern "C" fn evolution_commands_ptr(handle: usize) -> *const u32 {
    with_view(handle, EvolutionView::commands_ptr).unwrap_or(core::ptr::null())
}

/// Returns the byte length of the UTF-8 JSON readouts buffer (or `-1` on error).
#[no_mangle]
pub extern "C" fn evolution_readouts(handle: usize) -> i32 {
    with_view(handle, |v| v.text_len() as i32).unwrap_or(-1)
}

/// Pointer to the UTF-8 JSON readouts buffer.
#[no_mangle]
pub extern "C" fn evolution_text_ptr(handle: usize) -> *const u8 {
    with_view(handle, EvolutionView::text_ptr).unwrap_or(core::ptr::null())
}

/// Pointer to the packed `f32` allele-frequency / drift-lines / cline series.
#[no_mangle]
pub extern "C" fn evolution_series_ptr(handle: usize) -> *const f32 {
    with_view(handle, EvolutionView::series_ptr).unwrap_or(core::ptr::null())
}

/// Element count of the packed `f32` series buffer.
#[no_mangle]
pub extern "C" fn evolution_series_len(handle: usize) -> usize {
    with_view(handle, EvolutionView::series_len).unwrap_or(0)
}
