//! The imported-model demo's browser bridge: an `.sbmesh` file (a Blender
//! model imported offline by `cargo run -p xtask -- import-mesh`) standing
//! on a plaster floor under a real 800 lumen bulb.
//!
//! The page fetches the `.sbmesh` bytes, copies them into linear memory
//! (`render_mem_alloc`), and calls [`render_model_new`]. The bytes are decoded by
//! [`Model::decode`]; a corrupt file gives handle `0` and a readable
//! message at `render_last_error_ptr()`, never a crash.
//!
//! Exports (`render_model_*`) follow the same rules as the other views: plain
//! numbers in, status codes out, bulk data through linear memory.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    encode_frame, CommandBuffer, Finish, FrameBuf, LightSource, Look, Material, MaterialCache,
    Mesh, Model, OrbitCamera, PartMaterial, Scene, Texture,
};

use crate::status::{fail, OK};

/// Error code for bytes that are not a valid `.sbmesh`.
pub const ERR_BAD_MODEL: i32 = -7;

/// Largest `.sbmesh` the bridge accepts, bytes (16 MiB).
pub const MAX_MODEL_BYTES: usize = 16 << 20;

/// Values `render_model_readouts` reports, in order: parts, vertices, triangles,
/// width, height, depth (metres).
pub const MDL_READOUT_COUNT: usize = 6;

/// Flux of the bulb over the model: a 60 W household lamp.
pub const BULB_LUMENS: f64 = 800.0;
/// Light bounced back off the room, lux.
pub const AMBIENT_LUX: f64 = 18.0;
/// Camera exposure, EV₁₀₀: a dim living room.
pub const EV100: f64 = 4.0;

/// Warm tungsten light.
const TUNGSTEN: [f32; 3] = [1.0, 0.8, 0.58];

/// Picks a catalog material id matching an imported part's PBR factors so
/// UV-less models receive realistic procedural textures via triplanar mapping.
fn infer_catalog_id(p: &PartMaterial) -> &'static str {
    if p.metallic >= 0.5 {
        if p.color[0] > p.color[2] * 1.25 {
            "brass"
        } else {
            "brushed-steel"
        }
    } else if p.color[0] > 0.68 && p.color[1] > 0.65 && p.color[2] > 0.60 {
        if p.roughness < 0.5 {
            "marble"
        } else {
            "lime-plaster"
        }
    } else if p.color[0] > p.color[2] * 1.35 && p.color[1] >= p.color[2] {
        if p.color[0] < 0.25 {
            "walnut"
        } else if p.color[0] > 0.52 {
            "pine"
        } else {
            "oak"
        }
    } else {
        "linen"
    }
}

/// One imported model in a room, and its frame buffers.
#[derive(Debug, Clone)]
pub struct ModelView {
    /// The room with the model standing in it.
    pub scene: Scene,
    /// The camera, aimed at the model's middle.
    pub camera: OrbitCamera,
    /// The model as decoded.
    pub model: Model,
    buf: FrameBuf,
    out: CommandBuffer,
}

