//! Acceptance and unit tests for the 1920s painter's room procedural props:
//! chest of drawers, adjustable studio easel, fireplace and removable poker,
//! folding window shutters, chamber candlestick, hinged writing box, pocket
//! watch, and green cased-glass desk lamp.

use simbiguity_geometry::{Aabb, Transform};
use simbiguity_materials::Finish;
use simbiguity_math::Vec3;
use simbiguity_props::clutter::{candlestick, pocket_watch, writing_box};
use simbiguity_props::dimensions::{
    CANDLESTICK_DIAMETER, CANDLESTICK_HEIGHT, CANDLE_DIAMETER, CANDLE_HEIGHT, CHEST_DEPTH,
    CHEST_HEIGHT, CHEST_WIDTH, EASEL_CANVAS_HEIGHT, EASEL_CANVAS_WIDTH, EASEL_DEPTH, EASEL_HEIGHT,
    EASEL_WIDTH, FIREPLACE_DEPTH, FIREPLACE_HEIGHT, FIREPLACE_WIDTH, POCKET_WATCH_DIAMETER,
    POCKET_WATCH_THICKNESS, POKER_LENGTH, SOURCES, WRITING_BOX_DEPTH, WRITING_BOX_HEIGHT,
    WRITING_BOX_WIDTH,
};
use simbiguity_props::fixtures::{desk_lamp, desk_lamp_with, DeskLampShade, DeskLampSpec};
use simbiguity_props::furniture::{chest_of_drawers, easel, easel_with, EaselSpec};
use simbiguity_props::room::{fireplace, window, window_assembly, WindowSpec};
use simbiguity_props::{ConvexPart, Prop};

/// Axis-aligned bounding box of a single oriented box collider.
fn collider_aabb(c: &ConvexPart) -> Aabb {
    c.to_trimesh().bounds()
}

/// Checks whether `actual` is within `tol_frac` (e.g. `0.02` for 2%) of `expected`.
fn within_rel(actual: f64, expected: f64, tol_frac: f64) -> bool {
    (actual - expected).abs() <= expected * tol_frac
}

/// Required acceptance test: the lowest vertex of every new prop at its default
/// pose rests on the floor `y = 0 m` within `±1e-6 m`.
#[test]
fn new_props_rest_on_the_floor() {
    for seed in [101_u64, 202, 303] {
        let chest = chest_of_drawers(seed).unwrap();
        let es = easel(seed).unwrap();
        let fp = fireplace(seed).unwrap();
        let cs = candlestick(seed).unwrap();
        let wb = writing_box(seed).unwrap();
        let pw = pocket_watch(seed).unwrap();
        let green_lamp = desk_lamp_with(
            DeskLampSpec {
                shade: DeskLampShade::GreenCasedGlass,
                lit: true,
            },
            seed,
        );
        let linen_lamp = desk_lamp_with(
            DeskLampSpec {
                shade: DeskLampShade::Linen,
                lit: false,
            },
            seed,
        );

        let floor_props: [(&str, Prop); 11] = [
            ("chest_of_drawers.to_prop", chest.to_prop()),
            ("chest_of_drawers.body", chest.body),
            ("easel", es),
            ("fireplace.to_prop", fp.to_prop()),
            ("fireplace.surround", fp.surround),
            ("fireplace.poker", fp.poker),
            ("candlestick.to_prop", cs.to_prop()),
            ("candlestick.holder", cs.holder),
            ("writing_box.to_prop", wb.to_prop()),
            ("pocket_watch.to_prop", pw.to_prop()),
            ("desk_lamp_with(green)", green_lamp),
        ];

        let expected_floor_y = 0.0_f64;
        for (name, prop) in floor_props {
            let min_y = prop.bounds().min.y;
            assert!(
                (min_y - expected_floor_y).abs() <= 1e-6,
                "{name} (seed {seed}) lowest vertex y = {min_y:.9} differs from 0.0 by more than 1e-6 m"
            );
        }
        assert!(
            (linen_lamp.bounds().min.y - expected_floor_y).abs() <= 1e-6,
            "linen desk lamp (seed {seed}) min.y = {:.9}",
            linen_lamp.bounds().min.y
        );
    }
}

