//! A very small model of a room's temperature, for the weather demo: the
//! room warms in the afternoon sun and the heating comes on in a cold
//! evening. See [`RoomModel`].

/// A very small model of the room's temperature: one lump of air, walls
/// and furniture that gains and loses heat.
///
/// `C · dT/dt = UA · (T_out − T) + Q_sun + Q_people + Q_heating`
///
/// - `UA` is how many watts leak out through the walls and window per
///   degree of difference (a small, modestly insulated room: 45 W/K);
/// - `C` is how many joules warm it by a degree (1.5 MJ/K: mostly the
///   plaster and furniture, not the air). Together `C/UA` gives a
///   nine-hour time constant: the room changes slowly;
/// - `Q_sun` is the sunlight through the window: its light in lux turned
///   to watts with daylight's luminous efficacy (about 110 lm/W), over the
///   glass area, times the share glass lets through as heat (0.6);
/// - `Q_people` is 150 W of people and appliances;
/// - a thermostat runs a heater of up to 2 kW to hold 18 °C.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoomModel {
    /// Room temperature, °C.
    pub temperature_c: f64,
    /// What the heater is putting in, W.
    pub heating_w: f64,
    /// Sunlight entering as heat, W.
    pub solar_w: f64,
}

/// Heat lost through walls and window per degree, W/K.
pub const ROOM_UA: f64 = 45.0;
/// Heat capacity of the room and its contents, J/K.
pub const ROOM_C: f64 = 1.5e6;
/// Glass area of the window, m² (1.4 m × 1.2 m).
pub const WINDOW_AREA: f64 = 1.68;
/// Share of the sunlight on the glass that ends up as heat inside.
pub const SOLAR_GAIN: f64 = 0.6;
/// Lumens per watt of daylight.
pub const DAYLIGHT_EFFICACY: f64 = 110.0;
/// Heat from people and appliances, W.
pub const INTERNAL_GAIN: f64 = 150.0;
/// The thermostat setting, °C.
pub const THERMOSTAT_C: f64 = 18.0;
/// The heater's full power, W.
pub const HEATER_W: f64 = 2000.0;

impl RoomModel {
    /// A room at the thermostat temperature.
    pub fn new() -> RoomModel {
        RoomModel {
            temperature_c: THERMOSTAT_C,
            heating_w: 0.0,
            solar_w: 0.0,
        }
    }

    /// Advances `dt` seconds with the air outside at `outdoor_c` and
    /// `window_lux` of daylight falling on the glass.
    pub fn step(&mut self, dt: f64, outdoor_c: f64, window_lux: f64) {
        self.solar_w = SOLAR_GAIN * WINDOW_AREA * window_lux.max(0.0) / DAYLIGHT_EFFICACY;
        let loss = ROOM_UA * (self.temperature_c - outdoor_c);
        let free = self.solar_w + INTERNAL_GAIN - loss;
        // The thermostat tops up whatever keeps the room at its setting.
        let need = ROOM_UA * (THERMOSTAT_C - self.temperature_c) * 4.0 - free;
        self.heating_w = if self.temperature_c < THERMOSTAT_C + 0.05 {
            need.clamp(0.0, HEATER_W)
        } else {
            0.0
        };
        self.temperature_c += dt * (free + self.heating_w) / ROOM_C;
    }
}

impl Default for RoomModel {
    fn default() -> RoomModel {
        RoomModel::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the air outside as warm as the room and no sun, nothing leaks
    /// out, so only the 150 W of people warm it: 1000 s × 150 W over
    /// 1.5 MJ/K is 0.1 °C, and the heater stays off.
    #[test]
    fn people_alone_warm_a_room_slowly() {
        let mut r = RoomModel::new();
        r.step(1000.0, THERMOSTAT_C, 0.0);
        assert_eq!(r.heating_w, 0.0);
        assert!((r.temperature_c - 18.1).abs() < 1e-9, "{r:?}");
    }

    /// On a dark 8 °C night the room loses 45 W/K × 10 K = 450 W. People
    /// give 150 W, so the thermostat runs the heater at exactly the other
    /// 300 W and the room holds 18 °C.
    #[test]
    fn the_thermostat_makes_up_a_cold_nights_loss() {
        let mut r = RoomModel::new();
        r.step(60.0, 8.0, 0.0);
        assert!((r.heating_w - 300.0).abs() < 1e-9, "{r:?}");
        assert!((r.temperature_c - THERMOSTAT_C).abs() < 1e-12);
    }

    /// 50 000 lux of sun on 1.68 m² of glass is 0.6 × 1.68 × 50 000 / 110
    /// ≈ 458 W of heat inside: a sunny window is like a small heater.
    #[test]
    fn sunlight_through_the_window_becomes_heat() {
        let mut r = RoomModel::new();
        r.step(1.0, THERMOSTAT_C, 50_000.0);
        assert!((r.solar_w - 0.6 * 1.68 * 50_000.0 / 110.0).abs() < 1e-9);
        assert!((r.solar_w - 458.18).abs() < 0.01);
    }

    /// The heater has a limit: at −40 °C the room loses 2.6 kW, more than
    /// the 2 kW heater can make up, so it runs flat out and the room cools.
    #[test]
    fn the_heater_runs_flat_out_in_extreme_cold() {
        let mut r = RoomModel::new();
        r.step(600.0, -40.0, 0.0);
        assert_eq!(r.heating_w, HEATER_W);
        assert!(r.temperature_c < THERMOSTAT_C);
    }

    /// Negative "light" (a sensor glitch) is treated as darkness, not as a
    /// window that pulls heat out of the room.
    #[test]
    fn negative_light_is_darkness() {
        let mut r = RoomModel::new();
        r.step(1.0, THERMOSTAT_C, -500.0);
        assert_eq!(r.solar_w, 0.0);
    }

    /// The default room is the new room: at the thermostat setting with
    /// nothing running yet.
    #[test]
    fn the_default_room_starts_at_the_thermostat() {
        assert_eq!(RoomModel::default(), RoomModel::new());
        assert_eq!(RoomModel::new().temperature_c, THERMOSTAT_C);
    }
}