impl ModelView {
    /// Stands `model` on the floor, centred at the origin, in a plaster
    /// room lit by one bulb 1.5 m above its top.
    pub fn new(model: Model) -> ModelView {
        let b = model.bounds();
        let size = b.max - b.min;
        let centre = (b.min + b.max) * 0.5;
        // Move the model so its footprint is centred and its feet touch y = 0.
        let place = Mat4::translation(Vec3::new(-centre.x, -b.min.y, -centre.z));

        let mut s = Scene::new();
        s.ev100 = EV100;
        s.ambient_lux = AMBIENT_LUX;
        s.clear = [0.02, 0.02, 0.025, 1.0];
        let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let mut materials = MaterialCache::new(simbiguity_render::PREVIEW_TEXTURE_SIZE);
        let fallback = |id: &str| simbiguity_render::catalog_material(id, Finish::Raw, 0.0, 0);
        let floor_mat = materials
            .floorboards(&mut s, Finish::Raw, 0.0, 1, true)
            .unwrap_or_else(|_| fallback("oak"));
        let plaster = materials
            .material_triplanar(&mut s, "lime-plaster", Finish::Raw, 0.0, 2)
            .unwrap_or_else(|_| fallback("lime-plaster"));
        let reach = size.x.max(size.z).max(size.y).max(0.1);
        s.add_node(
            slab,
            Mat4::translation(Vec3::new(0.0, -0.01, 0.0))
                * Mat4::scale(Vec3::new(reach * 8.0, 0.02, reach * 8.0)),
            floor_mat,
        );
        s.add_node(
            slab,
            Mat4::translation(Vec3::new(0.0, reach * 1.5, -reach * 1.5))
                * Mat4::scale(Vec3::new(reach * 8.0, reach * 3.0, 0.04)),
            plaster,
        );
        // A side wall, so the model stands in a corner of the room and the
        // orbiting camera never looks out past the back wall's end.
        s.add_node(
            slab,
            Mat4::translation(Vec3::new(-reach * 1.5, reach * 1.5, reach * 2.5))
                * Mat4::scale(Vec3::new(0.04, reach * 3.0, reach * 8.0)),
            plaster,
        );
        for (part_idx, part) in model.parts.iter().enumerate() {
            let id = s.add_mesh(part.mesh.clone());
            let mat = if !part.mesh.has_surface() && part.material.transmission <= 0.0 {
                // Imported mesh without UVs: project a matching catalog material
                // in world space via triplanar mapping so grain runs cleanly.
                let cat_id = infer_catalog_id(&part.material);
                let finish = if part.material.roughness < 0.35 {
                    Finish::Polished
                } else {
                    Finish::Raw
                };
                materials
                    .material_triplanar(&mut s, cat_id, finish, 0.0, part_idx as u64 + 10)
                    .map(|m| {
                        m.with_alpha(part.material.alpha)
                            .with_emissive(part.material.emissive)
                    })
                    .unwrap_or_else(|_| part.material.to_material())
            } else {
                part.material.to_material()
            };
            s.add_node(id, place, mat);
        }
        let bulb_at = Vec3::new(0.3 * reach, size.y + 1.5 * reach.max(0.5), 0.4 * reach);
        s.lights.push(LightSource::Point {
            position: bulb_at,
            lumens: BULB_LUMENS,
            range: f64::INFINITY,
            color: TUNGSTEN,
        });
        let bulb = s.add_mesh(Mesh::sphere(0.035, 12, 16));
        s.add_node(
            bulb,
            Mat4::translation(bulb_at),
            Material::unlit(TUNGSTEN).with_emissive(1.0),
        );
        Look::realistic().apply_to_scene(&mut s);

        let distance = (reach * 2.6).max(0.5);
        ModelView {
            scene: s,
            camera: OrbitCamera {
                target: Vec3::new(0.0, size.y * 0.5, 0.0),
                yaw: 35f64.to_radians(),
                pitch: 20f64.to_radians(),
                distance,
                min_distance: distance * 0.4,
                max_distance: distance * 4.0,
                ..OrbitCamera::default()
            },
            model,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
        }
    }

    /// Decodes `.sbmesh` bytes into a view, or the decoder's message.
    pub fn from_bytes(bytes: &[u8]) -> Result<ModelView, std::string::String> {
        Model::decode(bytes)
            .map(ModelView::new)
            .map_err(|e| e.message())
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

    /// `[parts, vertices, triangles, width, height, depth]` of the model.
    pub fn readouts(&self) -> [f64; MDL_READOUT_COUNT] {
        let b = self.model.bounds();
        let s = b.max - b.min;
        [
            self.model.parts.len() as f64,
            self.model.vertex_count() as f64,
            self.model.triangle_count() as f64,
            s.x,
            s.y,
            s.z,
        ]
    }
}

type Slot = (ModelView, [f64; MDL_READOUT_COUNT]);

thread_local! {
    static VIEWS: RefCell<Vec<Option<Slot>>> = const { RefCell::new(Vec::new()) };
}

fn with(h: u32, mut f: impl FnMut(&mut ModelView, &mut [f64; MDL_READOUT_COUNT]) -> i32) -> i32 {
    with_dyn(h, &mut f)
}

#[inline(never)]
fn with_dyn(
    h: u32,
    f: &mut dyn FnMut(&mut ModelView, &mut [f64; MDL_READOUT_COUNT]) -> i32,
) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get_mut(i))
            .and_then(Option::as_mut)
        {
            Some((v, r)) => f(v, r),
            None => crate::status::fail_handle("model", h),
        }
    })
}

