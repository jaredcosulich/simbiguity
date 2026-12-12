#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::public_api::{
        api_dir, crate_name, differences, expected_listing, first_difference, identifier,
        is_test_file, scan, tidy_use, write_all,
    };
    use crate::repo_root;

    /// The committed `api/<crate>.txt` listings match what the source says
    /// today. If this fails, a public name changed: run
    /// `cargo run -p xtask -- public-api`, read the diff, and note the
    /// change in CHANGELOG.md so outside programs learn about it.
    #[test]
    fn public_api_listing_matches() {
        let stale = differences(&repo_root()).expect("crates/ and api/ are readable");
        assert_eq!(
            stale.len(),
            0,
            "public API changed without updating api/:\n  {}",
            stale.join("\n  ")
        );
    }

    /// Against a scratch repository with one crate: `write_all` writes
    /// `api/<crate>.txt` exactly as `expected_listing` describes it, after
    /// which `differences` finds nothing; change the source and the stale
    /// listing is reported by name. This is the whole public-api round trip.
    #[test]
    fn write_all_then_differences_round_trip() {
        let root = std::env::temp_dir().join(format!("xtask-public-api-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let krate = root.join("crates").join("demo");
        std::fs::create_dir_all(krate.join("src")).expect("scratch crate");
        std::fs::write(krate.join("Cargo.toml"), "[package]\nname = \"demo\"\n").expect("write");
        std::fs::write(krate.join("src/lib.rs"), "pub fn hello() {}\n").expect("write");

        write_all(&root).expect("listings are written");
        let file = api_dir(&root).join("demo.txt");
        assert_eq!(api_dir(&root), root.join("api"));
        let written = std::fs::read_to_string(&file).expect("api/demo.txt exists");
        assert_eq!(written, expected_listing("demo", &krate).expect("listing"));
        assert!(written.contains("lib.rs: pub fn hello()"), "{written}");
        assert_eq!(differences(&root).expect("readable").len(), 0);

        std::fs::write(krate.join("src/lib.rs"), "pub fn goodbye() {}\n").expect("write");
        let stale = differences(&root).expect("readable");
        assert_eq!(stale.len(), 1, "{stale:?}");
        assert!(
            stale[0].contains("api/demo.txt is out of date"),
            "{stale:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A public function, struct and const are listed by signature, with
    /// the body and the private helper left out: only names an outside
    /// program can call belong in the listing.
    #[test]
    fn scan_lists_pub_items_and_skips_private_ones() {
        let src = "pub fn volts(r: f64) -> f64 {\n    r * 2.0\n}\nfn helper() {}\n\
                   pub struct Ohm(pub f64);\npub const G: f64 = 9.81;\n";
        assert_eq!(
            scan(src),
            vec![
                "pub fn volts(r: f64) -> f64",
                "pub struct Ohm(pub f64)",
                "pub const G: f64 = 9.81",
            ]
        );
    }

    /// Methods are labelled with the `impl` they live in, so two types'
    /// `new` functions don't read as the same item.
    #[test]
    fn scan_labels_methods_with_their_impl() {
        let src = "impl World {\n    pub fn new() -> Self {\n        World\n    }\n    fn hidden() {}\n}\n";
        assert_eq!(scan(src), vec!["impl World :: pub fn new() -> Self"]);
    }

    /// Enum variants and trait methods are public without the word `pub`,
    /// so the scanner lists them too: adding a variant breaks an outside
    /// program's exhaustive `match`.
    #[test]
    fn scan_lists_enum_variants_and_trait_methods() {
        let src = "pub enum Mode {\n    Fast,\n    Slow(u8),\n}\npub trait Step {\n    fn step(&mut self);\n}\n";
        assert_eq!(
            scan(src),
            vec![
                "pub enum Mode",
                "Mode :: Fast",
                "Mode :: Slow(u8)",
                "pub trait Step",
                "Step :: fn step(&mut self)",
            ]
        );
    }

    /// A signature split over several lines (as `cargo fmt` writes long
    /// ones) is joined into one listing line.
    #[test]
    fn scan_joins_multi_line_signatures() {
        let src = "pub fn try_add(\n    &mut self,\n    a: NodeId,\n) -> Result<Id, Error> {\n    todo!()\n}\n";
        assert_eq!(
            scan(src),
            vec!["pub fn try_add(&mut self, a: NodeId) -> Result<Id, Error>"]
        );
    }

    /// Test modules are not public API, even when they hold `pub` items.
    #[test]
    fn scan_skips_test_modules() {
        let src = "pub fn real() {}\n#[cfg(test)]\nmod tests {\n    pub fn fixture() {}\n}\n";
        assert_eq!(scan(src), vec!["pub fn real()"]);
    }

    /// A `pub use` keeps its whole braced list on one tidy line: the
    /// re-exported names are exactly what an outside program imports.
    #[test]
    fn tidy_use_keeps_the_braced_names() {
        assert_eq!(
            tidy_use("pub use error::{ CircuitError,   Other, };"),
            "pub use error::{CircuitError, Other}"
        );
        assert_eq!(tidy_use("pub use world::World;"), "pub use world::World");
    }

    /// The failure message names the first line that differs, or says one
    /// listing is longer when they agree as far as both go.
    #[test]
    fn first_difference_names_the_changed_line() {
        assert_eq!(
            first_difference("a\nb\n", "a\nc\n"),
            "source has `b`, listing has `c`"
        );
        assert_eq!(
            first_difference("a\nb\n", "a\n"),
            "one listing is longer than the other"
        );
    }

    /// `*_tests.rs` files and `tests.rs` modules hold test code only, so
    /// the listing skips them; ordinary modules are kept.
    #[test]
    fn is_test_file_spots_test_only_files() {
        assert!(is_test_file("view_tests.rs"));
        assert!(is_test_file("tests.rs"));
        assert!(is_test_file("solver/tests.rs"));
        assert!(!is_test_file("netlist.rs"));
        assert!(!is_test_file("contests.rs"));
    }

    /// The identifier reader stops at the first character that can't be
    /// part of a Rust name; the crate name is the directory's last part.
    #[test]
    fn identifier_and_crate_name_read_names() {
        assert_eq!(identifier("WaveError { Bad }"), "WaveError");
        assert_eq!(identifier("solve_dc<T>"), "solve_dc");
        assert_eq!(identifier("{ x }"), "");
        assert_eq!(
            crate_name(Path::new("/repo/crates/simbiguity-physics")),
            "simbiguity-physics"
        );
    }

    /// Braces inside JSON string literals (like `out.push_str("{\"a\":")`
    /// paired with `out.push('}')`) must not unbalance the block scanner and
    /// hide later `pub fn` items in the same file.
    #[test]
    fn scan_ignores_braces_inside_string_and_char_literals() {
        let src = "pub fn first(out: &mut String) {\n\
                       out.push_str(\"{\\\"k\\\":\");\n\
                       out.push('}');\n\
                   }\n\
                   pub fn second() -> u32 {\n\
                       1\n\
                   }\n";
        assert_eq!(
            scan(src),
            vec!["pub fn first(out: &mut String)", "pub fn second() -> u32"]
        );
    }
}
