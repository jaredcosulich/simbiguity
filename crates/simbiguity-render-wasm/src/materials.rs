//! The materials demo's browser bridge: rough wood, polished brass and
//! plaster under real light bulbs, exposed like a camera would expose them.
//! The scene itself is built in [`crate::materials_scene`].
//!
//! Exports (`render_materials_*`) follow the same rules as the circuit view: plain
//! numbers in, status codes out, bulk data through linear memory.

use std::cell::RefCell;
use std::string::String;
use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_render::brdf::{illuminance, point_candela, spot_candela};
use simbiguity_render::commands::LIGHT_STRIDE;
use simbiguity_render::{
    encode_frame, Command, CommandBuffer, DecodeError, FrameBuf, LightSource, Mesh, OrbitCamera,
    PhotoRenderer, Scene, Texture, TraceScene, MAX_LIGHTS,
};

use crate::materials_camera::camera_for_preset;
pub use crate::materials_scene::{
    aniso_scene, area_lights_scene, backlit_skin_scene, brass_tarnish_scene, candle_scene,
    clearcoat_scene, marble_bust_scene, materials_scene, metal_temper_scene, metals_scene,
    milk_vs_water_scene, mis_scene, multiscatter_scene, photo_preset_scene,
    photo_preset_scene_with_glass, sheen_scene, sky_brass_scene, sky_scene, thin_film_scene,
    DEFAULT_FILM_THICKNESS_NM, DEFAULT_GLASS_IOR, DEFAULT_GLASS_ROUGHNESS, DEFAULT_GLASS_TINT,
    DEFAULT_METAL_INDEX, PRESET_ANISO, PRESET_AREA_LIGHTS, PRESET_BACKLIT, PRESET_BOTTLE,
    PRESET_CANDLE, PRESET_CLEARCOAT, PRESET_FROSTED, PRESET_GLASS, PRESET_MARBLE, PRESET_MATERIALS,
    PRESET_METALS, PRESET_MILK, PRESET_MIS, PRESET_MULTISCATTER, PRESET_PRISM, PRESET_SHEEN,
    PRESET_SKY, PRESET_SKY_BRASS, PRESET_TARNISH, PRESET_TEMPER, PRESET_THINFILM,
    PRESET_UNDERWATER, TEMPER_MAX_THICKNESS_NM,
};
use crate::status::{fail, ERR_HANDLE, ERR_INDEX, OK};

/// Error code for a ninth light.
pub const ERR_TOO_MANY_LIGHTS: i32 = -6;

/// Values `render_materials_readouts` reports, in order.
pub const MAT_READOUT_COUNT: usize = 5;

/// One materials scene and its frame buffers.
#[derive(Debug, Clone)]
pub struct MaterialsView {
    /// The scene.
    pub scene: Scene,
    /// The camera.
    pub camera: OrbitCamera,
    /// How far above the spheres the bulb hangs, metres.
    pub distance: f64,
    /// Number of lights requested when built.
    pub lights: u32,
    /// Active scene preset (`0` = materials, `1` = glossy MIS, `2` = sky,
    /// `3` = glass of water, `4` = green bottle, `5` = frosted vs clear,
    /// `6` = prism, `7` = underwater).
    pub preset: u32,
    /// Glass-of-water index of refraction slider (`1.0..=2.5`).
    pub glass_ior: f64,
    /// Glass-of-water roughness slider (`0.0..=1.0`).
    pub glass_roughness: f64,
    /// Glass-of-water absorption tint slider (`0.0..=1.0`).
    pub glass_tint: f64,
    /// Selected catalog metal index (`0..=6`) for [`PRESET_TEMPER`].
    pub metal_index: u32,
    /// Interactive thin-film / temper oxide thickness (`0..=400 nm`) for [`PRESET_TEMPER`].
    pub film_thickness_nm: f64,
    buf: FrameBuf,
    out: CommandBuffer,
    photo: Option<PhotoRenderer>,
}