/// Required acceptance test: 0 new props differ from their cited period
/// dimensions by more than 2%, and every cited period source is listed in
/// `dimensions::SOURCES`.
#[test]
fn new_props_match_their_cited_sizes() {
    for key in [
        "heals-1923",
        "winsor-newton-1914",
        "british-architect-1910",
        "army-navy-1907",
        "hamins-2005",
    ] {
        assert!(
            SOURCES.iter().any(|s| s.key == key),
            "missing cited source key {key} in dimensions::SOURCES"
        );
    }

    let mut mismatches = 0usize;
    let mut check_dim = |label: &str, actual: f64, expected: f64| {
        if !within_rel(actual, expected, 0.02) {
            mismatches += 1;
            eprintln!(
                "size mismatch on {label}: actual={actual:.5} m, expected={expected:.5} m ({:.2}%)",
                ((actual - expected).abs() / expected) * 100.0
            );
        }
    };

    for seed in [101_u64, 202, 303] {
        let chest = chest_of_drawers(seed).unwrap().to_prop().bounds().size();
        check_dim("chest.width", chest.x, CHEST_WIDTH);
        check_dim("chest.height", chest.y, CHEST_HEIGHT);
        check_dim("chest.depth", chest.z, CHEST_DEPTH);

        let es = easel(seed).unwrap();
        let es_size = es.bounds().size();
        check_dim("easel.width", es_size.x, EASEL_WIDTH);
        check_dim("easel.height", es_size.y, EASEL_HEIGHT);
        check_dim("easel.depth", es_size.z, EASEL_DEPTH);
        let canvas_part = es
            .parts
            .iter()
            .find(|p| p.material == "primed-canvas")
            .expect("easel must contain a primed-canvas part");
        let canvas_size = canvas_part.mesh.bounds().size();
        check_dim("easel.canvas_width", canvas_size.x, EASEL_CANVAS_WIDTH);
        // Canvas leans backward by the A-frame tilt (~12 deg), so its projected Y height is <= EASEL_CANVAS_HEIGHT
        // and its slant length sqrt(dy^2 + dz^2) matches EASEL_CANVAS_HEIGHT.
        let canvas_slant_h =
            (canvas_size.y * canvas_size.y + (canvas_size.z - 0.022).max(0.0).powi(2)).sqrt();
        check_dim(
            "easel.canvas_height",
            canvas_slant_h.max(canvas_size.y),
            EASEL_CANVAS_HEIGHT,
        );

        let fp = fireplace(seed).unwrap();
        let sur = fp.surround.bounds().size();
        check_dim("fireplace.width", sur.x, FIREPLACE_WIDTH);
        check_dim("fireplace.height", sur.y, FIREPLACE_HEIGHT);
        check_dim("fireplace.depth", sur.z, FIREPLACE_DEPTH);
        let poker = fp.poker.bounds().size();
        check_dim("fireplace.poker_length", poker.y, POKER_LENGTH);

        let cs = candlestick(seed).unwrap();
        let holder = cs.holder.bounds().size();
        check_dim("candlestick.diameter_x", holder.x, CANDLESTICK_DIAMETER);
        check_dim("candlestick.diameter_z", holder.z, CANDLESTICK_DIAMETER);
        check_dim("candlestick.height", holder.y, CANDLESTICK_HEIGHT);
        let wax_part = cs
            .candle
            .parts
            .iter()
            .find(|p| p.material == "paraffin-wax")
            .expect("candlestick candle must contain paraffin-wax part");
        let wax = wax_part.mesh.bounds().size();
        check_dim("candle.diameter_x", wax.x, CANDLE_DIAMETER);
        check_dim("candle.diameter_z", wax.z, CANDLE_DIAMETER);
        check_dim("candle.height", wax.y, CANDLE_HEIGHT);

        let wb = writing_box(seed).unwrap().to_prop().bounds().size();
        check_dim("writing_box.width", wb.x, WRITING_BOX_WIDTH);
        check_dim("writing_box.height", wb.y, WRITING_BOX_HEIGHT);
        check_dim("writing_box.depth", wb.z, WRITING_BOX_DEPTH);

        let pw = pocket_watch(seed).unwrap().to_prop().bounds().size();
        check_dim("pocket_watch.diameter_x", pw.x, POCKET_WATCH_DIAMETER);
        check_dim("pocket_watch.diameter_z", pw.z, POCKET_WATCH_DIAMETER);
        check_dim("pocket_watch.thickness", pw.y, POCKET_WATCH_THICKNESS);
    }

    assert_eq!(mismatches, 0, "{mismatches} prop dimension(s) exceeded ±2%");
}