/// Builds a view from `bytes`; returns its handle, or `0` with the reason
/// as the last error. The native twin of [`render_model_new`].
pub fn new_from_bytes(bytes: &[u8]) -> u32 {
    match ModelView::from_bytes(bytes) {
        Ok(v) => VIEWS.with(|t| {
            let mut t = t.borrow_mut();
            t.push(Some((v, [0.0; MDL_READOUT_COUNT])));
            t.len() as u32
        }),
        Err(msg) => {
            fail(ERR_BAD_MODEL, msg);
            0
        }
    }
}

/// Decodes the `.sbmesh` at `ptr` (`len` bytes, written by the caller into
/// memory from `render_mem_alloc`) and builds a view. Returns its handle, or `0`
/// with a readable message at `render_last_error_ptr()`.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn render_model_new(ptr: *const u8, len: u32) -> u32 {
    if ptr.is_null() || len as usize > MAX_MODEL_BYTES {
        let mut msg = std::string::String::from("a model must be 1 to ");
        crate::status::push_usize(&mut msg, MAX_MODEL_BYTES);
        msg.push_str(" bytes");
        fail(ERR_BAD_MODEL, msg);
        return 0;
    }
    // SAFETY: the caller guarantees `ptr` points at `len` initialised bytes
    // it allocated with `render_mem_alloc`; null and oversized buffers are refused
    // above.
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len as usize) };
    new_from_bytes(bytes)
}

/// Frees a model view.
#[no_mangle]
pub extern "C" fn render_model_free(h: u32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize).checked_sub(1).and_then(|i| t.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => crate::status::fail_handle("model", h),
        }
    })
}

/// Encodes the current frame; returns its length in words.
#[no_mangle]
pub extern "C" fn render_model_encode(h: u32, width: u32, height: u32) -> i32 {
    with(h, |v, _| v.encode(width, height).len() as i32)
}

/// Address of the frame [`render_model_encode`] wrote.
#[no_mangle]
pub extern "C" fn render_model_commands_ptr(h: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with(h, |v, _| {
        ptr = v.out.words().as_ptr();
        OK
    });
    ptr
}

/// Orbits the camera by degrees.
#[no_mangle]
pub extern "C" fn render_model_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    with(h, |v, _| {
        v.camera
            .orbit(d_yaw_deg.to_radians(), d_pitch_deg.to_radians());
        OK
    })
}

/// Multiplies the camera distance by `factor` (clamped).
#[no_mangle]
pub extern "C" fn render_model_zoom(h: u32, factor: f64) -> i32 {
    with(h, |v, _| {
        v.camera.zoom(factor);
        OK
    })
}

/// Fills the readouts buffer; returns [`MDL_READOUT_COUNT`].
#[no_mangle]
pub extern "C" fn render_model_readouts(h: u32) -> i32 {
    with(h, |v, r| {
        *r = v.readouts();
        MDL_READOUT_COUNT as i32
    })
}

/// Address of the readouts [`render_model_readouts`] filled.
#[no_mangle]
pub extern "C" fn render_model_readouts_ptr(h: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with(h, |_, r| {
        ptr = r.as_ptr();
        OK
    });
    ptr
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

/// Number of meshes in the scene (room, model parts, bulb).
#[no_mangle]
pub extern "C" fn render_model_mesh_count(h: u32) -> i32 {
    with(h, |v, _| v.scene.meshes.len() as i32)
}

/// Address of mesh `i`'s interleaved vertices.
#[no_mangle]
pub extern "C" fn render_model_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.vertices.as_ptr();
        OK
    });
    ptr
}

