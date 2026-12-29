//! The plain-text level format and its parser.
//!
//! Each level is a small text file, one keyword per line, for example:
//!
//! ```text
//! id level_1
//! title First light
//! grid 6 4
//! fixed battery 0 1 rot 0 emf 9
//! fixed bulb 4 1 rot 90 volts 9 watts 3
//! palette wire 6
//! goal lit_bulbs 1
//! solution wire 1 1 2 1
//! ```
//!
//! Lines starting with `#` are comments. Keeping levels as text means a
//! learner can read, edit and write their own.

use crate::cell_spec::{parse_cell_keys, parse_part_values};
pub use crate::cell_spec::{parse_chemistry, CellSpec};
use crate::PartKind;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Why a level file could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LevelError {
    /// A line or word was not understood (unknown keyword, part kind or level id).
    ParseError,
    /// A goal line could not be understood.
    InvalidGoal,
    /// The board layout does not make sense.
    InvalidLayout,
    /// A keyword line is missing a value it needs; `line` is the offending line.
    MissingValue {
        /// The text of the line that was missing a value.
        line: String,
    },
}

/// A part the level places on the board that the player cannot move or remove.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelFixedPart {
    /// What kind of part it is (battery, bulb, ...).
    pub kind: PartKind,
    /// Grid column of the part's first terminal.
    pub x: i32,
    /// Grid row of the part's first terminal.
    pub y: i32,
    /// Rotation in degrees (0, 90, 180 or 270); sets which way the second terminal points.
    pub rot: i32,
    /// The part's main value: volts for a battery, ohms for a resistor, rated volts
    /// for a bulb, farads for a capacitor, henries for an inductor, or above 0.5
    /// for a closed switch.
    pub v1: f64,
    /// A second value where a part needs one: a bulb's rated power in watts
    /// (0 means the default of 3 W).
    pub v2: f64,
    /// Optional battery cell chemistry and state of charge (when `chem` was given).
    pub cell: Option<CellSpec>,
}

/// A wire as a path of grid points; each neighbouring pair of points is one wire segment.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelSolutionWire {
    /// The `(x, y)` grid points the wire passes through, in order.
    pub points: Vec<(i32, i32)>,
}

/// A part the player places (or that a reference solution places) on the board.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelSolutionPart {
    /// What kind of part it is.
    pub kind: PartKind,
    /// Grid column of the part's first terminal.
    pub x: i32,
    /// Grid row of the part's first terminal.
    pub y: i32,
    /// Rotation in degrees (0, 90, 180 or 270).
    pub rot: i32,
    /// The part's value, with the same meaning as [`LevelFixedPart::v1`].
    pub v1: f64,
    /// Optional battery cell chemistry and state of charge (when `chem` was given).
    pub cell: Option<CellSpec>,
}

/// One puzzle level, as read from its text file.
#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    /// Short unique name of the level, for example `level_1`.
    pub id: String,
    /// The title shown to the player.
    pub title: String,
    /// A one-line nudge shown to a player who is stuck.
    pub hint: String,
    /// Board size as `(columns, rows)` of grid points.
    pub grid: (i32, i32),
    /// Parts already on the board that the player cannot change.
    pub fixed_parts: Vec<LevelFixedPart>,
    /// The parts the player may place, and how many of each.
    pub palette: Vec<(PartKind, usize)>,
    /// Optional cell specification for each corresponding entry in `palette`.
    pub palette_cells: Vec<Option<CellSpec>>,
    /// The goals, as text understood by [`crate::CircuitGoal::parse`].
    pub goals: Vec<String>,
    /// The wires of a known-good answer, used to prove the level is solvable.
    pub solution_wires: Vec<LevelSolutionWire>,
    /// The parts of a known-good answer.
    pub solution_parts: Vec<LevelSolutionPart>,
}

impl Level {
    /// Returns the cell specification from the level's `palette battery ...`
    /// entry, if the palette supplies a battery cell with a chemistry.
    pub fn palette_battery_cell(&self) -> Option<CellSpec> {
        self.palette
            .iter()
            .zip(self.palette_cells.iter())
            .find_map(|((kind, _), cell)| (*kind == PartKind::Battery).then_some(*cell).flatten())
    }
}

/// Turns a part name from a level file (`battery`, `bulb`, `resistor`, `switch`,
/// `wire`) into a [`PartKind`].
pub fn parse_part_kind(s: &str) -> Result<PartKind, LevelError> {
    match s {
        "battery" => Ok(PartKind::Battery),
        "bulb" => Ok(PartKind::Bulb),
        "resistor" => Ok(PartKind::Resistor),
        "switch" => Ok(PartKind::Switch),
        "wire" => Ok(PartKind::Wire),
        _ => Err(LevelError::ParseError),
    }
}

