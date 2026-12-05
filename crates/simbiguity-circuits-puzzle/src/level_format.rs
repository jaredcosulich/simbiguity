use crate::PartKind;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LevelError {
    ParseError,
    InvalidGoal,
    InvalidLayout,
    MissingValue { line: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct LevelFixedPart {
    pub kind: PartKind,
    pub x: i32,
    pub y: i32,
    pub rot: i32,
    pub v1: f64,
    pub v2: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LevelSolutionWire {
    pub points: Vec<(i32, i32)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LevelSolutionPart {
    pub kind: PartKind,
    pub x: i32,
    pub y: i32,
    pub rot: i32,
    pub v1: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    pub id: String,
    pub title: String,
    pub hint: String,
    pub grid: (i32, i32),
    pub fixed_parts: Vec<LevelFixedPart>,
    pub palette: Vec<(PartKind, usize)>,
    pub goals: Vec<String>,
    pub solution_wires: Vec<LevelSolutionWire>,
    pub solution_parts: Vec<LevelSolutionPart>,
}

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
    let v1 = parts.get(7).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let v2 = parts.get(9).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    Ok(LevelFixedPart {
        kind,
        x,
        y,
        rot,
        v1,
        v2,
    })
}

pub fn parse_palette_entry(parts: &[&str]) -> Result<(PartKind, usize), LevelError> {
    if parts.len() < 3 {
        return Err(LevelError::ParseError);
    }
    let kind = parse_part_kind(parts[1])?;
    let count = parts
        .get(2)
        .and_then(|s| s.parse().ok())
        .ok_or(LevelError::ParseError)?;
    Ok((kind, count))
}

pub fn parse_solution_part(parts: &[&str]) -> Result<LevelSolutionPart, LevelError> {
    if parts.len() < 6 {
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
    let v1 = parts.get(8).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    Ok(LevelSolutionPart {
        kind,
        x,
        y,
        rot,
        v1,
    })
}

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
        _ => return Err(LevelError::ParseError),
    };
    parse_level(content)
}

pub fn parse_level(content: &str) -> Result<Level, LevelError> {
    let mut level = Level {
        id: String::new(),
        title: String::new(),
        hint: String::new(),
        grid: (10, 10),
        fixed_parts: Vec::new(),
        palette: Vec::new(),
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
                level.palette.push(
                    parse_palette_entry(&parts)
                        .map_err(|_| LevelError::MissingValue { line: line.into() })?,
                );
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
}
