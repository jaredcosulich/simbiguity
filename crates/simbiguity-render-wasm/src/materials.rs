//! The materials demo's browser bridge: rough wood, polished brass and
//! plaster under real light bulbs, exposed like a camera would expose them.
//! The scene itself is built in [`crate::materials_scene`].
//!
//! Exports (`render_materials_*`) follow the same rules as the circuit view: plain
//! numbers in, status codes out, bulk data through linear memory.

mod spectroscope;
mod view;
pub use spectroscope::{
    render_glass_min_deviation_deg, render_materials_measured_deviation_deg,
    render_materials_set_photo_readback, render_materials_set_probe_wavelength,
};
pub use view::MaterialsView;

use std::boxed::Box;
use std::string::String;

use simbiguity_render::commands::{LIGHT_STRIDE, MAGIC, VERSION};
use simbiguity_render::trace::{pack_trace_scene, SpectralMode};
use simbiguity_render::{CommandBuffer, DecodeError, TraceScene, MAX_LIGHTS};

pub use crate::materials_scene::{
    aniso_scene, area_lights_scene, backlit_skin_scene, brass_tarnish_scene, candle_scene,
    clearcoat_scene, glass_min_deviation_deg, marble_bust_scene, materials_scene,
    measured_deviation_deg_from_rgb, metal_temper_scene, metals_scene, milk_vs_water_scene,
    mis_scene, multiscatter_scene, photo_preset_scene, photo_preset_scene_with_glass, sheen_scene,
    sky_brass_scene, sky_scene, spectroscope_camera, spectroscope_scene, thin_film_scene,
    DEFAULT_FILM_THICKNESS_NM, DEFAULT_GLASS_IOR, DEFAULT_GLASS_ROUGHNESS, DEFAULT_GLASS_TINT,
    DEFAULT_METAL_INDEX, PRESET_ANISO, PRESET_AREA_LIGHTS, PRESET_BACKLIT, PRESET_BOTTLE,
    PRESET_CANDLE, PRESET_CLEARCOAT, PRESET_FROSTED, PRESET_GLASS, PRESET_MARBLE, PRESET_MATERIALS,
    PRESET_METALS, PRESET_MILK, PRESET_MIS, PRESET_MULTISCATTER, PRESET_PRISM, PRESET_SHEEN,
    PRESET_SKY, PRESET_SKY_BRASS, PRESET_SPECTROSCOPE, PRESET_TARNISH, PRESET_TEMPER,
    PRESET_THINFILM, PRESET_UNDERWATER, TEMPER_MAX_THICKNESS_NM,
};
use crate::status::{fail, ERR_INDEX, OK};

/// Error code for a ninth light.
pub const ERR_TOO_MANY_LIGHTS: i32 = -6;

/// Values `render_materials_readouts` reports, in order.
pub const MAT_READOUT_COUNT: usize = 5;

/// Validates a `SetLights`-only command buffer wire encoding without pulling
/// the full multi-opcode command decoder into `simbiguity-render-wasm`.
fn decode_lights_buffer(words: &[u32]) -> Result<usize, DecodeError> {
    if words.len() < 2 {
        return Err(DecodeError::MissingHeader);
    }
    if words[0] != MAGIC {
        return Err(DecodeError::BadMagic(words[0]));
    }
    if words[1] != VERSION {
        return Err(DecodeError::UnsupportedVersion(words[1]));
    }
    let mut i = 2;
    let mut count = 0;
    while i < words.len() {
        let (op, len) = (words[i] & 0xff, (words[i] >> 8) as usize);
        let p = words
            .get(i + 1..i + 1 + len)
            .ok_or(DecodeError::Truncated)?;
        if op != 13 {
            return Err(DecodeError::UnknownOp { op, at: i });
        }
        if p.len() % LIGHT_STRIDE != 0 {
            return Err(DecodeError::BadLength { op, at: i });
        }
        count = p.len() / LIGHT_STRIDE;
        if count > MAX_LIGHTS {
            return Err(DecodeError::TooManyLights { count, at: i });
        }
        i += 1 + len;
    }
    Ok(count)
}

/// Encodes a `SetLights` command with `n` lights and decodes it again, the
/// way any backend would: `OK` up to [`MAX_LIGHTS`], otherwise
/// [`ERR_TOO_MANY_LIGHTS`] with the decoder's reason as the last error.
pub fn check_lights(n: u32) -> i32 {
    let mut b = CommandBuffer::new();
    b.push_lights(core::iter::repeat([0.0; LIGHT_STRIDE]).take(n as usize));
    match decode_lights_buffer(b.words()) {
        Ok(_) => OK,
        Err(e) => fail(ERR_TOO_MANY_LIGHTS, light_refusal(&e)),
    }
}

/// The decoder's refusal of a light array, worded for a learner reading
/// the demo page rather than for a programmer reading a stack trace.
/// The shader's light array has room for [`MAX_LIGHTS`]; anything beyond
/// would be silently dropped on the GPU, so the decoder refuses it.
pub fn light_refusal(e: &DecodeError) -> String {
    match e {
        DecodeError::TooManyLights { count, .. } => {
            let mut msg = String::from("a frame may carry at most ");
            crate::status::push_usize(&mut msg, MAX_LIGHTS);
            msg.push_str(" lights; this one had ");
            crate::status::push_usize(&mut msg, *count);
            msg
        }
        other => {
            let name = match other {
                DecodeError::MissingHeader => "MissingHeader",
                DecodeError::BadMagic(_) => "BadMagic",
                DecodeError::UnsupportedVersion(_) => "UnsupportedVersion",
                DecodeError::UnknownOp { .. } => "UnknownOp",
                DecodeError::BadLength { .. } => "BadLength",
                DecodeError::Truncated => "Truncated",
                DecodeError::BadValue { .. } => "BadValue",
                DecodeError::TooManyLights { .. } => "TooManyLights",
            };
            let mut msg = String::from("the decoder refused the light array: ");
            msg.push_str(name);
            msg
        }
    }
}