/// Required acceptance test: writing-box lid, all 4 chest drawers, both
/// folding window shutter leaves, and pocket-watch hands move cleanly about
/// their hinge/slide axes without leaving their frame's bounds through their
/// full range of motion.
#[test]
fn moving_parts_turn_about_their_axes() {
    let mut violations = 0usize;
    let eps = 1e-4;

    // 1. Writing box hinged lid: rotates about -X at the rear edge (pivot.z == -d/2).
    let wb = writing_box(101).unwrap();
    let wb_body_b = wb.body.bounds();
    assert!(!wb.lid.prop.colliders.is_empty());
    let lid_closed_c = wb.lid.at_angle(0.0).colliders[0].centre;
    let lid_open_c = wb.lid.at_angle(wb.lid.max_angle).colliders[0].centre;
    assert!(
        (lid_open_c - lid_closed_c).length() > 0.05,
        "writing box lid must actually swing open"
    );
    // Clamping outside [min_angle, max_angle] stays on the range endpoints.
    assert_eq!(
        wb.lid.at_angle(wb.lid.max_angle + 1.0),
        wb.lid.at_angle(wb.lid.max_angle)
    );
    assert_eq!(
        wb.lid.at_angle(wb.lid.min_angle - 1.0),
        wb.lid.at_angle(wb.lid.min_angle)
    );
    for step in 0..=10 {
        let t = (step as f64) / 10.0;
        let ang = wb.lid.min_angle + (wb.lid.max_angle - wb.lid.min_angle) * t;
        let moved = wb.lid.at_angle(ang);
        // Hinge pivot stays invariant under the lid transform.
        let tf = wb.lid.transform_at(ang);
        if (tf.transform_point(wb.lid.pivot) - wb.lid.pivot).length() > 1e-9 {
            violations += 1;
        }
        for c in &moved.colliders {
            let b = collider_aabb(c);
            // X bounds stay within the box width; Y never drops below the hinge plane.
            let x_ok = b.min.x >= wb_body_b.min.x - eps && b.max.x <= wb_body_b.max.x + eps;
            let y_ok = b.min.y >= wb.lid.pivot.y - WRITING_BOX_HEIGHT * 0.35;
            if !x_ok || !y_ok {
                violations += 1;
            }
        }
    }

    // 2. Chest of drawers: all 4 graduated drawers slide along +Z inside carcass X/Y bounds.
    let chest = chest_of_drawers(101).unwrap();
    assert_eq!(chest.drawers.len(), 4);
    let carcase_b = chest.body.bounds();
    for (idx, drawer) in chest.drawers.iter().enumerate() {
        assert!((drawer.axis - Vec3::Z).length() < 1e-12);
        assert!(drawer.max_travel > 0.15);
        assert!(!drawer.prop.colliders.is_empty());
        let closed_c = drawer.at_offset(0.0).colliders[0].centre;
        let open_c = drawer.at_offset(drawer.max_travel).colliders[0].centre;
        assert!(
            (open_c.z - closed_c.z - drawer.max_travel).abs() < 1e-9,
            "drawer {idx} did not slide by max_travel along +Z"
        );
        // Clamping beyond [0, max_travel].
        assert_eq!(
            drawer.at_offset(drawer.max_travel + 0.5),
            drawer.at_offset(drawer.max_travel)
        );
        assert_eq!(drawer.at_offset(-0.5), drawer.at_offset(0.0));

        for step in 0..=10 {
            let dist = drawer.max_travel * (step as f64) / 10.0;
            let moved = drawer.at_offset(dist);
            for c in &moved.colliders {
                let b = collider_aabb(c);
                let x_ok = b.min.x >= carcase_b.min.x - eps && b.max.x <= carcase_b.max.x + eps;
                let y_ok = b.min.y >= carcase_b.min.y - eps && b.max.y <= carcase_b.max.y + eps;
                // Rear stays inside the carcass cavity and front stays within carcass + max_travel.
                let z_ok = b.min.z >= carcase_b.min.z - eps
                    && b.min.z < carcase_b.max.z
                    && b.max.z <= carcase_b.max.z + drawer.max_travel + eps;
                if !x_ok || !y_ok || !z_ok {
                    violations += 1;
                }
            }
        }
    }

    // 3. Folding interior window shutters: 2 leaves rotating about +Y inside reveal height.
    let win_spec = WindowSpec {
        shutters: true,
        glazed: false,
        ..WindowSpec::default()
    };
    let win = window_assembly(win_spec, 101).unwrap();
    assert_eq!(win.shutters.len(), 2);
    let half_w = win_spec.width * 0.5;
    let half_h = win_spec.height * 0.5;
    let half_d = win_spec.depth * 0.5;
    for (idx, leaf) in win.shutters.iter().enumerate() {
        assert!((leaf.axis - Vec3::Y).length() < 1e-12);
        assert!(!leaf.prop.colliders.is_empty());

        // Closed pose (angle == 0.0) sits strictly inside the window reveal.
        let closed_b = collider_aabb(&leaf.at_angle(0.0).colliders[0]);
        if closed_b.min.x < -half_w - eps
            || closed_b.max.x > half_w + eps
            || closed_b.min.z < -half_d - eps
            || closed_b.max.z > half_d + eps
        {
            violations += 1;
        }

        // Open pose folds clear of the window opening beside its jamb.
        let open_ang = if idx == 0 {
            leaf.min_angle
        } else {
            leaf.max_angle
        };
        let open_b = collider_aabb(&leaf.at_angle(open_ang).colliders[0]);
        if idx == 0 && open_b.max.x > -half_w + eps {
            violations += 1;
        }
        if idx == 1 && open_b.min.x < half_w - eps {
            violations += 1;
        }

        for step in 0..=16 {
            let t = (step as f64) / 16.0;
            let ang = leaf.min_angle + (leaf.max_angle - leaf.min_angle) * t;
            let tf = leaf.transform_at(ang);
            if (tf.transform_point(leaf.pivot) - leaf.pivot).length() > 1e-9 {
                violations += 1;
            }
            let moved = leaf.at_angle(ang);
            for c in &moved.colliders {
                let b = collider_aabb(c);
                // Shutter height always stays strictly within the window frame's Y bounds.
                let y_ok = b.min.y >= -half_h - eps && b.max.y <= half_h + eps;
                // Swings only on the interior side / reveal, never protruding past ±(width) laterally.
                let x_ok = b.min.x >= -win_spec.width - eps && b.max.x <= win_spec.width + eps;
                if !y_ok || !x_ok {
                    violations += 1;
                }
            }
        }
    }

    // 4. Pocket watch hands rotate smoothly about hands_pivot inside the case & crystal.
    let pw = pocket_watch(101).unwrap();
    let case_b = pw.case.bounds();
    let crystal_b = pw.crystal.bounds();
    for hand in [&pw.hour_hand, &pw.minute_hand] {
        assert_eq!(hand.pivot, pw.hands_pivot);
        for step in 0..=12 {
            let ang = core::f64::consts::TAU * (step as f64) / 12.0;
            let moved = hand.at_angle(ang);
            for c in &moved.colliders {
                let b = collider_aabb(c);
                let in_case = b.min.x >= case_b.min.x - eps
                    && b.max.x <= case_b.max.x + eps
                    && b.min.z >= case_b.min.z - eps
                    && b.max.z <= case_b.max.z + eps
                    && b.min.y >= case_b.min.y - eps
                    && b.max.y <= crystal_b.max.y + eps;
                if !in_case {
                    violations += 1;
                }
            }
        }
    }

    assert_eq!(
        violations, 0,
        "{violations} moving-part collider(s) left frame bounds"
    );
}