/// Number of `f32`s at [`render_model_mesh_vertices_ptr`].
#[no_mangle]
pub extern "C" fn render_model_mesh_vertices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.vertices.len() as i32)
}

/// Address of mesh `i`'s indices.
#[no_mangle]
pub extern "C" fn render_model_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.indices.as_ptr();
        OK
    });
    ptr
}

/// Number of indices at [`render_model_mesh_indices_ptr`].
#[no_mangle]
pub extern "C" fn render_model_mesh_indices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.indices.len() as i32)
}

/// Address of mesh `i`'s interleaved UV + tangent surface floats.
#[no_mangle]
pub extern "C" fn render_model_mesh_surface_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.surface.as_ptr();
        OK
    });
    ptr
}

/// Number of `f32`s at [`render_model_mesh_surface_ptr`] (`0` when the mesh has no UVs).
#[no_mangle]
pub extern "C" fn render_model_mesh_surface_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.surface.len() as i32)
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

/// Number of procedural textures registered on the model scene.
#[no_mangle]
pub extern "C" fn render_model_texture_count(h: u32) -> i32 {
    with(h, |v, _| v.scene.textures.len() as i32)
}

/// Width of texture `i` in texels.
#[no_mangle]
pub extern "C" fn render_model_texture_width(h: u32, i: u32) -> i32 {
    with_texture(h, i, |t| t.width as i32)
}

/// Height of texture `i` in texels.
#[no_mangle]
pub extern "C" fn render_model_texture_height(h: u32, i: u32) -> i32 {
    with_texture(h, i, |t| t.height as i32)
}

/// `1` if texture `i` is sRGB-encoded colour, `0` for linear data maps.
#[no_mangle]
pub extern "C" fn render_model_texture_srgb(h: u32, i: u32) -> i32 {
    with_texture(h, i, |t| i32::from(t.srgb))
}

/// Address of texture `i`'s RGBA8 pixel bytes.
#[no_mangle]
pub extern "C" fn render_model_texture_pixels_ptr(h: u32, i: u32) -> *const u8 {
    let mut ptr = core::ptr::null();
    with_texture(h, i, |t| {
        ptr = t.pixels.as_ptr();
        OK
    });
    ptr
}

