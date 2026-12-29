//! Battery cell chemistry and initial-charge specification for puzzle level
//! lines (`chem`, `ah`, `soc`).

use crate::level_format::LevelError;
use crate::PartKind;
use simbiguity_circuits::Chemistry;

/// A battery chemistry and initial charge for a cell that runs down.
///
/// Present on battery lines that specify `chem <name>` (with optional `ah`
/// and `soc` keys); absent on ideal batteries.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellSpec {
    /// Which battery chemistry curve the cell follows.
    pub chemistry: Chemistry,
    /// Capacity in amp-hours (defaults to the chemistry's typical capacity).
    pub capacity_ah: f64,
    /// Initial state of charge in `0.0..=1.0` (defaults to `1.0`).
    pub soc: f64,
}

/// Turns a battery chemistry name from a level file into a [`Chemistry`].
///
/// Recognises `alkaline` / `alkaline_aa`, `nimh` / `nimh_aa`,
/// `alkaline_9v` / `9v`, and `lead_acid` / `lead_acid_12v` / `12v`.
pub fn parse_chemistry(s: &str) -> Result<Chemistry, LevelError> {
    match s {
        "alkaline" | "alkaline_aa" => Ok(Chemistry::AlkalineAa),
        "nimh" | "nimh_aa" => Ok(Chemistry::NimhAa),
        "alkaline_9v" | "9v" => Ok(Chemistry::Alkaline9V),
        "lead_acid" | "lead_acid_12v" | "12v" => Ok(Chemistry::LeadAcid12V),
        _ => Err(LevelError::ParseError),
    }
}

/// Parses optional `chem`, `ah` and `soc` key-value pairs from a battery line's
/// trailing tokens. Rejects unknown chemistries, out-of-range states of charge
/// (outside `0.0..=1.0`), non-positive capacities, missing values, or cell keys
/// placed on non-battery parts.
pub(crate) fn parse_cell_keys(
    kind: PartKind,
    tokens: &[&str],
) -> Result<Option<CellSpec>, LevelError> {
    let mut chem: Option<Chemistry> = None;
    let mut ah: Option<f64> = None;
    let mut soc: Option<f64> = None;

    let mut i = 0;
    while i < tokens.len() {
        match tokens[i] {
            "chem" => {
                let raw = tokens.get(i + 1).ok_or(LevelError::ParseError)?;
                chem = Some(parse_chemistry(raw)?);
                i += 2;
            }
            "ah" => {
                let raw = tokens.get(i + 1).ok_or(LevelError::ParseError)?;
                let val: f64 = raw.parse().map_err(|_| LevelError::ParseError)?;
                if !val.is_finite() || val <= 0.0 {
                    return Err(LevelError::ParseError);
                }
                ah = Some(val);
                i += 2;
            }
            "soc" => {
                let raw = tokens.get(i + 1).ok_or(LevelError::ParseError)?;
                let val: f64 = raw.parse().map_err(|_| LevelError::ParseError)?;
                if !val.is_finite() || !(0.0..=1.0).contains(&val) {
                    return Err(LevelError::ParseError);
                }
                soc = Some(val);
                i += 2;
            }
            _ => {
                i += 2;
            }
        }
    }

    let has_any = chem.is_some() || ah.is_some() || soc.is_some();
    if !has_any {
        return Ok(None);
    }
    if kind != PartKind::Battery {
        return Err(LevelError::ParseError);
    }
    let chemistry = chem.ok_or(LevelError::ParseError)?;
    Ok(Some(CellSpec {
        chemistry,
        capacity_ah: ah.unwrap_or_else(|| chemistry.typical_capacity_ah()),
        soc: soc.unwrap_or(1.0),
    }))
}

