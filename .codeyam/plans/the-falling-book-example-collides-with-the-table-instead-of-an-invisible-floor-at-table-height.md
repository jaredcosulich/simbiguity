---
title: "The falling-book example collides with the table instead of an invisible floor at table height"
mode: backend
createdAt: "2026-12-26T22:42:43Z"
source: manual
---

## Summary

The README sends new users first to `crates/simbiguity/examples/room_with_a_falling_book.rs`. That example tells them something false about the engine. The table is drawn, but physics never sees it. Instead the example moves the world's single ground plane up to the table top (0.75 m), so the book "lands on the table" by landing on an invisible floor that stretches across the whole room. Drop the book a little to one side and it hangs in mid-air at table height. The example's own comment says "Physics collides rigid bodies with one flat ground plane". That stopped being true once the physics crate gained static triangle-mesh colliders (`World.statics`, `StaticBody`, `MeshCollider`), which `simbiguity-physics` already tests on exactly this case: a book-sized box resting on a table built from triangles. This plan makes the example collide with the table itself: the ground goes back to the floor (y = 0), and the table becomes a static mesh collider. The example and its comment then teach the real API.

## Investigation

- **README** (`README.md`, the "Then read [`room_with_a_falling_book.rs`]…" paragraph): this is the first worked example a new user reads.
- **The example** (`crates/simbiguity/examples/room_with_a_falling_book.rs`):
  - The table is a solid block, `TriMesh::cuboid(TABLE)` with `TABLE = (1.2, 0.75, 0.6)`.
  - Section "3. Physics" (around line 164) says "Physics collides rigid bodies with one flat ground plane. The book only ever meets the table, so the plane goes at the table top". It then sets `world.ground = Some(Ground { y: table_top, … })`.
  - `resting_height` is `book_state.position.y - table_top` (line 189).
- **The example's test** (`the_book_falls_and_comes_to_rest_on_the_table`, around line 263) asserts `resting_height ≈ BOOK.y / 2 ± 0.001` and `meshes == 4`. It passes either way, because it cannot tell a table from a floor at table height.
- **Static colliders already exist:**
  - `World.statics: Vec<StaticBody>` is documented as "Room geometry (triangle meshes) the rigid bodies collide with" (`crates/simbiguity-physics/src/world.rs:168`).
  - `StaticBody::new(MeshCollider)` carries friction, restitution and material (`crates/simbiguity-physics/src/surface.rs`).
  - `MeshCollider` is a BVH triangle mesh (`crates/simbiguity-physics/src/mesh_collider.rs`).
- **A proven pattern:** `box_on_static_mesh_table_rests` (`crates/simbiguity-physics/src/contact_tests.rs:216`) builds a table from triangles (a 5 cm top and four 10 cm legs) and shows a book-sized box resting on it to 1e-3.
- **Furniture geometry exists too, but the bridge does not:** `simbiguity_props::furniture::table` returns `Prop.colliders: Vec<ConvexPart>` with `ConvexPart::to_trimesh()` (`crates/simbiguity-props/src/lib.rs:131`). Its docs say world builders convert these into a `StaticBody`, but no conversion helper exists yet. `simbiguity-props` deliberately has no physics dependency.
- `scripts/check-examples.sh` requires this example to exist and builds it.

## Key Decisions

- **Use the table mesh the example already draws as its collider.** `MeshCollider::new` takes the same `TriMesh::cuboid(TABLE)`, translated to stand on the floor, and it goes into `world.statics`. A single mesh feeds both what is drawn and what collides. That is the lesson the example should teach, and it adds no new API.
- **The ground goes back to the floor.** `Ground { y: 0.0 }`. A book that misses the table now falls to the floor.
- **No props→physics helper in this plan.** `StaticBody::from_convex_parts` would need a crate that depends on both props and physics, and the example does not use props. It belongs in its own plan when a demo needs props furniture to collide.
- **Measure from the table top.** `resting_height` stays relative to the table top, so the existing 2 cm assertion keeps its meaning.

## Implementation

### 1. Collide with the table, not a raised floor

**File**: `crates/simbiguity/examples/room_with_a_falling_book.rs`

- Set the ground to y = 0.
- Build the table's `MeshCollider` from the drawn table mesh, translated to its standing position.
- Push `StaticBody::new(collider)` with oak's friction and restitution into `world.statics`.
- Rewrite the section-3 comment to describe static mesh colliders.
- Factor the drop position into `run_with_drop(x_offset)`, keeping `run()` as the centred case, so that tests can drop the book beside the table.

### 2. Tests in the example

**File**: `crates/simbiguity/examples/room_with_a_falling_book.rs`

- Keep `the_book_falls_and_comes_to_rest_on_the_table` unchanged.
- Add the reproduction test below.
- Add one more test: a book dropped half over the table edge tips off and ends on the floor, or rests tilted on the table edge. Assert on what the physics reports, rather than hard-coding a result before it is observed.

### 3. README

**File**: `README.md`

If the one-line description of the example mentions how it collides, update it so it stays accurate.

## Reused existing code

- `StaticBody` (`crates/simbiguity-physics/src/surface.rs`), `MeshCollider` (`crates/simbiguity-physics/src/mesh_collider.rs`), `World.statics` (`crates/simbiguity-physics/src/world.rs`)
- The table-from-triangles pattern in `box_on_static_mesh_table_rests` (`crates/simbiguity-physics/src/contact_tests.rs`)
- `TriMesh::cuboid`, already used by the example

## Reproduction Test

A book dropped beside the table should fall to the floor. Today it stops in mid-air at table height, because the "table" is a floor plane raised to 0.75 m.

**Target**: `crates/simbiguity/examples/room_with_a_falling_book.rs` (its `#[cfg(test)]` module). Run with `codeyam-editor editor refresh-tests --test a_book_dropped_beside_the_table_falls_to_the_floor`.

```rust
/// A book dropped clear of the table must land on the floor, not on an
/// invisible plane at table height: this is what proves the table, and not
/// a raised ground, is what the book collides with.
#[test]
fn a_book_dropped_beside_the_table_falls_to_the_floor() {
    let o = run_with_drop(TABLE.x).expect("valid world");
    let above_floor = o.resting_height + TABLE.y;
    assert!(
        (above_floor - BOOK.y * 0.5).abs() < 0.001,
        "the book rests {above_floor} m above the floor"
    );
}
```

Status: PROPOSED. Confirm it is red at execution. Expected failure: the book rests at about 0.77 m above the floor (`resting_height` ≈ 0.02), so the assertion reports roughly 0.77 against 0.02. `run_with_drop` is the refactor in step 1, so the test cannot compile until that refactor exists. Make the refactor first with the ground plane unchanged, then watch the test go red.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `a_book_dropped_beside_the_table_falls_to_the_floor` | 0.02 | ±0.001 | required | metres above the floor, half the 4 cm book |
| `the_book_falls_and_comes_to_rest_on_the_table` | 0.02 | ±0.001 | required | metres above the table top, unchanged |

## Scenarios to Demonstrate

- Centred drop: the book settles flat on the table top.
- Drop beside the table: the book falls to the floor.
- Drop over the edge: what the book does is reported as observed.