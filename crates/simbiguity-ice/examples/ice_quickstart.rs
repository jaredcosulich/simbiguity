//! Quickstart example for `simbiguity-ice`: freezes a freshwater lake through
//! autumn turnover into inverse stratification and prints Gold's bearing load.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_ice::{
    ColumnConfig, ColumnForcing, ColumnInput, IceColumn, SAFETY_DISCLAIMER, SECONDS_PER_DAY,
};

fn main() -> Result<(), simbiguity_ice::IceError> {
    let mut lake = IceColumn::new(ColumnConfig {
        depth_m: 12.0,
        n_layers: 24,
        initial_temp_c: 8.0,
        initial_salinity_psu: 0.0,
        ..ColumnConfig::default()
    })?;

    lake.apply(ColumnInput::Forcing(ColumnForcing {
        air_temp_c: -10.0,
        wind_speed_m_s: 3.0,
        snowfall_m_per_day: 0.0,
        ..ColumnForcing::default()
    }));

    for _day in 0..30 {
        lake.step(Seconds(SECONDS_PER_DAY));
    }

    let s = lake.state();
    println!(
        "After 30 days at -10 C: ice = {:.1} cm, top water = {:.2} C, bed = {:.2} C",
        s.total_ice_m() * 100.0,
        s.surface_water_temp_c(),
        s.bed_temp_c(),
    );
    println!(
        "Gold safe load (A = 3.5): {:.0} kg ({}) — {}",
        s.safe_load_kg(),
        s.load_class().label(),
        SAFETY_DISCLAIMER
    );
    Ok(())
}