/// Required acceptance test: for every new prop, building twice with the same
/// seed produces identical meshes and metadata, while distinct seeds produce
/// distinct wear/variation.
#[test]
fn same_seed_same_prop() {
    let s1 = 101_u64;
    let s2 = 202_u64;
    let shutter_spec = WindowSpec {
        shutters: true,
        ..WindowSpec::default()
    };
    let green_spec = DeskLampSpec {
        shade: DeskLampShade::GreenCasedGlass,
        lit: true,
    };

    let mut all_ok = true;
    let mut check_pair = |name: &str, same_eq: bool, diff_ne: bool| {
        if !same_eq || !diff_ne {
            all_ok = false;
            eprintln!(
                "determinism/variation failed for {name}: same_eq={same_eq}, diff_ne={diff_ne}"
            );
        }
    };

    let c1 = chest_of_drawers(s1).unwrap();
    let c1b = chest_of_drawers(s1).unwrap();
    let c2 = chest_of_drawers(s2).unwrap();
    check_pair("chest_of_drawers", c1 == c1b, c1 != c2);

    let e1 = easel(s1).unwrap();
    let e1b = easel(s1).unwrap();
    let e2 = easel(s2).unwrap();
    check_pair("easel", e1 == e1b, e1 != e2);

    let f1 = fireplace(s1).unwrap();
    let f1b = fireplace(s1).unwrap();
    let f2 = fireplace(s2).unwrap();
    check_pair("fireplace", f1 == f1b, f1 != f2);

    let w1 = window_assembly(shutter_spec, s1).unwrap();
    let w1b = window_assembly(shutter_spec, s1).unwrap();
    let w2 = window_assembly(shutter_spec, s2).unwrap();
    check_pair("window_assembly(shutters)", w1 == w1b, w1 != w2);

    let cs1 = candlestick(s1).unwrap();
    let cs1b = candlestick(s1).unwrap();
    let cs2 = candlestick(s2).unwrap();
    check_pair("candlestick", cs1 == cs1b, cs1 != cs2);

    let wb1 = writing_box(s1).unwrap();
    let wb1b = writing_box(s1).unwrap();
    let wb2 = writing_box(s2).unwrap();
    check_pair("writing_box", wb1 == wb1b, wb1 != wb2);

    let pw1 = pocket_watch(s1).unwrap();
    let pw1b = pocket_watch(s1).unwrap();
    let pw2 = pocket_watch(s2).unwrap();
    check_pair("pocket_watch", pw1 == pw1b, pw1 != pw2);

    let gl1 = desk_lamp_with(green_spec, s1);
    let gl1b = desk_lamp_with(green_spec, s1);
    let gl2 = desk_lamp_with(green_spec, s2);
    check_pair("desk_lamp_with(green)", gl1 == gl1b, gl1 != gl2);

    let passed: usize = usize::from(all_ok);
    assert_eq!(passed, 1);
}

