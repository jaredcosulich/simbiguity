//! Unit and C-ABI round-trip tests for `simbiguity-films-wasm`.

use std::slice;
use std::str;

use crate::{
    films_abi_version, films_blow_fresh, films_commands_ptr, films_encode, films_fingerprint,
    films_free, films_last_error_len, films_last_error_ptr, films_mesh_count,
    films_mesh_indices_len, films_mesh_indices_ptr, films_mesh_surface_len, films_mesh_surface_ptr,
    films_mesh_version, films_mesh_vertices_len, films_mesh_vertices_ptr, films_new, films_orbit,
    films_pop, films_readouts, films_set_camera, films_set_evaporation, films_set_ratio,
    films_step, films_text_ptr, films_texture_count, films_texture_height,
    films_texture_pixels_len, films_texture_pixels_ptr, films_texture_srgb, films_texture_version,
    films_texture_width, films_zoom, FilmsView, SceneKind, ABI_VERSION,
};

fn read_text(handle: usize) -> String {
    let len = films_readouts(handle);
    assert!(len > 0);
    // SAFETY: `films_text_ptr` points to `len` valid UTF-8 bytes owned by the view.
    let bytes = unsafe { slice::from_raw_parts(films_text_ptr(handle), len as usize) };
    str::from_utf8(bytes).expect("utf-8 readouts").to_owned()
}

fn read_last_error() -> String {
    let len = films_last_error_len();
    if len == 0 {
        return String::new();
    }
    // SAFETY: `films_last_error_ptr` points to `len` valid UTF-8 bytes.
    let bytes = unsafe { slice::from_raw_parts(films_last_error_ptr(), len) };
    str::from_utf8(bytes).expect("utf-8 error").to_owned()
}

/// Verifies all four SceneKinds construct lazily, encode valid frames, and emit
/// scene-appropriate JSON readouts.
#[test]
fn all_four_scenes_build_step_and_encode() {
    for kind in [
        SceneKind::Bubble,
        SceneKind::Catenoid,
        SceneKind::Plateau,
        SceneKind::Foam,
    ] {
        let mut view = FilmsView::new(kind, 42).expect("scene constructs");
        let fp0 = view.fingerprint();
        assert_ne!(fp0, 0);
        let words = view.encode(320, 200);
        assert!(words > 16);

        view.step(0.5);
        assert!(view.sim_time_s() >= 0.5 - 1e-9);
        assert!(view.text_len() > 20);
        // SAFETY: `text_ptr` points to `text_len` UTF-8 bytes.
        let ro = unsafe {
            str::from_utf8(slice::from_raw_parts(view.text_ptr(), view.text_len())).unwrap()
        };
        assert!(ro.contains(&format!("\"scene\":\"{}\"", kind.slug())));
    }
}

/// Verifies catenoid separation ratio updates snap cleanly past h/R = 1.3255
/// and bubble pop/blow-fresh cycle restores live drainage.
#[test]
fn catenoid_snap_and_bubble_pop_controls() {
    let mut cat = FilmsView::new(SceneKind::Catenoid, 7).expect("catenoid");
    let mv0 = cat.mesh_version();
    cat.set_ratio(1.42).expect("valid ratio");
    assert!(cat.mesh_version() > mv0);
    assert!(cat.catenoid.as_ref().unwrap().pinched());
    assert!(cat.set_ratio(5.0).is_err());

    let mut bubble = FilmsView::new(SceneKind::Bubble, 7).expect("bubble");
    let tv0 = bubble.texture_version();
    bubble.set_evaporation(15.0).expect("valid evap");
    assert!(bubble.set_evaporation(-1.0).is_err());
    bubble.step(1.0);
    assert!(bubble.texture_version() > tv0);
    bubble.pop_bubble();
    assert!(bubble.film.as_ref().unwrap().ruptured());
    bubble.step(0.2);
    bubble.blow_fresh().expect("fresh bubble");
    assert!(!bubble.film.as_ref().unwrap().ruptured());
}