impl MaterialsView {
    /// A view of [`materials_scene`] from the front.
    pub fn new(distance: f64, lights: u32) -> MaterialsView {
        MaterialsView {
            scene: materials_scene(distance, lights),
            camera: camera_for_preset(PRESET_MATERIALS),
            distance,
            lights,
            preset: PRESET_MATERIALS,
            glass_ior: DEFAULT_GLASS_IOR,
            glass_roughness: DEFAULT_GLASS_ROUGHNESS,
            glass_tint: DEFAULT_GLASS_TINT,
            metal_index: DEFAULT_METAL_INDEX,
            film_thickness_nm: DEFAULT_FILM_THICKNESS_NM,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            photo: None,
        }
    }

    /// Switches the active scene preset and clears any in-progress reference photo.
    pub fn set_preset(&mut self, preset: u32) {
        self.preset = preset;
        self.camera = camera_for_preset(preset);
        self.scene = if preset == PRESET_TEMPER {
            metal_temper_scene(self.metal_index, self.film_thickness_nm)
        } else {
            photo_preset_scene_with_glass(
                preset,
                self.distance,
                self.lights,
                self.glass_ior,
                self.glass_roughness,
                self.glass_tint,
            )
        };
        self.photo = None;
    }

    /// Updates the interactive metal picker (`metal_idx` into `METALS`) and
    /// thin-film thickness (`0..=400 nm`) for [`PRESET_TEMPER`]. When only
    /// thickness changes, updates the coated sphere's `film_thickness_nm` in
    /// place without re-baking the LUT.
    pub fn set_metal_film(&mut self, metal_idx: u32, thickness_nm: f64) {
        let clamped_idx = metal_idx.min(6);
        let clamped_d = thickness_nm.clamp(0.0, TEMPER_MAX_THICKNESS_NM);
        let metal_changed = self.metal_index != clamped_idx;
        self.metal_index = clamped_idx;
        self.film_thickness_nm = clamped_d;
        if self.preset == PRESET_TEMPER {
            if metal_changed {
                self.scene = metal_temper_scene(self.metal_index, self.film_thickness_nm);
            } else if let Some(node) = self.scene.nodes.get_mut(2) {
                node.material.film_thickness_nm = clamped_d as f32;
            }
            self.photo = None;
        }
    }

    /// Updates the interactive glass-of-water parameters `(ior, roughness, tint)`
    /// and rebuilds the scene when [`PRESET_GLASS`] is active.
    pub fn set_glass(&mut self, ior: f64, roughness: f64, tint: f64) {
        self.glass_ior = ior.clamp(1.0, 2.5);
        self.glass_roughness = roughness.clamp(0.0, 1.0);
        self.glass_tint = tint.clamp(0.0, 1.0);
        if self.preset == PRESET_GLASS {
            self.scene = photo_preset_scene_with_glass(
                PRESET_GLASS,
                self.distance,
                self.lights,
                self.glass_ior,
                self.glass_roughness,
                self.glass_tint,
            );
            self.photo = None;
        }
    }

    /// Starts (or restarts) a progressive reference photo of the current view
    /// at `width × height` pixels.
    pub fn photo_begin(&mut self, width: u32, height: u32) {
        let trace = TraceScene::from_scene(&self.scene);
        self.photo = Some(PhotoRenderer::new(trace, &self.camera, width, height));
    }