/// A live view and the readouts buffer `render_materials_readouts` fills for it.
type Slot = (MaterialsView, [f64; MAT_READOUT_COUNT]);

impl crate::status::BridgeSlot for Slot {
    fn scene(&self) -> &simbiguity_render::Scene {
        &self.0.scene
    }
    fn camera_mut(&mut self) -> Option<&mut simbiguity_render::OrbitCamera> {
        Some(&mut self.0.camera)
    }
    fn encode_len(&mut self, width: u32, height: u32) -> i32 {
        self.0.encode(width, height).len() as i32
    }
    fn commands_ptr(&self) -> *const u32 {
        self.0.out.words().as_ptr()
    }
    fn fill_readouts(&mut self) -> i32 {
        self.1 = self.0.readouts();
        MAT_READOUT_COUNT as i32
    }
    fn readouts_ptr(&self) -> *const f64 {
        self.1.as_ptr()
    }
    fn as_any_mut(&mut self) -> &mut dyn core::any::Any {
        self
    }
}

thread_local! {
    static VIEWS: crate::status::ViewTable = const { crate::status::ViewTable::new("materials") };
}

#[cfg(test)]
fn with(
    h: u32,
    mut f: impl FnMut(&mut MaterialsView, &mut [f64; MAT_READOUT_COUNT]) -> i32,
) -> i32 {
    with_dyn(h, &mut f)
}

#[inline(never)]
fn with_dyn(
    h: u32,
    f: &mut dyn FnMut(&mut MaterialsView, &mut [f64; MAT_READOUT_COUNT]) -> i32,
) -> i32 {
    VIEWS.with(|t| match t.borrow_slot(h) {
        Some(mut slot) => match slot.as_any_mut().downcast_mut::<Slot>() {
            Some((v, r)) => f(v, r),
            None => OK,
        },
        None => crate::status::ERR_HANDLE,
    })
}

#[inline(never)]
fn with_fn(h: u32, f: fn(&mut MaterialsView, &mut [f64; MAT_READOUT_COUNT]) -> i32) -> i32 {
    with_dyn(h, &mut |v, r| f(v, r))
}

#[inline(never)]
fn with_u32_fn(h: u32, a: u32, f: fn(&mut MaterialsView, u32) -> i32) -> i32 {
    with_dyn(h, &mut |v, _| f(v, a))
}

#[inline(never)]
fn with_u32_2_fn(h: u32, a: u32, b: u32, f: fn(&mut MaterialsView, u32, u32) -> i32) -> i32 {
    with_dyn(h, &mut |v, _| f(v, a, b))
}

#[inline(never)]
fn with_f64_fn(h: u32, a: f64, f: fn(&mut MaterialsView, f64) -> i32) -> i32 {
    with_dyn(h, &mut |v, _| f(v, a))
}

#[inline(never)]
fn with_f64_out(h: u32, fallback: f64, f: fn(&MaterialsView) -> f64) -> f64 {
    let mut out = fallback;
    let status = with_dyn(h, &mut |v, _| {
        out = f(v);
        OK
    });
    if status < 0 {
        fallback
    } else {
        out
    }
}

#[inline(never)]
fn with_ptr_fn(
    h: u32,
    f: fn(&mut MaterialsView, &mut [f64; MAT_READOUT_COUNT]) -> *const (),
) -> *const () {
    VIEWS.with(|t| match t.borrow_slot(h) {
        Some(mut slot) => match slot.as_any_mut().downcast_mut::<Slot>() {
            Some((v, r)) => f(v, r),
            None => core::ptr::null(),
        },
        None => core::ptr::null(),
    })
}

/// Builds a materials scene: bulb `distance` m above the spheres, `lights`
/// bulbs (1 = one tungsten bulb, 2..=8 = a coloured ring). Returns a handle
/// (never `0`).
#[no_mangle]
pub extern "C" fn render_materials_new(distance: f64, lights: u32) -> u32 {
    VIEWS.with(|t| {
        t.push(Box::new((
            MaterialsView::new(distance, lights),
            [0.0; MAT_READOUT_COUNT],
        )))
    }) as u32
}

/// Frees a materials view.
#[no_mangle]
pub extern "C" fn render_materials_free(h: u32) -> i32 {
    VIEWS.with(|t| t.free(h))
}

/// Encodes the current frame; returns its length in words.
#[no_mangle]
pub extern "C" fn render_materials_encode(h: u32, width: u32, height: u32) -> i32 {
    VIEWS.with(|t| t.encode(h, width, height))
}

/// Address of the frame [`render_materials_encode`] wrote.
#[no_mangle]
pub extern "C" fn render_materials_commands_ptr(h: u32) -> *const u32 {
    VIEWS.with(|t| t.commands_ptr(h))
}