/// Verifies every exported C-ABI function (`films_*`), null-handle error
/// reporting, and mesh/texture buffer inspection.
#[test]
fn c_abi_exports_round_trip_and_error_handling() {
    assert_eq!(films_abi_version(), ABI_VERSION);
    assert_eq!(films_new(99, 1), 0);
    assert!(read_last_error().contains("unknown films scene code"));

    assert_eq!(films_step(0, 0.1), -1);
    assert!(read_last_error().contains("null films handle"));
    assert_eq!(films_set_ratio(0, 1.0), -1);
    assert_eq!(films_set_evaporation(0, 1.0), -1);
    assert_eq!(films_pop(0), -1);
    assert_eq!(films_blow_fresh(0), -1);
    assert_eq!(films_set_camera(0, 0.0, 0.0, 1.0), -1);
    assert_eq!(films_orbit(0, 0.1, 0.1), -1);
    assert_eq!(films_zoom(0, 0.9), -1);
    assert_eq!(films_encode(0, 100, 100), -1);
    assert_eq!(films_readouts(0), -1);
    assert_eq!(films_mesh_count(0), -1);
    assert_eq!(films_texture_count(0), -1);
    assert_eq!(films_fingerprint(0), 0);
    assert!(films_commands_ptr(0).is_null());

    // Bubble scene C-ABI round-trip.
    let h = films_new(0, 42);
    assert_ne!(h, 0);
    assert_eq!(films_set_evaporation(h, 5.0), 0);
    assert_eq!(films_set_evaporation(h, 999.0), -1);
    assert_eq!(films_set_camera(h, 0.4, 0.2, 1.5), 0);
    assert_eq!(films_orbit(h, 0.05, -0.02), 0);
    assert_eq!(films_zoom(h, 0.95), 0);
    assert_eq!(films_step(h, 0.5), 0);
    assert!(films_mesh_count(h) >= 3);
    assert!(films_texture_count(h) >= 2);
    assert!(films_mesh_version(h) >= 1);
    assert!(films_texture_version(h) >= 2);
    assert!(!films_mesh_vertices_ptr(h, 0).is_null());
    assert!(films_mesh_vertices_len(h, 0) > 0);
    assert!(!films_mesh_indices_ptr(h, 0).is_null());
    assert!(films_mesh_indices_len(h, 0) > 0);
    assert!(!films_mesh_surface_ptr(h, 0).is_null());
    assert!(films_mesh_surface_len(h, 0) > 0);
    assert!(films_texture_width(h, 0) > 0);
    assert!(films_texture_height(h, 0) > 0);
    assert!(films_texture_srgb(h, 0) >= 0);
    assert!(!films_texture_pixels_ptr(h, 0).is_null());
    assert!(films_texture_pixels_len(h, 0) > 0);
    assert!(films_encode(h, 320, 200) > 0);
    assert!(!films_commands_ptr(h).is_null());
    let ro = read_text(h);
    assert!(ro.contains("\"newtonStrip\""));
    assert_eq!(films_pop(h), 0);
    assert_eq!(films_blow_fresh(h), 0);
    films_free(h);

    // Catenoid C-ABI ratio check.
    let hc = films_new(1, 42);
    assert_ne!(hc, 0);
    assert_eq!(films_set_ratio(hc, 1.4), 0);
    assert_eq!(films_set_ratio(hc, 0.01), -1);
    let ro_c = read_text(hc);
    assert!(ro_c.contains("\"pinched\":true"));
    films_free(hc);
}