/// Scans `tokens` (trailing key-value pairs on a part line) for the primary
/// (`v1`) and secondary (`v2`) numeric values, skipping `chem`/`ah`/`soc`.
pub(crate) fn parse_part_values(tokens: &[&str]) -> (f64, f64) {
    let mut v1 = 0.0;
    let mut v2 = 0.0;
    let mut seen_v1 = false;
    let mut i = 0;
    while i + 1 < tokens.len() {
        let key = tokens[i];
        let val = tokens[i + 1];
        match key {
            "chem" | "ah" | "soc" => {}
            "watts" | "v2" => {
                v2 = val.parse().unwrap_or(0.0);
            }
            _ => {
                if !seen_v1 {
                    v1 = val.parse().unwrap_or(0.0);
                    seen_v1 = true;
                } else {
                    v2 = val.parse().unwrap_or(0.0);
                }
            }
        }
        i += 2;
    }
    (v1, v2)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `parse_chemistry` accepts every documented chemistry alias and rejects
    /// unknown or empty chemistry names.
    #[test]
    fn parse_chemistry_accepts_known_names_and_rejects_unknown() {
        assert_eq!(parse_chemistry("alkaline"), Ok(Chemistry::AlkalineAa));
        assert_eq!(parse_chemistry("alkaline_aa"), Ok(Chemistry::AlkalineAa));
        assert_eq!(parse_chemistry("nimh"), Ok(Chemistry::NimhAa));
        assert_eq!(parse_chemistry("nimh_aa"), Ok(Chemistry::NimhAa));
        assert_eq!(parse_chemistry("alkaline_9v"), Ok(Chemistry::Alkaline9V));
        assert_eq!(parse_chemistry("9v"), Ok(Chemistry::Alkaline9V));
        assert_eq!(parse_chemistry("lead_acid"), Ok(Chemistry::LeadAcid12V));
        assert_eq!(parse_chemistry("lead_acid_12v"), Ok(Chemistry::LeadAcid12V));
        assert_eq!(parse_chemistry("12v"), Ok(Chemistry::LeadAcid12V));
        assert_eq!(parse_chemistry("lithium"), Err(LevelError::ParseError));
        assert_eq!(parse_chemistry(""), Err(LevelError::ParseError));
    }

    /// `parse_cell_keys` parses explicit and default cell keys on batteries and
    /// rejects invalid values, missing operands, orphan `ah`/`soc`, and cell
    /// keys on non-battery parts.
    #[test]
    fn parse_cell_keys_validates_bounds_and_part_kind() {
        assert_eq!(parse_cell_keys(PartKind::Battery, &["emf", "9"]), Ok(None));
        assert_eq!(
            parse_cell_keys(
                PartKind::Battery,
                &["chem", "alkaline", "ah", "1.2", "soc", "0"]
            ),
            Ok(Some(CellSpec {
                chemistry: Chemistry::AlkalineAa,
                capacity_ah: 1.2,
                soc: 0.0,
            }))
        );
        assert_eq!(
            parse_cell_keys(PartKind::Battery, &["chem", "nimh"]),
            Ok(Some(CellSpec {
                chemistry: Chemistry::NimhAa,
                capacity_ah: Chemistry::NimhAa.typical_capacity_ah(),
                soc: 1.0,
            }))
        );

        // Invalid chemistry, out-of-range soc, non-positive ah, missing values.
        assert_eq!(
            parse_cell_keys(PartKind::Battery, &["chem", "unobtanium"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_cell_keys(PartKind::Battery, &["chem"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_cell_keys(PartKind::Battery, &["chem", "alkaline", "soc", "-0.1"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_cell_keys(PartKind::Battery, &["chem", "alkaline", "soc", "1.01"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_cell_keys(PartKind::Battery, &["chem", "alkaline", "soc", "NaN"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_cell_keys(PartKind::Battery, &["chem", "alkaline", "ah", "0"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_cell_keys(PartKind::Battery, &["chem", "alkaline", "ah", "-2.0"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_cell_keys(PartKind::Battery, &["chem", "alkaline", "ah", "inf"]),
            Err(LevelError::ParseError)
        );
        // Orphan soc / ah without chem.
        assert_eq!(
            parse_cell_keys(PartKind::Battery, &["soc", "0.5"]),
            Err(LevelError::ParseError)
        );
        assert_eq!(
            parse_cell_keys(PartKind::Battery, &["ah", "1.2"]),
            Err(LevelError::ParseError)
        );
        // Cell keys on a non-battery part.
        assert_eq!(
            parse_cell_keys(PartKind::Bulb, &["chem", "alkaline", "soc", "0"]),
            Err(LevelError::ParseError)
        );
    }

    /// `parse_part_values` reads primary and secondary numeric values while
    /// skipping cell-spec keys.
    #[test]
    fn parse_part_values_skips_cell_keys_and_reads_v1_v2() {
        assert_eq!(
            parse_part_values(&["emf", "1.5", "chem", "alkaline", "ah", "1.2", "soc", "0"]),
            (1.5, 0.0)
        );
        assert_eq!(
            parse_part_values(&["volts", "1.5", "watts", "0.75"]),
            (1.5, 0.75)
        );
        assert_eq!(parse_part_values(&["v1", "9", "v2", "3"]), (9.0, 3.0));
        assert_eq!(parse_part_values(&[]), (0.0, 0.0));
    }
}
