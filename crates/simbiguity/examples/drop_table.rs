//! # A drop table: keys, coins and pins that never fall through paper
//!
//! Small, fast, thin things are where physics engines break. A key that
//! falls one metre hits at √(2gh) ≈ 4.4 m/s, which is 7.4 cm per 1/60 s
//! step, and a sheet of newspaper is 0.4 mm thick. Looking only at the
//! start and end of each step, the key can be above the paper at one look
//! and below it at the next. This example drops keys, coins and pins onto
//! paper, felt and oak from several heights, many times each, from seeded
//! random poses, and counts how many ended up on the wrong side.
//!
//! The run is done twice: with continuous collision on (the default; see
//! `simbiguity::physics::ccd`) and with it off, so you can see what it
//! buys. Then a key rests on a sheet that is pulled out from under it,
//! once slowly (the key rides along) and once quickly (the sheet slides
//! out from under the key). The scenes are
//! `simbiguity::physics::ccd_scenes`, the same ones the engine's tests
//! check.
//!
//! Run it with:
//!
//! ```text
//! cargo run --release -p simbiguity --example drop_table
//! ```
//!
//! Set `QUICK=1` for one drop per row.

use simbiguity::physics::ccd_scenes::{
    coin_drift, expected_slip, impact_speed, pulled_sheet, room_scene, tunnelled, DT, G, HEIGHTS,
    ITEMS, SURFACES,
};
use simbiguity::physics::PhysicsError;

/// The average cost (ms) of one step of the 200-body room
/// (`ccd_scenes::room_scene`), with continuous collision on and off.
fn room_cost() -> Result<(f64, f64), PhysicsError> {
    let mut times = [0.0; 2];
    for (slot, continuous) in [(1, false), (0, true)] {
        let mut w = room_scene(continuous)?;
        let steps = 60;
        let t0 = std::time::Instant::now();
        for _ in 0..steps {
            w.step(DT)?;
        }
        times[slot] = t0.elapsed().as_secs_f64() * 1000.0 / steps as f64;
    }
    Ok((times[0], times[1]))
}

/// The report for one run of the drop table.
struct Report {
    /// (item, surface, height, tunnelled with CCD, tunnelled without).
    rows: Vec<(&'static str, &'static str, f64, usize, usize)>,
    impact: f64,
    slow_slip: f64,
    fast_slip: f64,
    coin_drift: f64,
}

fn run(drops: usize) -> Result<Report, PhysicsError> {
    let mut rows = Vec::new();
    for (i, item) in ITEMS.iter().enumerate() {
        for (j, (surface, thickness)) in SURFACES.iter().enumerate() {
            for (k, height) in HEIGHTS.iter().enumerate() {
                let seed = (i * 100 + j * 10 + k) as u64;
                let on = tunnelled(item, *thickness, *height, drops, seed, true)?;
                let off = tunnelled(item, *thickness, *height, drops, seed, false)?;
                rows.push((item.name, *surface, *height, on, off));
            }
        }
    }
    Ok(Report {
        rows,
        impact: impact_speed(1.0)?,
        slow_slip: pulled_sheet(2.0, 0.5)?,
        fast_slip: pulled_sheet(4.0, 0.2)?,
        coin_drift: coin_drift(10.0)?,
    })
}

/// The printed report: the drop table (`drops` per row), its total, the
/// impact speed, both pulled sheets and the coin, each beside the answer
/// it should match.
fn report_lines(r: &Report, drops: usize) -> Vec<String> {
    let mut lines = vec![
        format!("drops per row: {drops} (seeded, random tilt, spin and offset)"),
        format!(
            "{:<5} {:<6} {:>6}  {:>10}  {:>10}",
            "item", "onto", "height", "tunnelled", "without CCD"
        ),
    ];
    for (item, surface, h, on, off) in &r.rows {
        lines.push(format!(
            "{item:<5} {surface:<6} {h:>5.2}m  {on:>10}  {off:>10}"
        ));
    }
    let total: usize = r.rows.iter().map(|row| row.3).sum();
    lines.push(format!("tunnelled with continuous collision: {total}"));
    lines.push(format!(
        "key impact speed after 1 m: {:.3} m/s (√(2gh) = {:.3})",
        r.impact,
        (2.0 * G).sqrt()
    ));
    lines.push(format!(
        "sheet pulled at 2.0 m/s² for 0.5 s: key slipped {:.1} mm (rides along)",
        r.slow_slip * 1000.0
    ));
    lines.push(format!(
        "sheet pulled at 4.0 m/s² for 0.2 s: key slipped {:.1} mm (½(a − μg)t² = {:.1} mm)",
        r.fast_slip * 1000.0,
        expected_slip(4.0, 0.2) * 1000.0
    ));
    lines.push(format!(
        "spun coin on oak, 10 s after settling: centre wandered {:.4} mm",
        r.coin_drift * 1000.0
    ));
    lines
}