/// Directly exercises every geometry, texture, readout, and status helper
/// exported inside the bridge crate.
#[test]
fn geometry_textures_readouts_and_status_helpers() {
    use simbiguity_films::{DrainageParams, DrainingFilm, Foam2d, SoapMesh};
    use simbiguity_texture::noise::Noise;

    use crate::geometry::{
        append_mesh, build_catenoid_apparatus_mesh, build_droplet_offsets,
        build_hele_shaw_plate_mesh, build_plateau_borders_mesh, build_soap_mesh_render,
        build_tetra_wire_mesh, build_wire_ring_mesh,
    };
    use crate::readouts::build_newton_strip_json;
    use crate::status::{clear_error, set_error};
    use crate::textures::{
        bake_bubble_thickness_map, bake_foam_texture, bake_soap_lut, create_foam_texture,
        create_thickness_texture, FOAM_TEX_SIZE, THICKNESS_TEX_H, THICKNESS_TEX_W,
    };

    // Geometry builders + append_mesh.
    let mut ring = build_wire_ring_mesh(0.2, 0.1, 0.01);
    let base_verts = ring.vertex_count();
    let plate = build_hele_shaw_plate_mesh(0.5, 0.04);
    assert_eq!(plate.vertex_count(), 4);
    append_mesh(&mut ring, &plate);
    assert_eq!(ring.vertex_count(), base_verts + 4);

    let app = build_catenoid_apparatus_mesh(0.3, 0.3, 0.45);
    assert!(app.vertex_count() > 64);

    let cat = SoapMesh::catenoid_between_rings(0.3, 0.3, (16, 8)).expect("catenoid");
    let cat_render = build_soap_mesh_render(&cat, 0.45, true, 0.4);
    assert_eq!(cat_render.vertex_count(), cat.vertices().len() * 2);

    let tetra = SoapMesh::tetrahedral_frame(0.6).expect("tetra");
    let (corners, _, lines) = tetra.tetrahedral_frame_geometry().expect("geom");
    let wire = build_tetra_wire_mesh(corners, 0.45, 0.01);
    assert!(wire.vertex_count() > 40);
    let borders = build_plateau_borders_mesh(&lines, 0.45, 0.005);
    assert!(borders.vertex_count() > 20);

    let drops = build_droplet_offsets(0.5, 0.25, 0.3);
    assert_eq!(drops.len(), 96);

    // Texture bakers.
    let lut = bake_soap_lut();
    assert!(lut.width > 0 && lut.height > 0);
    let mut thick_tex = create_thickness_texture();
    assert_eq!(
        (thick_tex.width, thick_tex.height),
        (THICKNESS_TEX_W, THICKNESS_TEX_H)
    );
    let film = DrainingFilm::new(DrainageParams::studio_bubble(0.03), 42).expect("film");
    let noise = Noise::new(99);
    bake_bubble_thickness_map(&film, &noise, 1.0, &mut thick_tex);
    assert!(thick_tex.pixels.iter().any(|&b| b > 0 && b < 255));

    let mut foam_tex = create_foam_texture();
    assert_eq!(
        (foam_tex.width, foam_tex.height),
        (FOAM_TEX_SIZE, FOAM_TEX_SIZE)
    );
    let foam = Foam2d::voronoi(16, 42).expect("foam");
    bake_foam_texture(&foam, &mut foam_tex);
    assert!(foam_tex.pixels.iter().any(|&b| b > 100));

    // Readouts strip + status buffer.
    let strip = build_newton_strip_json();
    assert!(strip.starts_with('[') && strip.ends_with(']') && strip.contains("1500"));

    set_error("test status message".into());
    assert_eq!(read_last_error(), "test status message");
    clear_error();
    assert_eq!(films_last_error_len(), 0);

    // Lens C-ABI validation and live update.
    assert_eq!(crate::films_set_lens(0, 0.0, 10.0), -2);
    assert_eq!(crate::films_set_lens(0, 50.0, 10.0), -1);
    let h = crate::films_new(0, 7);
    assert_ne!(h, 0);
    assert_eq!(crate::films_set_lens(h, 50.0, 11.0), 0);
    crate::films_free(h);
}