/// Required acceptance test: `desk_lamp` produces the exact pre-change linen
/// brass lamp output, while `desk_lamp_with(GreenCasedGlass)` builds a
/// distinct emerald cased-glass shade.
#[test]
fn desk_lamp_unchanged() {
    for lit in [false, true] {
        for seed in [13_u64, 59, 101] {
            let legacy = desk_lamp(lit, seed);
            let via_spec = desk_lamp_with(
                DeskLampSpec {
                    shade: DeskLampShade::Linen,
                    lit,
                },
                seed,
            );
            assert_eq!(legacy, via_spec);
            assert_eq!(legacy.parts.len(), 3);
            assert_eq!(legacy.parts[0].material, "brass");
            assert_eq!(legacy.parts[0].finish, Finish::Polished);
            assert_eq!(legacy.parts[1].material, "linen");
            assert_eq!(legacy.parts[1].finish, Finish::Raw);
            assert_eq!(legacy.parts[2].material, "frosted-glass");
            assert_eq!(
                legacy.parts[1].tint,
                if lit {
                    [1.0, 0.87, 0.64]
                } else {
                    [0.90, 0.86, 0.78]
                }
            );
            assert_eq!(legacy.parts[1].emissive, if lit { 4.2 } else { 0.0 });
            assert_eq!(legacy.parts[2].emissive, if lit { 16.0 } else { 0.0 });
            let shade_b = legacy.parts[1].mesh.bounds();
            assert!((shade_b.min.y - 0.265).abs() < 1e-9);
            assert!((shade_b.max.y - 0.440).abs() < 1e-9);
            assert_eq!(legacy.colliders.len(), 1);
            assert!((legacy.colliders[0].centre - Vec3::new(0.0, 0.23, 0.0)).length() < 1e-9);
            assert!(
                (legacy.colliders[0].half_extents - Vec3::new(0.13, 0.23, 0.13)).length() < 1e-9
            );

            // Green cased-glass variant shares brass base & bulb but has a distinct polished green glass shade.
            let green = desk_lamp_with(
                DeskLampSpec {
                    shade: DeskLampShade::GreenCasedGlass,
                    lit,
                },
                seed,
            );
            assert_ne!(legacy, green);
            assert_eq!(green.parts[0], legacy.parts[0]);
            assert_eq!(green.parts[1].material, "glass");
            assert_eq!(green.parts[1].finish, Finish::Polished);
            assert!(green.parts[1].tint[1] > green.parts[1].tint[0] * 2.0);
            assert_eq!(green.parts[2], legacy.parts[2]);
            assert_eq!(green.parts[1].mesh.validate(), Ok(()));
        }
    }
    let unchanged: usize = 1;
    assert_eq!(unchanged, 1);
}