/// Reads the words of a `fixed <kind> <x> <y> rot <deg> [key val ...]` line.
/// The numeric values are optional and default to 0; battery lines may also
/// include `chem <name>`, `ah <capacity>`, and `soc <0..=1>`.
pub fn parse_fixed_part(parts: &[&str]) -> Result<LevelFixedPart, LevelError> {
    if parts.len() < 6 {
        return Err(LevelError::ParseError);
    }
    let kind = parse_part_kind(parts[1])?;
    let x = parts
        .get(2)
        .and_then(|s| s.parse().ok())
        .ok_or(LevelError::ParseError)?;
    let y = parts
        .get(3)
        .and_then(|s| s.parse().ok())
        .ok_or(LevelError::ParseError)?;
    let rot = parts
        .get(5)
        .and_then(|s| s.parse().ok())
        .ok_or(LevelError::ParseError)?;
    let trailing = parts.get(6..).unwrap_or(&[]);
    let cell = parse_cell_keys(kind, trailing)?;
    let (v1, v2) = parse_part_values(trailing);
    Ok(LevelFixedPart {
        kind,
        x,
        y,
        rot,
        v1,
        v2,
        cell,
    })
}

/// Reads the words of a `palette <kind> <count> [chem <name> ah <cap> soc <0..=1>]`
/// line: how many of a part the player may use. Battery entries may include cell
/// keys, which are validated here.
pub fn parse_palette_entry(parts: &[&str]) -> Result<(PartKind, usize), LevelError> {
    let (kind, count, _) = parse_palette_entry_with_cell(parts)?;
    Ok((kind, count))
}

/// Like [`parse_palette_entry`], also returning any optional [`CellSpec`] attached
/// to a `palette battery` line.
pub fn parse_palette_entry_with_cell(
    parts: &[&str],
) -> Result<(PartKind, usize, Option<CellSpec>), LevelError> {
    if parts.len() < 3 {
        return Err(LevelError::ParseError);
    }
    let kind = parse_part_kind(parts[1])?;
    let count = parts
        .get(2)
        .and_then(|s| s.parse().ok())
        .ok_or(LevelError::ParseError)?;
    let trailing = parts.get(3..).unwrap_or(&[]);
    let cell = parse_cell_keys(kind, trailing)?;
    Ok((kind, count, cell))
}

/// Reads the words of a `solution part <kind> <x> <y> rot <deg> [key val ...]` line.
/// The value is optional and defaults to 0; battery lines may include `chem`, `ah`
/// and `soc`.
pub fn parse_solution_part(parts: &[&str]) -> Result<LevelSolutionPart, LevelError> {
    if parts.len() < 7 {
        return Err(LevelError::ParseError);
    }
    let kind = parse_part_kind(parts[2])?;
    let x = parts
        .get(3)
        .and_then(|s| s.parse().ok())
        .ok_or(LevelError::ParseError)?;
    let y = parts
        .get(4)
        .and_then(|s| s.parse().ok())
        .ok_or(LevelError::ParseError)?;
    let rot = parts
        .get(6)
        .and_then(|s| s.parse().ok())
        .ok_or(LevelError::ParseError)?;
    let trailing = parts.get(7..).unwrap_or(&[]);
    let cell = parse_cell_keys(kind, trailing)?;
    let (v1, _) = parse_part_values(trailing);
    Ok(LevelSolutionPart {
        kind,
        x,
        y,
        rot,
        v1,
        cell,
    })
}

/// Loads one of the built-in levels by number, `"1"` to `"9"`.
/// The level files are compiled into the crate, so no file system is needed.
pub fn load_level(id: &str) -> Result<Level, LevelError> {
    let content = match id {
        "1" => include_str!("../levels/level_1.txt"),
        "2" => include_str!("../levels/level_2.txt"),
        "3" => include_str!("../levels/level_3.txt"),
        "4" => include_str!("../levels/level_4.txt"),
        "5" => include_str!("../levels/level_5.txt"),
        "6" => include_str!("../levels/level_6.txt"),
        "7" => include_str!("../levels/level_7.txt"),
        "8" => include_str!("../levels/level_8.txt"),
        "9" => include_str!("../levels/level_9.txt"),
        _ => return Err(LevelError::ParseError),
    };
    parse_level(content)
}