/// The line reporting the room's step cost, `on` and `off` milliseconds.
fn room_line(on: f64, off: f64) -> String {
    format!(
        "room of 200 bodies (20 keys flagged): {on:.3} ms a step with continuous \
         collision, {off:.3} ms without (this machine; build with --release)"
    )
}

/// Everything the example prints, with `drops` drops per row.
fn report(drops: usize) -> Result<Vec<String>, PhysicsError> {
    let mut lines = report_lines(&run(drops)?, drops);
    let (on, off) = room_cost()?;
    lines.push(room_line(on, off));
    Ok(lines)
}

fn main() {
    let drops = if std::env::var("QUICK").is_ok() {
        1
    } else {
        20
    };
    match report(drops) {
        Ok(lines) => lines.iter().for_each(|l| println!("{l}")),
        Err(e) => {
            eprintln!("drop_table failed: {e:?}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The whole example with one seeded drop per row: no key, coin or
    /// pin goes through paper, felt or oak with continuous collision on;
    /// the key hits at √(2g) ≈ 4.43 m/s after a metre; it rides the slowly
    /// pulled sheet and falls about 21 mm behind the yanked one; and the
    /// spun coin settles without creeping.
    #[test]
    fn the_drop_table_reports_no_tunnelling_and_textbook_numbers() {
        let r = run(1).expect("every scene in the example is valid");
        assert_eq!(r.rows.len(), 27);
        assert!(r.rows.iter().all(|row| row.3 == 0), "a drop tunnelled");
        assert!(
            (r.impact - 4.43).abs() < 4.43 * 0.005,
            "impact {}",
            r.impact
        );
        assert!(r.slow_slip.abs() <= 0.002 && r.fast_slip >= 0.020);
        assert!(r.coin_drift <= 1e-5);
    }

    /// The printed report has a header, one line per row, and the total
    /// and the four measurements, each in the units the text promises:
    /// a 21.3 mm slip prints as "21.3 mm".
    #[test]
    fn report_lines_print_every_row_and_measurement() {
        let r = Report {
            rows: vec![("key", "paper", 1.0, 0, 3)],
            impact: 4.4227,
            slow_slip: 0.0,
            fast_slip: 0.0213,
            coin_drift: 0.0,
        };
        let lines = report_lines(&r, 20);
        assert_eq!(lines.len(), 2 + 1 + 5);
        assert!(lines[2].starts_with("key   paper   1.00m"));
        assert!(lines[2].ends_with('3'));
        assert_eq!(lines[3], "tunnelled with continuous collision: 0");
        assert!(lines[4].contains("4.423 m/s"));
        assert!(lines[6].contains("slipped 21.3 mm"));
    }

    /// The room's cost line gives both timings to the microsecond.
    #[test]
    fn room_line_gives_both_timings() {
        let line = room_line(2.4371, 2.1559);
        assert!(line.contains("2.437 ms a step with continuous collision"));
        assert!(line.contains("2.156 ms without"));
    }

    /// Everything `main` prints, end to end with one drop per row: the 27
    /// rows of the table between its two header lines and the five summary
    /// lines, then the room's measured cost last.
    #[test]
    fn report_prints_the_table_then_the_room() {
        let lines = report(1).expect("every scene in the example is valid");
        assert_eq!(lines.len(), 2 + 27 + 5 + 1);
        assert_eq!(lines[29], "tunnelled with continuous collision: 0");
        assert!(lines[34].starts_with("room of 200 bodies"));
    }
}