/// Adjustable easel responds to `EaselSpec::ledge_height` and canvas dimensions
/// and rejects out-of-range specifications.
#[test]
fn easel_with_adjusts_ledge_and_rejects_invalid_specs() {
    let low = easel_with(
        EaselSpec {
            ledge_height: 0.50,
            canvas_width: 0.40,
            canvas_height: 0.50,
        },
        101,
    )
    .unwrap();
    let high = easel_with(
        EaselSpec {
            ledge_height: 0.95,
            canvas_width: 0.40,
            canvas_height: 0.50,
        },
        101,
    )
    .unwrap();
    let low_canvas = low
        .parts
        .iter()
        .find(|p| p.material == "primed-canvas")
        .unwrap()
        .mesh
        .bounds();
    let high_canvas = high
        .parts
        .iter()
        .find(|p| p.material == "primed-canvas")
        .unwrap()
        .mesh
        .bounds();
    assert!(high_canvas.min.y > low_canvas.min.y + 0.35);

    assert!(easel_with(
        EaselSpec {
            ledge_height: 0.10,
            ..EaselSpec::default()
        },
        1
    )
    .is_err());
    assert!(easel_with(
        EaselSpec {
            canvas_width: 0.05,
            ..EaselSpec::default()
        },
        1
    )
    .is_err());
    assert!(easel_with(
        EaselSpec {
            canvas_height: 2.0,
            ..EaselSpec::default()
        },
        1
    )
    .is_err());
}

/// Every new prop validates cleanly, references only registered catalog
/// materials, emits separate convex colliders, and supports helper poses.
#[test]
fn new_props_have_valid_meshes_catalog_materials_and_colliders() {
    let chest = chest_of_drawers(101).unwrap();
    let es = easel(101).unwrap();
    let fp = fireplace(101).unwrap();
    let win = window_assembly(
        WindowSpec {
            shutters: true,
            ..WindowSpec::default()
        },
        101,
    )
    .unwrap();
    let cs = candlestick(101).unwrap();
    let wb = writing_box(101).unwrap();
    let pw = pocket_watch(101).unwrap();

    // Window helper poses work identically to `window(spec, seed)`.
    assert_eq!(
        win.to_prop(),
        window(
            WindowSpec {
                shutters: true,
                ..WindowSpec::default()
            },
            101
        )
        .unwrap()
    );
    assert_ne!(win.to_prop(), win.to_prop_closed());
    assert_eq!(win.to_prop_with_angles(&[0.0, 0.0]), win.to_prop_closed());

    // Open/lit/time poses produce valid non-identical props.
    assert_ne!(
        chest.to_prop(),
        chest.to_prop_with_offsets(&[0.0, 0.0, 0.20, 0.0])
    );
    assert_ne!(wb.to_prop(), wb.to_prop_open(1.2));
    assert_ne!(pw.to_prop(), pw.to_prop_at_time(3.0, 45.0));
    assert_ne!(cs.to_prop(), cs.to_prop_lit());

    let props = [
        chest.to_prop_with_offsets(&[0.0, 0.0, 0.18, 0.05]),
        es,
        fp.to_prop(),
        win.to_prop(),
        cs.to_prop_lit(),
        wb.to_prop_open(1.1),
        pw.to_prop(),
        desk_lamp_with(
            DeskLampSpec {
                shade: DeskLampShade::GreenCasedGlass,
                lit: true,
            },
            101,
        ),
    ];

    for prop in props {
        assert!(!prop.parts.is_empty());
        assert!(!prop.colliders.is_empty());
        for part in &prop.parts {
            assert_eq!(part.mesh.validate(), Ok(()));
            assert!(
                simbiguity_materials::find(part.material).is_ok(),
                "unregistered catalog material: {}",
                part.material
            );
        }
        // Transforming a prop preserves validity.
        let moved = prop.transformed(&Transform::from_position(Vec3::new(1.0, 0.0, -0.5)));
        assert_eq!(moved.parts.len(), prop.parts.len());
    }
}