    /// Traces tiles of the active reference photo within `budget_ms` ms.
    /// Returns the number of tiles traced, or `None` if no photo was started.
    pub fn photo_step(&mut self, budget_ms: f64) -> Option<usize> {
        let photo = self.photo.as_mut()?;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let limit_ms = budget_ms.clamp(0.1, 1000.0) * 0.85;
            let start = std::time::Instant::now();
            Some(photo.step_until(|| start.elapsed().as_secs_f64() * 1000.0 < limit_ms))
        }
        #[cfg(target_arch = "wasm32")]
        {
            let tiles = ((budget_ms.max(0.0) * 1.5) as usize).clamp(1, 64);
            Some(photo.step_tiles(tiles))
        }
    }

    /// Fractional samples-per-pixel accumulated so far, or `None` if inactive.
    pub fn photo_progress(&self) -> Option<f64> {
        self.photo.as_ref().map(PhotoRenderer::progress)
    }

    /// Current tone-mapped RGBA8 photo pixels, or `None` if inactive.
    pub fn photo_pixels(&self) -> Option<&[u8]> {
        self.photo.as_ref().map(PhotoRenderer::pixels)
    }

    /// Encodes one frame; returns its words.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        encode_frame(
            &self.scene,
            &self.camera,
            width,
            height,
            &mut self.buf,
            &mut self.out,
        );
        self.out.words()
    }

    /// The numbers the page shows: `[lights, lumens of the first light,
    /// its candela, lux it puts on a surface facing it `distance` metres
    /// away, EV₁₀₀]`.
    pub fn readouts(&self) -> [f64; MAT_READOUT_COUNT] {
        let first = self.scene.lights.first().copied();
        let (lumens, candela, lux) = match first {
            Some(
                l @ LightSource::Point {
                    position, lumens, ..
                },
            ) => {
                let below = position - Vec3::new(0.0, self.distance, 0.0);
                (
                    lumens,
                    point_candela(lumens),
                    illuminance(&l, below, Vec3::Y),
                )
            }
            Some(
                l @ LightSource::Spot {
                    position,
                    direction,
                    lumens,
                    outer,
                    ..
                },
            ) => {
                let target = position + direction * self.distance;
                (
                    lumens,
                    spot_candela(lumens, outer),
                    illuminance(&l, target, -direction),
                )
            }
            Some(
                l @ LightSource::Area {
                    position, lumens, ..
                },
            ) => {
                let below = position - Vec3::new(0.0, self.distance, 0.0);
                (
                    lumens,
                    point_candela(lumens),
                    illuminance(&l, below, Vec3::Y),
                )
            }
            _ => (0.0, 0.0, 0.0),
        };
        [
            self.scene.lights.len() as f64,
            lumens,
            candela,
            lux,
            self.scene.ev100,
        ]
    }
}

/// Encodes a `SetLights` command with `n` lights and decodes it again, the
/// way any backend would: `OK` up to [`MAX_LIGHTS`], otherwise
/// [`ERR_TOO_MANY_LIGHTS`] with the decoder's reason as the last error.
pub fn check_lights(n: u32) -> i32 {
    let mut b = CommandBuffer::new();
    b.push(&Command::SetLights(std::vec![
        [0.0; LIGHT_STRIDE];
        n as usize
    ]));
    match CommandBuffer::decode(b.words()) {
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
            std::format!("a frame may carry at most {MAX_LIGHTS} lights; this one had {count}")
        }
        other => std::format!("the decoder refused the light array: {other:?}"),
    }
}

/// A live view and the readouts buffer `render_materials_readouts` fills for it.
type Slot = (MaterialsView, [f64; MAT_READOUT_COUNT]);

thread_local! {
    static VIEWS: RefCell<Vec<Option<Slot>>> = const { RefCell::new(Vec::new()) };
}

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
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get_mut(i))
            .and_then(Option::as_mut)
        {
            Some((v, r)) => f(v, r),
            None => crate::status::fail_handle("materials", h),
        }
    })
}

/// Builds a materials scene: bulb `distance` m above the spheres, `lights`
/// bulbs (1 = one tungsten bulb, 2..=8 = a coloured ring). Returns a handle
/// (never `0`).
#[no_mangle]
pub extern "C" fn render_materials_new(distance: f64, lights: u32) -> u32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        t.push(Some((
            MaterialsView::new(distance, lights),
            [0.0; MAT_READOUT_COUNT],
        )));
        t.len() as u32
    })
}

/// Frees a materials view.
#[no_mangle]
pub extern "C" fn render_materials_free(h: u32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize).checked_sub(1).and_then(|i| t.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => fail(
                ERR_HANDLE,
                std::format!("no materials view with handle {h}"),
            ),
        }
    })
}

/// Encodes the current frame; returns its length in words.
#[no_mangle]
pub extern "C" fn render_materials_encode(h: u32, width: u32, height: u32) -> i32 {
    with(h, |v, _| v.encode(width, height).len() as i32)
}

/// Address of the frame [`render_materials_encode`] wrote.
#[no_mangle]
pub extern "C" fn render_materials_commands_ptr(h: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with(h, |v, _| {
        ptr = v.out.words().as_ptr();
        OK
    });
    ptr
}

/// Orbits the camera by degrees.
#[no_mangle]
pub extern "C" fn render_materials_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    with(h, |v, _| {
        v.camera
            .orbit(d_yaw_deg.to_radians(), d_pitch_deg.to_radians());
        OK
    })
}