/// Byte length at [`render_model_texture_pixels_ptr`].
#[no_mangle]
pub extern "C" fn render_model_texture_pixels_len(h: u32, i: u32) -> i32 {
    with_texture(h, i, |t| t.pixels.len() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::{last_error, ERR_HANDLE, ERR_INDEX};
    use simbiguity_render::{Part, PartMaterial};

    /// The demo's chair, as imported by `cargo run -p xtask -- import-mesh`.
    const CHAIR: &[u8] = include_bytes!("../../../site/models/chair.sbmesh");
    /// The demo's UV-less crate, textured in world space via triplanar mapping.
    const TRIPLANAR: &[u8] = include_bytes!("../../../site/models/triplanar.sbmesh");
    /// The demo's damaged file: the chair cut off after 4000 bytes.
    const CORRUPT: &[u8] = include_bytes!("../../../site/models/corrupt.sbmesh");

    /// A 2 × 1 × 0.5 m box model, encoded.
    fn box_bytes() -> Vec<u8> {
        Model {
            parts: std::vec![Part {
                mesh: Mesh::cuboid(Vec3::new(2.0, 1.0, 0.5)),
                material: PartMaterial::default(),
            }],
        }
        .encode()
    }

    /// The whole round trip the page makes: copy bytes in, build the view,
    /// read the meshes out, encode a frame, read the readouts, free. Calling
    /// the freed handle is an error, not a crash.
    #[test]
    fn model_bridge_round_trip() {
        let bytes = box_bytes();
        let h = render_model_new(bytes.as_ptr(), bytes.len() as u32);
        assert_ne!(h, 0);
        // Floor slab (shared by floor and walls), one model part, the bulb.
        assert_eq!(render_model_mesh_count(h), 3);
        assert_eq!(render_model_mesh_vertices_len(h, 1), 24 * 6);
        assert_eq!(render_model_mesh_indices_len(h, 1), 36);
        assert!(!render_model_mesh_vertices_ptr(h, 1).is_null());
        assert!(!render_model_mesh_indices_ptr(h, 1).is_null());

        assert_eq!(render_model_orbit(h, 30.0, -10.0), OK);
        assert_eq!(render_model_zoom(h, 1.2), OK);
        let words = render_model_encode(h, 320, 200);
        assert!(words > 2);
        assert!(!render_model_commands_ptr(h).is_null());

        assert_eq!(render_model_readouts(h), MDL_READOUT_COUNT as i32);
        let r =
            unsafe { core::slice::from_raw_parts(render_model_readouts_ptr(h), MDL_READOUT_COUNT) };
        assert_eq!(r, [1.0, 24.0, 12.0, 2.0, 1.0, 0.5]);

        assert_eq!(render_model_free(h), OK);
        assert_eq!(render_model_mesh_count(h), ERR_HANDLE);
        assert_eq!(render_model_free(h), ERR_HANDLE);
    }

    /// Bytes that are not an `.sbmesh` give handle 0 and the decoder's own
    /// sentence as the last error, which the page shows to the learner.
    #[test]
    fn bad_bytes_give_handle_zero_and_a_message() {
        let mut bytes = box_bytes();
        bytes[0..4].copy_from_slice(b"glTF");
        assert_eq!(new_from_bytes(&bytes), 0);
        assert!(
            last_error().starts_with("not an .sbmesh file"),
            "{}",
            last_error()
        );
        assert_eq!(render_model_new(core::ptr::null(), 4), 0);
        assert!(last_error().contains("bytes"));
    }

    /// The demo's damaged file (the chair cut at 4000 bytes) is refused as
    /// ending early inside part 0: the page's "could not be loaded" card.
    #[test]
    fn the_demo_corrupt_file_is_refused() {
        assert_eq!(CORRUPT.len(), 4000);
        assert_eq!(
            ModelView::from_bytes(CORRUPT).err().as_deref(),
            Some("the file ends early, inside part 0")
        );
    }

    /// The demo's chair loads: three parts (oak, fabric, brass), standing
    /// on the floor with its seat at 0.45 m, so it is under a metre tall.
    #[test]
    fn the_demo_chair_loads() {
        let v = match ModelView::from_bytes(CHAIR) {
            Ok(v) => v,
            Err(e) => panic!("{e}"),
        };
        let r = v.readouts();
        assert_eq!(r[0], 3.0);
        assert!(r[4] > 0.45 && r[4] < 1.0, "height {}", r[4]);
    }

    /// The model is placed with its feet on the floor (y = 0) and its
    /// footprint centred, whatever coordinates it was modelled at, and the
    /// camera looks at its middle.
    #[test]
    fn the_model_stands_centred_on_the_floor() {
        let mut mesh = Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
        for v in mesh.vertices.chunks_mut(6) {
            v[0] += 10.0;
            v[1] += 5.0;
        }
        let v = ModelView::new(Model {
            parts: std::vec![Part {
                mesh,
                material: PartMaterial::default(),
            }],
        });
        // Nodes 0–2 are the floor and two walls; node 3 is the model. The
        // box spans x 9.5..10.5, y 4.5..5.5: its low corner lands at
        // (−0.5, 0, −0.5), half a metre either side of the origin.
        let node = &v.scene.nodes[3];
        let p = node.transform.transform_point(Vec3::new(9.5, 4.5, -0.5));
        assert!((p.x + 0.5).abs() < 1e-9 && p.y.abs() < 1e-9 && (p.z + 0.5).abs() < 1e-9);
        assert!((v.camera.target.y - 0.5).abs() < 1e-9);
    }

    /// A mesh index past the end of the scene is an index error, and an
    /// unknown handle is a handle error.
    #[test]
    fn bad_mesh_index_and_handle_are_errors() {
        let bytes = box_bytes();
        let h = new_from_bytes(&bytes);
        assert_eq!(render_model_mesh_vertices_len(h, 99), ERR_INDEX);
        assert_eq!(render_model_encode(0, 10, 10), ERR_HANDLE);
        assert_eq!(render_model_free(h), OK);
    }

    /// A UV-less imported model (`triplanar.sbmesh`) loads cleanly and every
    /// part without UVs receives a cached catalog material with world-space
    /// triplanar mapping enabled.
    #[test]
    fn uvless_imported_model_gets_triplanar_catalog_material() {
        let v = ModelView::from_bytes(TRIPLANAR).expect("triplanar.sbmesh loads");
        assert!(!v.model.parts.is_empty());
        assert!(v.model.parts.iter().all(|p| !p.mesh.has_surface()));
        assert!(!v.scene.textures.is_empty());
        // Nodes 0..=2 are floor + walls; nodes 3..3+parts are the imported parts.
        for part_idx in 0..v.model.parts.len() {
            let mat = v.scene.nodes[3 + part_idx].material;
            assert!(
                mat.maps.triplanar,
                "UV-less part {part_idx} should enable triplanar projection"
            );
            assert!(mat.maps.albedo.is_some());
            assert!(mat.maps.triplanar_scale > 0.0);
        }
    }

    /// Model mesh surface and texture C ABI exports (plus `with_texture`)
    /// return valid metadata and pointers for live handles, and reject
    /// out-of-range indices and freed handles cleanly.
    #[test]
    fn model_surface_and_texture_exports_and_fallbacks() {
        let bytes = box_bytes();
        let h = render_model_new(bytes.as_ptr(), bytes.len() as u32);
        assert_ne!(h, 0);

        let mc = render_model_mesh_count(h);
        assert!(mc > 0);
        for i in 0..mc as u32 {
            assert!(render_model_mesh_surface_len(h, i) >= 0);
            assert!(!render_model_mesh_surface_ptr(h, i).is_null());
        }
        let oob_m = mc as u32;
        assert_eq!(render_model_mesh_surface_len(h, oob_m), ERR_INDEX);
        assert!(render_model_mesh_surface_ptr(h, oob_m).is_null());

        let tc = render_model_texture_count(h);
        assert!(tc > 0);
        for i in 0..tc as u32 {
            let w = render_model_texture_width(h, i);
            let ht = render_model_texture_height(h, i);
            let srgb = render_model_texture_srgb(h, i);
            let plen = render_model_texture_pixels_len(h, i);
            assert!(w > 0 && ht > 0);
            assert!(srgb == 0 || srgb == 1);
            assert_eq!(plen, w * ht * 4);
            assert!(!render_model_texture_pixels_ptr(h, i).is_null());
        }
        assert_eq!(
            with_texture(h, 0, |t| t.width as i32),
            render_model_texture_width(h, 0)
        );
        let oob_t = tc as u32;
        assert_eq!(with_texture(h, oob_t, |t| t.width as i32), ERR_INDEX);
        assert_eq!(render_model_texture_width(h, oob_t), ERR_INDEX);
        assert_eq!(render_model_texture_height(h, oob_t), ERR_INDEX);
        assert_eq!(render_model_texture_srgb(h, oob_t), ERR_INDEX);
        assert_eq!(render_model_texture_pixels_len(h, oob_t), ERR_INDEX);
        assert!(render_model_texture_pixels_ptr(h, oob_t).is_null());

        assert_eq!(render_model_free(h), OK);
        assert_eq!(render_model_mesh_surface_len(h, 0), ERR_HANDLE);
        assert!(render_model_mesh_surface_ptr(h, 0).is_null());
        assert_eq!(render_model_texture_count(h), ERR_HANDLE);
        assert_eq!(with_texture(h, 0, |t| t.width as i32), ERR_HANDLE);
        assert_eq!(render_model_texture_width(h, 0), ERR_HANDLE);
        assert_eq!(render_model_texture_height(h, 0), ERR_HANDLE);
        assert_eq!(render_model_texture_srgb(h, 0), ERR_HANDLE);
        assert_eq!(render_model_texture_pixels_len(h, 0), ERR_HANDLE);
        assert!(render_model_texture_pixels_ptr(h, 0).is_null());
    }
}