/// Orbits the camera by degrees.
#[no_mangle]
pub extern "C" fn render_materials_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    VIEWS.with(|t| t.orbit(h, d_yaw_deg, d_pitch_deg))
}

/// Multiplies the camera distance by `factor` (clamped).
#[no_mangle]
pub extern "C" fn render_materials_zoom(h: u32, factor: f64) -> i32 {
    VIEWS.with(|t| t.zoom(h, factor))
}

/// Fills the readouts buffer; returns [`MAT_READOUT_COUNT`].
#[no_mangle]
pub extern "C" fn render_materials_readouts(h: u32) -> i32 {
    VIEWS.with(|t| t.readouts(h))
}

/// Address of the readouts [`render_materials_readouts`] filled.
#[no_mangle]
pub extern "C" fn render_materials_readouts_ptr(h: u32) -> *const f64 {
    VIEWS.with(|t| t.readouts_ptr(h))
}

/// See [`check_lights`].
#[no_mangle]
pub extern "C" fn render_materials_check_lights(n: u32) -> i32 {
    check_lights(n)
}

#[cfg(test)]
fn with_texture(h: u32, i: u32, mut f: impl FnMut(&simbiguity_render::Texture) -> i32) -> i32 {
    with_dyn(h, &mut |v, _| match v.scene.textures.get(i as usize) {
        Some(t) => f(t),
        None => crate::status::fail_index("texture", i),
    })
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn render_materials_mesh_count(h: u32) -> i32 {
    VIEWS.with(|t| t.mesh_count(h))
}

/// Address of mesh `i`'s interleaved vertices.
#[no_mangle]
pub extern "C" fn render_materials_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    VIEWS.with(|t| t.mesh_ptr(h, i, 0)).cast()
}

/// Number of `f32`s at [`render_materials_mesh_vertices_ptr`].
#[no_mangle]
pub extern "C" fn render_materials_mesh_vertices_len(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.mesh_stat(h, i, 0))
}

/// Address of mesh `i`'s interleaved UV + tangent floats.
#[no_mangle]
pub extern "C" fn render_materials_mesh_surface_ptr(h: u32, i: u32) -> *const f32 {
    VIEWS.with(|t| t.mesh_ptr(h, i, 1)).cast()
}

/// Number of `f32`s at [`render_materials_mesh_surface_ptr`] (`0` if none).
#[no_mangle]
pub extern "C" fn render_materials_mesh_surface_len(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.mesh_stat(h, i, 1))
}

/// Address of mesh `i`'s indices.
#[no_mangle]
pub extern "C" fn render_materials_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    VIEWS.with(|t| t.mesh_ptr(h, i, 2)).cast()
}

/// Number of indices at [`render_materials_mesh_indices_ptr`].
#[no_mangle]
pub extern "C" fn render_materials_mesh_indices_len(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.mesh_stat(h, i, 2))
}

/// Number of textures in the scene (e.g. the 32×32 energy-compensation LUT).
#[no_mangle]
pub extern "C" fn render_materials_texture_count(h: u32) -> i32 {
    VIEWS.with(|t| t.tex_count(h))
}

/// Width of texture `i`, texels.
#[no_mangle]
pub extern "C" fn render_materials_texture_width(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.tex_stat(h, i, 0))
}

/// Height of texture `i`, texels.
#[no_mangle]
pub extern "C" fn render_materials_texture_height(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.tex_stat(h, i, 1))
}

/// `1` if texture `i` is sRGB colour, `0` if linear data.
#[no_mangle]
pub extern "C" fn render_materials_texture_srgb(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.tex_stat(h, i, 2))
}

/// Address of texture `i`'s RGBA8 bytes.
#[no_mangle]
pub extern "C" fn render_materials_texture_pixels_ptr(h: u32, i: u32) -> *const u8 {
    VIEWS.with(|t| t.tex_ptr(h, i))
}

/// Number of bytes at [`render_materials_texture_pixels_ptr`].
#[no_mangle]
pub extern "C" fn render_materials_texture_pixels_len(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.tex_stat(h, i, 3))
}

/// Switches materials view `h` to scene preset `preset` (`0` = materials,
/// `1` = glossy metal + small lamp MIS showcase, `2` = empty sky-only scene,
/// `3` = glass of water, `4` = green bottle, `5` = frosted vs clear,
/// `6` = crystal prism, `7` = underwater TIR).
#[no_mangle]
pub extern "C" fn render_photo_scene(h: u32, preset: u32) -> i32 {
    with_u32_fn(h, preset, |v, p| {
        v.set_preset(p);
        OK
    })
}

/// Updates the interactive glass-of-water parameters `(ior, roughness, tint)`
/// on materials view `h`.
#[no_mangle]
pub extern "C" fn render_materials_set_glass(h: u32, ior: f64, roughness: f64, tint: f64) -> i32 {
    with_dyn(h, &mut |v, _| {
        v.set_glass(ior, roughness, tint);
        OK
    })
}

/// Updates the interactive metal picker (`metal_idx`, `0..=6`) and thin-film /
/// temper thickness (`thickness_nm`, `0..=400`) on materials view `h`.
#[no_mangle]
pub extern "C" fn render_materials_set_metal_film(
    h: u32,
    metal_idx: u32,
    thickness_nm: f64,
) -> i32 {
    with_dyn(h, &mut |v, _| {
        v.set_metal_film(metal_idx, thickness_nm);
        OK
    })
}