/// Multiplies the camera distance by `factor` (clamped).
#[no_mangle]
pub extern "C" fn render_materials_zoom(h: u32, factor: f64) -> i32 {
    with(h, |v, _| {
        v.camera.zoom(factor);
        OK
    })
}

/// Fills the readouts buffer; returns [`MAT_READOUT_COUNT`].
#[no_mangle]
pub extern "C" fn render_materials_readouts(h: u32) -> i32 {
    with(h, |v, r| {
        *r = v.readouts();
        MAT_READOUT_COUNT as i32
    })
}

/// Address of the readouts [`render_materials_readouts`] filled.
#[no_mangle]
pub extern "C" fn render_materials_readouts_ptr(h: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with(h, |_, r| {
        ptr = r.as_ptr();
        OK
    });
    ptr
}

/// See [`check_lights`].
#[no_mangle]
pub extern "C" fn render_materials_check_lights(n: u32) -> i32 {
    check_lights(n)
}

fn with_mesh(h: u32, i: u32, mut f: impl FnMut(&Mesh) -> i32) -> i32 {
    with_mesh_dyn(h, i, &mut f)
}

#[inline(never)]
fn with_mesh_dyn(h: u32, i: u32, f: &mut dyn FnMut(&Mesh) -> i32) -> i32 {
    with_dyn(h, &mut |v, _| match v.scene.meshes.get(i as usize) {
        Some(m) => f(m),
        None => crate::status::fail_index("mesh", i),
    })
}

fn with_texture(h: u32, i: u32, mut f: impl FnMut(&Texture) -> i32) -> i32 {
    with_texture_dyn(h, i, &mut f)
}

#[inline(never)]
fn with_texture_dyn(h: u32, i: u32, f: &mut dyn FnMut(&Texture) -> i32) -> i32 {
    with_dyn(h, &mut |v, _| match v.scene.textures.get(i as usize) {
        Some(t) => f(t),
        None => crate::status::fail_index("texture", i),
    })
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn render_materials_mesh_count(h: u32) -> i32 {
    with(h, |v, _| v.scene.meshes.len() as i32)
}

/// Address of mesh `i`'s interleaved vertices.
#[no_mangle]
pub extern "C" fn render_materials_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.vertices.as_ptr();
        OK
    });
    ptr
}

/// Number of `f32`s at [`render_materials_mesh_vertices_ptr`].
#[no_mangle]
pub extern "C" fn render_materials_mesh_vertices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.vertices.len() as i32)
}

/// Address of mesh `i`'s interleaved UV + tangent floats.
#[no_mangle]
pub extern "C" fn render_materials_mesh_surface_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.surface.as_ptr();
        OK
    });
    ptr
}

/// Number of `f32`s at [`render_materials_mesh_surface_ptr`] (`0` if none).
#[no_mangle]
pub extern "C" fn render_materials_mesh_surface_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.surface.len() as i32)
}

/// Address of mesh `i`'s indices.
#[no_mangle]
pub extern "C" fn render_materials_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.indices.as_ptr();
        OK
    });
    ptr
}

/// Number of indices at [`render_materials_mesh_indices_ptr`].
#[no_mangle]
pub extern "C" fn render_materials_mesh_indices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.indices.len() as i32)
}

/// Number of textures in the scene (e.g. the 32×32 energy-compensation LUT).
#[no_mangle]
pub extern "C" fn render_materials_texture_count(h: u32) -> i32 {
    with(h, |v, _| v.scene.textures.len() as i32)
}

/// Width of texture `i`, texels.
#[no_mangle]
pub extern "C" fn render_materials_texture_width(h: u32, i: u32) -> i32 {
    with_texture(h, i, |t| t.width as i32)
}

/// Height of texture `i`, texels.
#[no_mangle]
pub extern "C" fn render_materials_texture_height(h: u32, i: u32) -> i32 {
    with_texture(h, i, |t| t.height as i32)
}

/// `1` if texture `i` is sRGB colour, `0` if linear data.
#[no_mangle]
pub extern "C" fn render_materials_texture_srgb(h: u32, i: u32) -> i32 {
    with_texture(h, i, |t| i32::from(t.srgb))
}