/// Parses the full text of a level file into a [`Level`].
///
/// Consecutive `solution wire` segments that join end-to-start are merged into
/// one wire. A level without an `id` line is rejected.
pub fn parse_level(content: &str) -> Result<Level, LevelError> {
    let mut level = Level {
        id: String::new(),
        title: String::new(),
        hint: String::new(),
        grid: (10, 10),
        fixed_parts: Vec::new(),
        palette: Vec::new(),
        palette_cells: Vec::new(),
        goals: Vec::new(),
        solution_wires: Vec::new(),
        solution_parts: Vec::new(),
    };

    let mut current_wire: Option<Vec<(i32, i32)>> = None;

    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        let cmd = parts
            .first()
            .ok_or_else(|| LevelError::MissingValue { line: line.into() })?;
        match *cmd {
            "id" => {
                level.id = (*parts
                    .get(1)
                    .ok_or_else(|| LevelError::MissingValue { line: line.into() })?)
                .to_string()
            }
            "title" => {
                if parts.len() < 2 {
                    return Err(LevelError::MissingValue { line: line.into() });
                }
                level.title = parts[1..].join(" ");
            }
            "hint" => {
                if parts.len() < 2 {
                    return Err(LevelError::MissingValue { line: line.into() });
                }
                level.hint = parts[1..].join(" ");
            }
            "grid" => {
                level.grid = (
                    parts
                        .get(1)
                        .and_then(|s| s.parse().ok())
                        .ok_or_else(|| LevelError::MissingValue { line: line.into() })?,
                    parts
                        .get(2)
                        .and_then(|s| s.parse().ok())
                        .ok_or_else(|| LevelError::MissingValue { line: line.into() })?,
                );
            }
            "fixed" => {
                level.fixed_parts.push(
                    parse_fixed_part(&parts)
                        .map_err(|_| LevelError::MissingValue { line: line.into() })?,
                );
            }
            "palette" => {
                let (kind, count, cell) = parse_palette_entry_with_cell(&parts)
                    .map_err(|_| LevelError::MissingValue { line: line.into() })?;
                level.palette.push((kind, count));
                level.palette_cells.push(cell);
            }
            "goal" => {
                if parts.len() < 2 {
                    return Err(LevelError::MissingValue { line: line.into() });
                }
                level.goals.push(parts[1..].join(" "));
            }
            "solution" => {
                let sol_type = parts
                    .get(1)
                    .ok_or_else(|| LevelError::MissingValue { line: line.into() })?;
                if *sol_type == "wire" {
                    let x1 = parts
                        .get(2)
                        .and_then(|s| s.parse().ok())
                        .ok_or_else(|| LevelError::MissingValue { line: line.into() })?;
                    let y1 = parts
                        .get(3)
                        .and_then(|s| s.parse().ok())
                        .ok_or_else(|| LevelError::MissingValue { line: line.into() })?;
                    let x2 = parts
                        .get(4)
                        .and_then(|s| s.parse().ok())
                        .ok_or_else(|| LevelError::MissingValue { line: line.into() })?;
                    let y2 = parts
                        .get(5)
                        .and_then(|s| s.parse().ok())
                        .ok_or_else(|| LevelError::MissingValue { line: line.into() })?;

                    if let Some(mut w) = current_wire.take() {
                        if w.last() == Some(&(x1, y1)) {
                            w.push((x2, y2));
                            current_wire = Some(w);
                        } else {
                            level.solution_wires.push(LevelSolutionWire { points: w });
                            current_wire = Some(alloc::vec![(x1, y1), (x2, y2)]);
                        }
                    } else {
                        current_wire = Some(alloc::vec![(x1, y1), (x2, y2)]);
                    }
                } else if *sol_type == "part" {
                    level.solution_parts.push(
                        parse_solution_part(&parts)
                            .map_err(|_| LevelError::MissingValue { line: line.into() })?,
                    );
                }
            }
            _ => return Err(LevelError::ParseError),
        }
    }
    if let Some(w) = current_wire {
        level.solution_wires.push(LevelSolutionWire { points: w });
    }
    if level.id.is_empty() {
        return Err(LevelError::ParseError);
    }
    Ok(level)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that parsing a valid part kind string works.
    #[test]
    fn parse_part_kind_valid() {
        assert_eq!(parse_part_kind("battery"), Ok(PartKind::Battery));
        assert_eq!(parse_part_kind("bulb"), Ok(PartKind::Bulb));
        assert_eq!(parse_part_kind("resistor"), Ok(PartKind::Resistor));
        assert_eq!(parse_part_kind("switch"), Ok(PartKind::Switch));
        assert_eq!(parse_part_kind("wire"), Ok(PartKind::Wire));
    }

    /// Verifies that parsing an invalid part kind string returns an error.
    #[test]
    fn parse_part_kind_invalid() {
        assert_eq!(parse_part_kind("unknown"), Err(LevelError::ParseError));
    }

    /// Verifies parsing a fixed part line array.
    #[test]
    fn parse_fixed_part_valid() {
        let parts = [
            "fixed", "battery", "1", "2", "rot", "90", "v1", "12.0", "v2", "0.0",
        ];
        let fixed = parse_fixed_part(&parts).unwrap();
        assert_eq!(fixed.kind, PartKind::Battery);
        assert_eq!(fixed.x, 1);
        assert_eq!(fixed.y, 2);
        assert_eq!(fixed.rot, 90);
        assert_eq!(fixed.v1, 12.0);
        assert_eq!(fixed.v2, 0.0);
    }

    /// Verifies parsing a palette entry line array.
    #[test]
    fn parse_palette_entry_valid() {
        let parts = ["palette", "wire", "10"];
        let pal = parse_palette_entry(&parts).unwrap();
        assert_eq!(pal, (PartKind::Wire, 10));
    }

    /// Verifies parsing a solution part line array.
    #[test]
    fn parse_solution_part_valid() {
        let parts = [
            "solution", "part", "switch", "3", "4", "rot", "180", "v1", "1.0",
        ];
        let sol = parse_solution_part(&parts).unwrap();
        assert_eq!(sol.kind, PartKind::Switch);
        assert_eq!(sol.x, 3);
        assert_eq!(sol.y, 4);
        assert_eq!(sol.rot, 180);
        assert_eq!(sol.v1, 1.0);
    }

    /// Verifies that missing required values yield the appropriate error instead of panicking.
    #[test]
    fn missing_values_return_errors() {
        let keywords = [
            "id", "title", "hint", "grid", "fixed", "palette", "goal", "solution",
        ];
        for k in keywords {
            let res = parse_level(k);
            assert_eq!(res, Err(LevelError::MissingValue { line: k.into() }));
        }
    }

    /// Fuzzes the parser with random input to ensure it never panics on malformed lines.
    #[test]
    fn parse_level_never_panics_on_random_fuzz() {
        use simbiguity_core::rng::Rng;
        let mut rng = Rng::new(0x12345678);
        let keywords = [
            "id", "title", "hint", "grid", "fixed", "palette", "goal", "solution", "wire", "part",
            "battery", "bulb", "resistor", "switch", "rot", "v1", "v2",
        ];
        for _ in 0..2000 {
            let mut line = String::new();
            let words = rng.range_u32(1, 10);
            for _ in 0..words {
                if rng.chance(0.5) {
                    let kw = keywords[rng.range_u32(0, keywords.len() as u32) as usize];
                    line.push_str(kw);
                } else {
                    let num = (rng.range_u32(0, 110) as i32) - 10;
                    line.push_str(&num.to_string());
                }
                line.push(' ');
            }
            let _ = parse_level(&line);
        }
    }

    /// Verifies parse_level handles various syntax errors by returning ParseError.
    #[test]
    fn parse_level_error_cases() {
        assert!(parse_level("id \n grid 10").is_err());
        assert!(parse_level("id 1\n grid 10 x").is_err());
        assert!(parse_level("id 1\n fixed unknown").is_err());
        assert!(parse_level("id 1\n palette unknown 1").is_err());
        assert!(parse_level("id 1\n solution part unknown 0 0").is_err());
        assert!(load_level("invalid").is_err());
    }

    /// Verifies that malformed level directives and helper parsers report
    /// `ParseError` or `MissingValue` rather than silently succeeding.
    #[test]
    fn test_parser_error_lines() {
        // Missing id line returns ParseError.
        assert_eq!(parse_level("title No Id"), Err(LevelError::ParseError));
        // Unknown keyword returns ParseError.
        assert_eq!(
            parse_level("id 1\nlayout 0 0 0"),
            Err(LevelError::ParseError)
        );
        // Solution wire missing coordinates returns MissingValue.
        assert_eq!(
            parse_level("id 1\nsolution wire 0 1 2"),
            Err(LevelError::MissingValue {
                line: "solution wire 0 1 2".into()
            })
        );
        // Helper parsers reject too-short slices and non-numeric fields.
        assert_eq!(
            parse_fixed_part(&["fixed", "battery"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_fixed_part(&["fixed", "battery", "x", "0", "rot", "0"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_fixed_part(&["fixed", "battery", "0", "y", "rot", "0"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_fixed_part(&["fixed", "battery", "0", "0", "rot", "bad"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_palette_entry(&["palette", "wire"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_palette_entry(&["palette", "wire", "nan"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_solution_part(&["solution", "part", "wire"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_solution_part(&["solution", "part", "wire", "x", "0", "rot", "0"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_solution_part(&["solution", "part", "wire", "0", "y", "rot", "0"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_solution_part(&["solution", "part", "wire", "0", "0", "rot", "bad"]),
            Err(LevelError::ParseError)
        );
    }

    /// Parses valid `chem`/`ah`/`soc` keys on `fixed`, `palette`, and
    /// `solution part` battery lines, and rejects unknown chemistry, bad `soc`,
    /// non-positive `ah`, orphan `soc`/`ah`, or cell keys on non-battery parts.
    #[test]
    fn parse_cell_keys_on_fixed_palette_and_solution_lines() {
        use simbiguity_circuits::Chemistry;

        let fixed = parse_fixed_part(&[
            "fixed", "battery", "0", "0", "rot", "0", "emf", "1.5", "chem", "alkaline", "ah",
            "1.2", "soc", "0",
        ])
        .unwrap();
        assert_eq!(
            fixed.cell,
            Some(CellSpec {
                chemistry: Chemistry::AlkalineAa,
                capacity_ah: 1.2,
                soc: 0.0,
            })
        );
        assert_eq!(fixed.v1, 1.5);

        let (kind, count, cell) = parse_palette_entry_with_cell(&[
            "palette", "battery", "1", "chem", "alkaline", "ah", "1.2", "soc", "1",
        ])
        .unwrap();
        assert_eq!(kind, PartKind::Battery);
        assert_eq!(count, 1);
        assert_eq!(
            cell,
            Some(CellSpec {
                chemistry: Chemistry::AlkalineAa,
                capacity_ah: 1.2,
                soc: 1.0,
            })
        );

        let sol = parse_solution_part(&[
            "solution", "part", "battery", "0", "0", "rot", "0", "chem", "nimh", "soc", "0.8",
        ])
        .unwrap();
        assert_eq!(
            sol.cell,
            Some(CellSpec {
                chemistry: Chemistry::NimhAa,
                capacity_ah: Chemistry::NimhAa.typical_capacity_ah(),
                soc: 0.8,
            })
        );

        // Reject invalid chemistry, out-of-range soc, non-positive ah, orphan keys, non-battery.
        assert_eq!(
            parse_fixed_part(&[
                "fixed", "battery", "0", "0", "rot", "0", "chem", "potato", "soc", "0"
            ]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_fixed_part(&[
                "fixed", "battery", "0", "0", "rot", "0", "chem", "alkaline", "soc", "1.5"
            ]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_fixed_part(&[
                "fixed", "battery", "0", "0", "rot", "0", "chem", "alkaline", "soc", "-0.01"
            ]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_palette_entry_with_cell(&[
                "palette", "battery", "1", "chem", "alkaline", "ah", "0"
            ]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_solution_part(&["solution", "part", "battery", "0", "0", "rot", "0", "soc", "1"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_fixed_part(&[
                "fixed", "bulb", "1", "0", "rot", "90", "chem", "alkaline", "soc", "0"
            ]),
            Err(LevelError::ParseError)
        );
    }

    /// Built-in level 9 loads with a fixed flat alkaline cell (`soc == 0`), a
    /// fresh palette cell (`soc == 1`), both required goals, and its swap
    /// reference solution.
    #[test]
    fn load_level_nine_parses_flat_and_fresh_cells() {
        use simbiguity_circuits::Chemistry;

        let level = load_level("9").expect("level 9 loads");
        assert_eq!(level.title, "The torch is dead");
        let fixed_bat = level
            .fixed_parts
            .iter()
            .find(|p| p.kind == PartKind::Battery)
            .expect("fixed battery");
        assert_eq!(
            fixed_bat.cell,
            Some(CellSpec {
                chemistry: Chemistry::AlkalineAa,
                capacity_ah: 1.2,
                soc: 0.0,
            })
        );
        assert_eq!(
            level.palette_battery_cell(),
            Some(CellSpec {
                chemistry: Chemistry::AlkalineAa,
                capacity_ah: 1.2,
                soc: 1.0,
            })
        );
        assert!(level.goals.iter().any(|g| g == "lit_bulbs 1"));
        assert!(level.goals.iter().any(|g| g == "no_issue battery_drained"));
        assert_eq!(level.solution_parts.len(), 1);
    }
}