/// Starts progressive path tracing of materials view `h` at `width × height`
/// pixels. Returns [`OK`] or [`crate::status::ERR_HANDLE`].
#[no_mangle]
pub extern "C" fn render_photo_begin(h: u32, width: u32, height: u32) -> i32 {
    with_u32_2_fn(h, width, height, |v, w, ht| {
        v.photo_begin(w, ht);
        OK
    })
}

/// Advances the active reference photo of view `h` within `budget_ms` ms.
/// Returns the number of tiles traced, or a negative error code.
#[no_mangle]
pub extern "C" fn render_photo_step(h: u32, budget_ms: f64) -> i32 {
    with_f64_fn(h, budget_ms, |v, b| match v.photo_step(b) {
        Some(tiles) => tiles as i32,
        None => crate::status::fail_str(ERR_INDEX, "photo has not been started"),
    })
}

/// Fractional samples-per-pixel accumulated by view `h`'s active photo,
/// or `-1.0` if the handle is invalid or no photo was started.
#[no_mangle]
pub extern "C" fn render_photo_progress(h: u32) -> f64 {
    with_f64_out(h, -1.0, |v| v.photo_progress().unwrap_or(-1.0))
}

/// Address of the RGBA8 pixel buffer written by [`render_photo_step`], or
/// null if invalid or not started.
#[no_mangle]
pub extern "C" fn render_photo_pixels_ptr(h: u32) -> *const u8 {
    with_ptr_fn(h, |v, _| match v.photo_pixels() {
        Some(px) => px.as_ptr().cast(),
        None => core::ptr::null(),
    })
    .cast()
}

/// Length in bytes (`width × height × 4`) of the buffer at
/// [`render_photo_pixels_ptr`], or a negative error code.
#[no_mangle]
pub extern "C" fn render_photo_pixels_len(h: u32) -> i32 {
    with_fn(h, |v, _| match v.photo_pixels() {
        Some(px) => px.len() as i32,
        None => crate::status::fail_str(ERR_INDEX, "photo has not been started"),
    })
}

/// Packs the active materials scene's [`TraceScene`] into a deterministic
/// `WGPT` binary buffer for WebGPU compute path tracing (with hero-wavelength
/// spectral mode enabled) and returns its byte length, or [`crate::status::ERR_HANDLE`].
#[no_mangle]
pub extern "C" fn render_materials_trace_scene_pack(h: u32) -> i32 {
    with_fn(h, |v, _| {
        let mut trace = TraceScene::from_scene(&v.scene);
        trace.spectral = SpectralMode::Hero;
        trace.fixed_wavelength_nm = v.probe_wavelength_nm;
        v.trace_pack = pack_trace_scene(&v.scene, &trace);
        v.trace_pack.len() as i32
    })
}

/// Pointer to the packed `WGPT` buffer produced by
/// [`render_materials_trace_scene_pack`], or null if invalid / not packed.
#[no_mangle]
pub extern "C" fn render_materials_trace_scene_pack_ptr(h: u32) -> *const u8 {
    with_ptr_fn(h, |v, _| {
        if v.trace_pack.is_empty() {
            core::ptr::null()
        } else {
            v.trace_pack.as_ptr().cast()
        }
    })
    .cast()
}

/// Byte length of the packed `WGPT` buffer at
/// [`render_materials_trace_scene_pack_ptr`], or [`ERR_INDEX`] if not packed.
#[no_mangle]
pub extern "C" fn render_materials_trace_scene_pack_len(h: u32) -> i32 {
    with_fn(h, |v, _| {
        if v.trace_pack.is_empty() {
            crate::status::fail_str(ERR_INDEX, "trace scene not packed")
        } else {
            v.trace_pack.len() as i32
        }
    })
}

/// Packs the 28-float camera and environment uniform slice for WebGPU Photo
/// Mode on materials handle `h` at `width × height` pixels.
#[no_mangle]
pub extern "C" fn render_materials_trace_camera(h: u32, width: u32, height: u32) -> i32 {
    with_u32_2_fn(h, width, height, |v, w, ht| {
        let aspect = f64::from(w.max(1)) / f64::from(ht.max(1));
        crate::status::fill_trace_camera(
            &v.scene,
            v.camera.eye(),
            v.camera.view_projection(aspect),
            &mut v.trace_camera,
        )
    })
}

/// Pointer to the 28 `f32` camera/environment scalars filled by
/// [`render_materials_trace_camera`], or null if invalid.
#[no_mangle]
pub extern "C" fn render_materials_trace_camera_ptr(h: u32) -> *const f32 {
    with_ptr_fn(h, |v, _| v.trace_camera.as_ptr().cast()).cast()
}

/// Evaluates one frame of the materials view's automatic Photo Mode stillness
/// gate (`0` = moving, `1` = settling, `2` = ready), or `ERR_HANDLE`.
#[no_mangle]
pub extern "C" fn render_materials_photo_still(h: u32) -> i32 {
    with_fn(h, |v, _| v.observe_photo_still().code())
}

