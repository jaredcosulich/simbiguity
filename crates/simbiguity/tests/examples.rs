//! The examples' own tests, run as an integration test.
//!
//! Each example in `examples/` prints numbers a reader can check (a book
//! coming to rest on a table, a table of drops that never pass through
//! paper), and keeps a `mod tests` that checks those numbers. Including the
//! example files here as modules compiles those tests into this test binary,
//! so `cargo test` runs them on every test run, not only when someone runs
//! the example. Each example's `main` is unused here, which is expected.

#[allow(dead_code)]
#[path = "../examples/drop_table.rs"]
mod drop_table;

#[allow(dead_code)]
#[path = "../examples/room_with_a_falling_book.rs"]
mod room_with_a_falling_book;

#[allow(dead_code)]
#[path = "../examples/shared_room_mesh.rs"]
mod shared_room_mesh;

#[allow(dead_code)]
#[path = "../examples/valley_fire.rs"]
mod valley_fire;

#[allow(dead_code)]
#[path = "../examples/coupling_recipes.rs"]
mod coupling_recipes;