/// Address of texture `i`'s RGBA8 bytes.
#[no_mangle]
pub extern "C" fn render_materials_texture_pixels_ptr(h: u32, i: u32) -> *const u8 {
    let mut ptr = core::ptr::null();
    with_texture(h, i, |t| {
        ptr = t.pixels.as_ptr();
        OK
    });
    ptr
}

/// Number of bytes at [`render_materials_texture_pixels_ptr`].
#[no_mangle]
pub extern "C" fn render_materials_texture_pixels_len(h: u32, i: u32) -> i32 {
    with_texture(h, i, |t| t.pixels.len() as i32)
}

/// Switches materials view `h` to scene preset `preset` (`0` = materials,
/// `1` = glossy metal + small lamp MIS showcase, `2` = empty sky-only scene,
/// `3` = glass of water, `4` = green bottle, `5` = frosted vs clear,
/// `6` = crystal prism, `7` = underwater TIR).
#[no_mangle]
pub extern "C" fn render_photo_scene(h: u32, preset: u32) -> i32 {
    with(h, |v, _| {
        v.set_preset(preset);
        OK
    })
}

/// Updates the interactive glass-of-water parameters `(ior, roughness, tint)`
/// on materials view `h`.
#[no_mangle]
pub extern "C" fn render_materials_set_glass(h: u32, ior: f64, roughness: f64, tint: f64) -> i32 {
    with(h, |v, _| {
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
    with(h, |v, _| {
        v.set_metal_film(metal_idx, thickness_nm);
        OK
    })
}

/// Starts progressive path tracing of materials view `h` at `width × height`
/// pixels. Returns [`OK`] or [`ERR_HANDLE`].
#[no_mangle]
pub extern "C" fn render_photo_begin(h: u32, width: u32, height: u32) -> i32 {
    with(h, |v, _| {
        v.photo_begin(width, height);
        OK
    })
}

/// Advances the active reference photo of view `h` within `budget_ms` ms.
/// Returns the number of tiles traced, or a negative error code.
#[no_mangle]
pub extern "C" fn render_photo_step(h: u32, budget_ms: f64) -> i32 {
    with(h, |v, _| match v.photo_step(budget_ms) {
        Some(tiles) => tiles as i32,
        None => fail(ERR_INDEX, String::from("photo has not been started")),
    })
}

/// Fractional samples-per-pixel accumulated by view `h`'s active photo,
/// or `-1.0` if the handle is invalid or no photo was started.
#[no_mangle]
pub extern "C" fn render_photo_progress(h: u32) -> f64 {
    let mut progress = -1.0;
    let status = with(h, |v, _| {
        if let Some(p) = v.photo_progress() {
            progress = p;
        }
        OK
    });
    if status < 0 {
        -1.0
    } else {
        progress
    }
}

/// Address of the RGBA8 pixel buffer written by [`render_photo_step`], or
/// null if invalid or not started.
#[no_mangle]
pub extern "C" fn render_photo_pixels_ptr(h: u32) -> *const u8 {
    let mut ptr = core::ptr::null();
    with(h, |v, _| {
        if let Some(px) = v.photo_pixels() {
            ptr = px.as_ptr();
        }
        OK
    });
    ptr
}

/// Length in bytes (`width × height × 4`) of the buffer at
/// [`render_photo_pixels_ptr`], or a negative error code.
#[no_mangle]
pub extern "C" fn render_photo_pixels_len(h: u32) -> i32 {
    with(h, |v, _| match v.photo_pixels() {
        Some(px) => px.len() as i32,
        None => fail(ERR_INDEX, String::from("photo has not been started")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::last_error;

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
        while render_photo_progress(h) < 1.0 {
            assert!(render_photo_step(h, 10.0) >= 1);
        }
        let len = render_photo_pixels_len(h) as usize;
        // SAFETY: view `h` is alive and holds an `8 × 8 × 4` RGBA8 photo buffer.
        let px = unsafe { core::slice::from_raw_parts(render_photo_pixels_ptr(h), len) };
        let first = &px[0..4];
        assert_eq!(first[3], 255);
        assert!(
            first[0] > 0 && first[0] < 255,
            "sky should be visible mid-tone, got {first:?}"
        );
        for chunk in px.chunks_exact(4) {
            assert_eq!(chunk, first);
        }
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
}