/// Runs `f` on live materials handle `h`, returning `0` if invalid.
pub(crate) fn fingerprint_with(h: u32, f: fn(&MaterialsView) -> u64) -> u64 {
    let mut out = 0u64;
    with_dyn(h, &mut |v, _| {
        out = f(v);
        OK
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::{last_error, ERR_HANDLE};
    use simbiguity_render::Command;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    /// An 800 lm bulb shines Φ / 4π ≈ 63.66 candela in every direction,
    /// and a surface facing it 1 m away receives I / d² ≈ 63.66 lux: the
    /// two numbers the page shows under the picture.
    #[test]
    fn readouts_at_one_metre_match_hand_calculation() {
        let v = MaterialsView::new(1.0, 1);
        let r = v.readouts();
        let cd = 800.0 / (4.0 * core::f64::consts::PI);
        assert_eq!(r[0], 1.0);
        assert_eq!(r[1], 800.0);
        assert!(close(r[2], cd, 1e-9), "candela {}", r[2]);
        assert!(close(r[3], cd, 1e-9), "lux {}", r[3]);
        assert_eq!(r[4], crate::materials_scene::EV100);
    }

    /// Moving the bulb from 1 m to 2 m keeps its candela but quarters the
    /// lux (63.66 → 15.92): the inverse-square law, read off the page.
    #[test]
    fn readouts_at_two_metres_are_a_quarter() {
        let near = MaterialsView::new(1.0, 1).readouts();
        let far = MaterialsView::new(2.0, 1).readouts();
        assert_eq!(near[2], far[2]);
        assert!(close(far[3] / near[3], 0.25, 1e-12));
        assert!(close(far[3], 15.915, 1e-3));
    }

    /// Eight lights fit in one PBR draw, so the check accepts them.
    #[test]
    fn eight_lights_are_accepted() {
        assert_eq!(check_lights(8), OK);
        assert_eq!(check_lights(1), OK);
    }

    /// A ninth light is refused with its own error code and a sentence a
    /// learner can read, not the decoder's internal debug text.
    #[test]
    fn ninth_light_is_refused_in_plain_words() {
        assert_eq!(check_lights(9), ERR_TOO_MANY_LIGHTS);
        assert_eq!(
            last_error(),
            "a frame may carry at most 8 lights; this one had 9"
        );
    }

    /// Any other decoder failure still says what went wrong, so a bug in
    /// the light encoding is never reported as "too many lights".
    #[test]
    fn other_refusals_name_the_decoder_error() {
        let msg = light_refusal(&DecodeError::Truncated);
        assert!(msg.contains("Truncated"), "{msg}");
        assert!(!msg.contains("at most"), "{msg}");
    }

    /// The bridge round trip: make a view, encode a frame, read its
    /// readouts and meshes, then free it. A freed or never-issued handle is
    /// refused with `ERR_HANDLE` instead of touching memory.
    #[test]
    fn bridge_round_trip_and_bad_handles() {
        let h = render_materials_new(1.0, 8);
        assert!(h > 0);
        assert!(render_materials_encode(h, 64, 48) > 2);
        assert!(!render_materials_commands_ptr(h).is_null());
        assert_eq!(render_materials_readouts(h), MAT_READOUT_COUNT as i32);
        assert!(!render_materials_readouts_ptr(h).is_null());
        assert_eq!(render_materials_mesh_count(h), 3);
        assert!(render_materials_mesh_vertices_len(h, 0) > 0);
        assert!(render_materials_mesh_indices_len(h, 0) > 0);
        assert_eq!(render_materials_mesh_vertices_len(h, 99), ERR_INDEX);
        assert_eq!(render_materials_orbit(h, 10.0, 5.0), OK);
        assert_eq!(render_materials_zoom(h, 1.1), OK);
        assert_eq!(render_materials_free(h), OK);
        assert_eq!(render_materials_free(h), ERR_HANDLE);
        assert_eq!(render_materials_encode(h, 64, 48), ERR_HANDLE);
        assert_eq!(render_materials_readouts(0), ERR_HANDLE);
        assert!(render_materials_commands_ptr(0).is_null());
    }

    /// The page asks the bridge, not the Rust function, whether a light
    /// count will fit. Zero, one and eight lights are all accepted (the
    /// shader's array holds up to eight); nine and twenty are refused with
    /// `ERR_TOO_MANY_LIGHTS` and a sentence that names the real count.
    #[test]
    fn the_light_check_export_accepts_up_to_eight() {
        for n in [0, 1, 8] {
            assert_eq!(render_materials_check_lights(n), OK, "{n} lights");
        }
        assert_eq!(render_materials_check_lights(9), ERR_TOO_MANY_LIGHTS);
        assert_eq!(
            last_error(),
            "a frame may carry at most 8 lights; this one had 9"
        );
        assert_eq!(render_materials_check_lights(20), ERR_TOO_MANY_LIGHTS);
        assert_eq!(
            last_error(),
            "a frame may carry at most 8 lights; this one had 20"
        );
    }

    /// The page uploads every mesh by reading its vertices and indices
    /// straight out of WASM linear memory. Read through the pointer and
    /// length exports, each mesh must be exactly the mesh the view holds,
    /// its vertex floats must come in whole vertices (six floats: position
    /// and normal), and every index must name a vertex that exists, or the
    /// GPU would draw garbage. A mesh or view that is not there gives a
    /// null pointer instead of an address.
    #[test]
    fn mesh_buffers_read_through_linear_memory_match_the_scene() {
        let h = render_materials_new(1.0, 1);
        let count = render_materials_mesh_count(h);
        assert_eq!(count, 3);
        for i in 0..count as u32 {
            let nv = render_materials_mesh_vertices_len(h, i) as usize;
            let ni = render_materials_mesh_indices_len(h, i) as usize;
            // SAFETY: the view is alive and mesh `i` holds `nv` floats and
            // `ni` indices, as the length exports just reported.
            let (verts, idx) = unsafe {
                (
                    core::slice::from_raw_parts(render_materials_mesh_vertices_ptr(h, i), nv),
                    core::slice::from_raw_parts(render_materials_mesh_indices_ptr(h, i), ni),
                )
            };
            let stride = simbiguity_render::mesh::VERTEX_STRIDE;
            assert_eq!(nv % stride, 0, "mesh {i}");
            assert_eq!(ni % 3, 0, "mesh {i}");
            assert!(idx.iter().all(|&k| (k as usize) < nv / stride), "mesh {i}");
            with(h, |v, _| {
                let m = &v.scene.meshes[i as usize];
                assert_eq!(verts, m.vertices.as_slice(), "mesh {i}");
                assert_eq!(idx, m.indices.as_slice(), "mesh {i}");
                OK
            });
        }
        assert!(render_materials_mesh_vertices_ptr(h, 99).is_null());
        assert!(render_materials_mesh_indices_ptr(h, 99).is_null());
        assert_eq!(render_materials_free(h), OK);
        assert!(render_materials_mesh_vertices_ptr(h, 0).is_null());
        assert!(render_materials_mesh_indices_ptr(h, 0).is_null());
    }

    /// Native round trip through the photo exports: preset switching, begin,
    /// progressive step, fractional progress, RGBA8 pixel buffer, and clean
    /// error codes for unstarted photos or invalid handles.
    #[test]
    fn photo_exports_round_trip_and_handle_errors() {
        let h = render_materials_new(1.0, 1);
        assert_eq!(render_photo_step(h, 4.0), ERR_INDEX);
        assert_eq!(render_photo_pixels_len(h), ERR_INDEX);
        assert!(render_photo_pixels_ptr(h).is_null());
        assert_eq!(render_photo_progress(h), -1.0);

        assert_eq!(render_photo_scene(h, PRESET_SKY), OK);
        assert_eq!(render_photo_begin(h, 16, 16), OK);
        assert_eq!(render_photo_pixels_len(h), 16 * 16 * 4);
        assert!(!render_photo_pixels_ptr(h).is_null());
        assert_eq!(render_photo_progress(h), 0.0);

        let tiles = render_photo_step(h, 10.0);
        assert!(tiles >= 1, "expected at least 1 tile, got {tiles}");
        assert!(render_photo_progress(h) > 0.0);

        // Switching presets clears the active photo and installs the MIS scene.
        assert_eq!(render_photo_scene(h, PRESET_MIS), OK);
        assert_eq!(render_photo_progress(h), -1.0);
        assert_eq!(render_photo_begin(h, 16, 16), OK);
        assert!(render_photo_step(h, 10.0) >= 1);

        assert_eq!(render_materials_free(h), OK);
        assert_eq!(render_photo_begin(h, 16, 16), ERR_HANDLE);
        assert_eq!(render_photo_scene(h, PRESET_MATERIALS), ERR_HANDLE);
        assert_eq!(render_photo_progress(h), -1.0);
    }

    /// Sky-only preset produces a uniform image matching the tone-mapped sky
    /// colour across all pixels, and the MIS preset includes a glossy metal
    /// sphere with a bright lamp.
    #[test]
    fn photo_presets_produce_expected_scenes_and_sky_pixels() {
        let mis = photo_preset_scene(PRESET_MIS, 1.0, 1);
        assert_eq!(mis.lights.len(), 1);
        assert!(mis.nodes.len() >= 4);

        let h = render_materials_new(1.0, 1);
        assert_eq!(render_photo_scene(h, PRESET_SKY), OK);
        assert_eq!(render_photo_begin(h, 8, 8), OK);
        while render_photo_progress(h) < 8.0 {
            assert!(render_photo_step(h, 10.0) >= 1);
        }
        let len = render_photo_pixels_len(h) as usize;
        // SAFETY: view `h` is alive and holds an `8 × 8 × 4` RGBA8 photo buffer.
        let px = unsafe { core::slice::from_raw_parts(render_photo_pixels_ptr(h), len) };
        // Accumulate >= 8 hero-spectral spp so every pixel averages across the
        // spectrum even under slow instrumented builds (1 spp can draw green).
        let mut r_sum = 0u32;
        for chunk in px.chunks_exact(4) {
            assert_eq!(chunk[3], 255);
            assert!(
                chunk[0] > 0 && chunk[0] < 255,
                "sky should be visible mid-tone, got {chunk:?}"
            );
            r_sum += u32::from(chunk[0]);
        }
        let mean_r = r_sum / (px.len() / 4) as u32;
        assert!(
            (40..=220).contains(&mean_r),
            "unexpected sky mean red {mean_r}"
        );
        assert_eq!(render_materials_free(h), OK);
    }

    /// Direct `MaterialsView` photo methods (`set_preset`, `photo_begin`,
    /// `photo_step`, `photo_progress`, `photo_pixels`) work identically to the
    /// C-ABI exports and reset the photo buffer when switching presets.
    #[test]
    fn materials_view_photo_methods_work_directly() {
        let mut v = MaterialsView::new(1.0, 1);
        assert!(v.photo_progress().is_none());
        assert!(v.photo_pixels().is_none());

        v.set_preset(PRESET_SKY);
        assert_eq!(v.preset, PRESET_SKY);
        v.photo_begin(8, 8);
        assert_eq!(v.photo_progress(), Some(0.0));
        assert_eq!(v.photo_pixels().map(<[u8]>::len), Some(8 * 8 * 4));

        assert!(v.photo_step(10.0).unwrap_or(0) >= 1);
        assert!(v.photo_progress().unwrap_or(0.0) > 0.0);

        v.set_preset(PRESET_MIS);
        assert!(v.photo_progress().is_none());
        assert!(v.photo_pixels().is_none());
    }

    /// All five glass & water presets encode valid command buffers with the
    /// transmission program, and `render_materials_set_glass` updates the live
    /// glass-of-water material parameters in place.
    #[test]
    fn glass_presets_and_set_glass_export_encode_transmission() {
        let h = render_materials_new(1.0, 1);
        for preset in [
            PRESET_GLASS,
            PRESET_BOTTLE,
            PRESET_FROSTED,
            PRESET_PRISM,
            PRESET_UNDERWATER,
        ] {
            assert_eq!(render_photo_scene(h, preset), OK);
            let len = render_materials_encode(h, 320, 200);
            assert!(len > 2, "preset {preset} encoded empty buffer");
            let words = unsafe {
                core::slice::from_raw_parts(render_materials_commands_ptr(h), len as usize)
            };
            let cmds = CommandBuffer::decode(words).expect("valid command buffer");
            assert!(
                cmds.contains(&Command::SetProgram(
                    simbiguity_render::Program::Transmission
                )),
                "preset {preset} did not emit Transmission program"
            );
        }
        assert_eq!(render_photo_scene(h, PRESET_GLASS), OK);
        assert_eq!(render_materials_set_glass(h, 1.52, 0.35, 0.7), OK);
        let len = render_materials_encode(h, 320, 200);
        assert!(len > 2);
        assert_eq!(render_materials_free(h), OK);
        assert_eq!(render_materials_set_glass(h, 1.5, 0.1, 0.2), ERR_HANDLE);

        // Direct Rust view methods and scene builder.
        let mut direct = MaterialsView::new(1.0, 1);
        direct.set_preset(PRESET_GLASS);
        direct.set_glass(1.62, 0.25, 0.6);
        let built = photo_preset_scene_with_glass(PRESET_GLASS, 1.0, 1, 1.62, 0.25, 0.6);
        assert!(built
            .nodes
            .iter()
            .any(|n| (n.material.ior - 1.62).abs() < 1e-5));
    }

    /// All four spectral metal & thin-film presets encode valid command buffers
    /// containing `BindFresnelLut`, and `render_materials_set_metal_film`
    /// updates thickness and metal selection in place.
    #[test]
    fn metal_and_thin_film_presets_encode_fresnel_lut_commands() {
        let h = render_materials_new(1.0, 1);
        for preset in [
            PRESET_METALS,
            PRESET_TEMPER,
            PRESET_THINFILM,
            PRESET_TARNISH,
        ] {
            assert_eq!(render_photo_scene(h, preset), OK);
            let len = render_materials_encode(h, 320, 200);
            assert!(len > 2, "preset {preset} encoded empty buffer");
            let words = unsafe {
                core::slice::from_raw_parts(render_materials_commands_ptr(h), len as usize)
            };
            let cmds = CommandBuffer::decode(words).expect("valid command buffer");
            assert!(
                cmds.iter().any(|c| matches!(c, Command::BindFresnelLut(_))),
                "preset {preset} did not emit BindFresnelLut"
            );
        }
        assert_eq!(render_photo_scene(h, PRESET_TEMPER), OK);
        assert_eq!(render_materials_set_metal_film(h, 0, 22.0), OK);
        assert_eq!(render_materials_set_metal_film(h, 0, 52.0), OK);
        assert_eq!(render_materials_free(h), OK);
        assert_eq!(render_materials_set_metal_film(h, 0, 22.0), ERR_HANDLE);

        let mut direct = MaterialsView::new(1.0, 1);
        direct.set_preset(PRESET_TEMPER);
        direct.set_metal_film(0, 52.0);
        assert_eq!(direct.metal_index, 0);
        assert!((direct.film_thickness_nm - 52.0).abs() < 1e-4);
    }

    /// Mesh surface and texture C ABI exports (plus `with_texture`) expose
    /// valid lengths, dimensions, and non-null pointers for the multiscatter
    /// LUT scene, and return error codes / null pointers for bad indices or
    /// freed handles.
    #[test]
    fn materials_surface_and_texture_exports_and_fallbacks() {
        let h = render_materials_new(1.0, 1);
        assert!(h > 0);
        assert_eq!(render_photo_scene(h, PRESET_MULTISCATTER), OK);

        let mc = render_materials_mesh_count(h);
        assert!(mc > 0);
        for i in 0..mc as u32 {
            assert!(render_materials_mesh_surface_len(h, i) >= 0);
            assert!(!render_materials_mesh_surface_ptr(h, i).is_null());
        }
        let oob_m = mc as u32;
        assert_eq!(render_materials_mesh_surface_len(h, oob_m), ERR_INDEX);
        assert!(render_materials_mesh_surface_ptr(h, oob_m).is_null());

        let tc = render_materials_texture_count(h);
        assert!(tc > 0);
        for i in 0..tc as u32 {
            let w = render_materials_texture_width(h, i);
            let ht = render_materials_texture_height(h, i);
            let srgb = render_materials_texture_srgb(h, i);
            let plen = render_materials_texture_pixels_len(h, i);
            assert!(w > 0 && ht > 0);
            assert!(srgb == 0 || srgb == 1);
            assert_eq!(plen, w * ht * 4);
            assert!(!render_materials_texture_pixels_ptr(h, i).is_null());
        }
        assert_eq!(
            with_texture(h, 0, |t| t.width as i32),
            render_materials_texture_width(h, 0)
        );
        let oob_t = tc as u32;
        assert_eq!(with_texture(h, oob_t, |t| t.width as i32), ERR_INDEX);
        assert_eq!(render_materials_texture_width(h, oob_t), ERR_INDEX);
        assert_eq!(render_materials_texture_height(h, oob_t), ERR_INDEX);
        assert_eq!(render_materials_texture_srgb(h, oob_t), ERR_INDEX);
        assert_eq!(render_materials_texture_pixels_len(h, oob_t), ERR_INDEX);
        assert!(render_materials_texture_pixels_ptr(h, oob_t).is_null());

        assert_eq!(render_materials_free(h), OK);
        assert_eq!(render_materials_mesh_surface_len(h, 0), ERR_HANDLE);
        assert!(render_materials_mesh_surface_ptr(h, 0).is_null());
        assert_eq!(render_materials_texture_count(h), ERR_HANDLE);
        assert_eq!(with_texture(h, 0, |t| t.width as i32), ERR_HANDLE);
        assert_eq!(render_materials_texture_width(h, 0), ERR_HANDLE);
        assert_eq!(render_materials_texture_height(h, 0), ERR_HANDLE);
        assert_eq!(render_materials_texture_srgb(h, 0), ERR_HANDLE);
        assert_eq!(render_materials_texture_pixels_len(h, 0), ERR_HANDLE);
        assert!(render_materials_texture_pixels_ptr(h, 0).is_null());
    }

    /// Verifies materials trace scene pack and camera exports produce deterministic WGPT bytes and guard errors.
    #[test]
    fn materials_trace_pack_and_camera_exports() {
        let h = render_materials_new(1.0, 1);
        assert!(h > 0);
        assert_eq!(render_materials_trace_scene_pack_len(h), ERR_INDEX);
        assert!(render_materials_trace_scene_pack_ptr(h).is_null());

        let len1 = render_materials_trace_scene_pack(h);
        assert!(len1 > 80);
        assert_eq!(render_materials_trace_scene_pack_len(h), len1);
        let p1 = render_materials_trace_scene_pack_ptr(h);
        assert!(!p1.is_null());
        let b1 = unsafe { core::slice::from_raw_parts(p1, len1 as usize) }.to_vec();
        assert_eq!(
            u32::from_le_bytes(b1[0..4].try_into().unwrap()),
            simbiguity_render::trace::WGPT_MAGIC
        );

        let len2 = render_materials_trace_scene_pack(h);
        assert_eq!(len1, len2);
        let b2 = unsafe {
            core::slice::from_raw_parts(render_materials_trace_scene_pack_ptr(h), len2 as usize)
        };
        assert_eq!(b1.as_slice(), b2);

        let cam_len = render_materials_trace_camera(h, 64, 40);
        assert_eq!(
            cam_len,
            simbiguity_render::trace::GPU_CAMERA_UNIFORM_FLOATS as i32
        );
        assert!(!render_materials_trace_camera_ptr(h).is_null());

        assert_eq!(render_materials_free(h), OK);
        assert_eq!(render_materials_trace_scene_pack(h), ERR_HANDLE);
        assert_eq!(render_materials_trace_scene_pack_len(h), ERR_HANDLE);
        assert!(render_materials_trace_scene_pack_ptr(h).is_null());
        assert_eq!(render_materials_trace_camera(h, 64, 40), ERR_HANDLE);
        assert!(render_materials_trace_camera_ptr(h).is_null());
    }

    /// Materials photo stillness gate reaches Ready after 12 frames and drops
    /// to Moving on camera orbit or preset/glass/metal edits.
    #[test]
    fn materials_photo_still_tracks_camera_and_scene_edits() {
        use simbiguity_render::trace::PHOTO_SETTLE_FRAMES;

        let h = render_materials_new(1.0, 1);
        assert!(h > 0);
        for _ in 1..PHOTO_SETTLE_FRAMES {
            assert_eq!(render_materials_photo_still(h), 1);
        }
        assert_eq!(render_materials_photo_still(h), 2);
        assert_eq!(render_materials_orbit(h, 10.0, 0.0), OK);
        assert_eq!(render_materials_photo_still(h), 0);

        for _ in 0..PHOTO_SETTLE_FRAMES {
            render_materials_photo_still(h);
        }
        assert_eq!(render_materials_photo_still(h), 2);
        assert_eq!(render_photo_scene(h, 3), OK);
        assert_eq!(render_materials_photo_still(h), 0);

        for _ in 0..PHOTO_SETTLE_FRAMES {
            render_materials_photo_still(h);
        }
        assert_eq!(render_materials_photo_still(h), 2);
        assert_eq!(render_materials_set_glass(h, 1.5, 0.05, 0.2), OK);
        assert_eq!(render_materials_photo_still(h), 0);

        assert_eq!(render_materials_free(h), OK);
        assert_eq!(render_materials_photo_still(h), ERR_HANDLE);
    }
}
