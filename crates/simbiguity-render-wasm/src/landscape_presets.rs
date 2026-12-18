//! Camera view modes, scenic preset poses, flight speeds, and readout packing
//! for the outdoor landscape demo (`render_landscape_*`).

use simbiguity_math::Vec3;
use simbiguity_render::{Heightfield, InstanceStats, SkyIbl};

use crate::landscape::LANDSCAPE_READOUT_COUNT;
use crate::landscape_scene::SkyLighting;

/// Altitude above terrain in Fly view, metres.
pub(crate) const FLY_ALTITUDE_M: f64 = 340.0;

/// Camera viewpoint mode for the landscape demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum LandscapeViewMode {
    /// First-person walking on the terrain via `CharacterController`.
    Walk = 0,
    /// High-altitude aerial overview (`~340 m`) showing clipmap rings.
    Fly = 1,
    /// Standing on the gravel, grass and soil footpath close to ground detail.
    Path = 2,
    /// Close-up facing the steep rocky cliff escarpment (triplanar projection).
    Cliff = 3,
    /// Looking across the rain-soaked valley floor toward the dry upland ridge.
    WetValley = 4,
    /// Scenic 2 km fly-over showing fields, riverbanks, scree and snow line.
    Fly2km = 5,
}

impl LandscapeViewMode {
    /// Converts a bridge integer (`0..=5`) into a [`LandscapeViewMode`].
    pub fn from_u32(v: u32) -> LandscapeViewMode {
        match v {
            1 => LandscapeViewMode::Fly,
            2 => LandscapeViewMode::Path,
            3 => LandscapeViewMode::Cliff,
            4 => LandscapeViewMode::WetValley,
            5 => LandscapeViewMode::Fly2km,
            _ => LandscapeViewMode::Walk,
        }
    }
}

/// Pure camera and character placement target for one [`LandscapeViewMode`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CameraPresetPose {
    /// Character feet position when the mode anchors the walker (or `None` in aerial fly-over).
    pub character_pos: Option<Vec3>,
    /// Whether the local walking mesh collider should be rebuilt at `character_pos`.
    pub rebuild_collider: bool,
    /// Camera eye position (when `None`, use `character.eye()`).
    pub camera_pos: Option<Vec3>,
    /// Camera yaw in radians (when `None`, preserve current yaw).
    pub yaw: Option<f64>,
    /// Camera pitch in radians.
    pub pitch: f64,
}

/// Computes the deterministic character and camera pose for `mode` over `hf`.
pub(crate) fn preset_camera_pose(
    mode: LandscapeViewMode,
    hf: &impl Heightfield,
    walk_xz: (f64, f64),
    keep_walk_pos: bool,
) -> CameraPresetPose {
    let (gx, gz) = if keep_walk_pos { walk_xz } else { (0.0, 0.0) };
    match mode {
        LandscapeViewMode::Walk => {
            let gy = hf.height_at(gx, gz);
            CameraPresetPose {
                character_pos: Some(Vec3::new(gx, gy + 0.02, gz)),
                rebuild_collider: false,
                camera_pos: None,
                yaw: (!keep_walk_pos).then_some(0.0),
                pitch: -0.08,
            }
        }
        LandscapeViewMode::Fly => {
            let gy = hf.height_at(gx, gz);
            CameraPresetPose {
                character_pos: None,
                rebuild_collider: false,
                camera_pos: Some(Vec3::new(gx, gy + FLY_ALTITUDE_M, gz + 140.0)),
                yaw: Some(0.0),
                pitch: -0.68,
            }
        }
        LandscapeViewMode::Path => {
            let (px, pz) = (-1.1, -9.0);
            let gy = hf.height_at(px, pz);
            CameraPresetPose {
                character_pos: Some(Vec3::new(px, gy + 0.02, pz)),
                rebuild_collider: true,
                camera_pos: None,
                yaw: Some(0.12),
                pitch: -0.38,
            }
        }
        LandscapeViewMode::Cliff => {
            let (cx, cz) = (174.0, -250.0);
            let gy = hf.height_at(cx, cz);
            CameraPresetPose {
                character_pos: Some(Vec3::new(cx, gy + 0.02, cz)),
                rebuild_collider: false,
                camera_pos: Some(Vec3::new(cx, gy + 26.0, cz)),
                yaw: Some(-1.36),
                pitch: 0.06,
            }
        }
        LandscapeViewMode::WetValley => {
            let (vx, vz) = (-120.0, -335.0);
            let gy = hf.height_at(vx, vz);
            CameraPresetPose {
                character_pos: Some(Vec3::new(vx, gy + 0.02, vz)),
                rebuild_collider: false,
                camera_pos: Some(Vec3::new(vx, gy + 38.0, vz)),
                yaw: Some(-0.74),
                pitch: -0.17,
            }
        }
        LandscapeViewMode::Fly2km => CameraPresetPose {
            character_pos: None,
            rebuild_collider: false,
            camera_pos: Some(Vec3::new(-180.0, 420.0, 430.0)),
            yaw: Some(-0.18),
            pitch: -0.24,
        },
    }
}

/// Free-fly movement speed (m/s) for aerial/inspection view modes.
pub(crate) fn fly_speed_for_mode(mode: LandscapeViewMode) -> f64 {
    if matches!(
        mode,
        LandscapeViewMode::Cliff | LandscapeViewMode::WetValley
    ) {
        35.0
    } else {
        120.0
    }
}

/// Builds an outdoor split-sum [`SkyIbl`] matching `TraceScene::sky`
/// (`ambient_lux / π`) for sky reflections while giving diffuse SH irradiance
/// realistic dark earth bounce on downward-facing surfaces (such as boulder
/// undersides), normalized analytically so upward terrain receives exact
/// `ambient_lux`.
pub(crate) fn build_landscape_sky_ibl(ambient_lux: f64, version: u64) -> SkyIbl {
    use simbiguity_render::ibl::{IBL_MIP_COUNT, IBL_TILE_INNER, IBL_TILE_SIZE};

    let nits = (ambient_lux.max(0.0) / core::f64::consts::PI).max(1.0);
    // Analytical Sh9 projection of smoothstep(-0.35, 0.05, dir.y) mixed from
    // 0.06*nits earth-albedo ground bounce to 1.0*nits sky, scaled so E(+Y) == ambient_lux.
    let mut coeffs = [[0.0f64; 3]; 9];
    coeffs[0] = [2.099_052_549 * nits; 3];
    coeffs[1] = [1.379_369_953 * nits; 3];
    coeffs[6] = [0.131_394_999 * nits; 3];
    coeffs[8] = [0.227_582_813 * nits; 3];

    let atlas_width = IBL_MIP_COUNT * IBL_TILE_SIZE;
    let atlas_height = IBL_TILE_SIZE;
    let count = (atlas_width * atlas_height) as usize;
    let mut texels = std::vec::Vec::with_capacity(count * 4);
    let nf = nits as f32;
    for _ in 0..count {
        texels.extend_from_slice(&[nf, nf, nf, 1.0]);
    }
    SkyIbl {
        sh: simbiguity_render::Sh9 { coeffs },
        mip_count: IBL_MIP_COUNT,
        tile_inner: IBL_TILE_INNER,
        tile_size: IBL_TILE_SIZE,
        atlas_width,
        atlas_height,
        texels,
        outdoor: true,
        version,
    }
}

/// Packs the 16 landscape bridge readouts in the exact slot order documented by
/// `site/js/landscape-bridge.js`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pack_landscape_readouts(
    eye: Vec3,
    ground: f64,
    hour: f64,
    turbidity: f64,
    lighting: &SkyLighting,
    rings: usize,
    verts: usize,
    stats: InstanceStats,
) -> [f64; LANDSCAPE_READOUT_COUNT] {
    [
        eye.x,
        eye.y,
        eye.z,
        ground,
        hour,
        lighting.sun_elevation_deg,
        turbidity,
        lighting.transmittance_10km_g,
        lighting.transmittance_4km[0],
        lighting.transmittance_4km[1],
        lighting.transmittance_4km[2],
        rings as f64,
        verts as f64,
        f64::from(stats.lod0),
        f64::from(stats.lod_coarse),
        f64::from(stats.impostors),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::landscape_scene::compute_sky_lighting;
    use simbiguity_render::FlatHeightfield;

    /// Converts every bridge code 0..=5 into its distinct view mode and falls
    /// back safely to `Walk` for unknown integers.
    #[test]
    fn landscape_view_mode_from_u32_maps_all_six_modes() {
        assert_eq!(LandscapeViewMode::from_u32(0), LandscapeViewMode::Walk);
        assert_eq!(LandscapeViewMode::from_u32(1), LandscapeViewMode::Fly);
        assert_eq!(LandscapeViewMode::from_u32(2), LandscapeViewMode::Path);
        assert_eq!(LandscapeViewMode::from_u32(3), LandscapeViewMode::Cliff);
        assert_eq!(LandscapeViewMode::from_u32(4), LandscapeViewMode::WetValley);
        assert_eq!(LandscapeViewMode::from_u32(5), LandscapeViewMode::Fly2km);
        assert_eq!(LandscapeViewMode::from_u32(99), LandscapeViewMode::Walk);
    }

    /// Computes valid elevated poses for every preset mode, keeps walk position
    /// only when requested, and uses slower inspection speeds for cliff/valley.
    #[test]
    fn preset_camera_pose_and_fly_speed_cover_all_modes() {
        let hf = FlatHeightfield { height: 50.0 };
        let walk_keep = preset_camera_pose(LandscapeViewMode::Walk, &hf, (12.0, -8.0), true);
        assert_eq!(walk_keep.character_pos, Some(Vec3::new(12.0, 50.02, -8.0)));
        assert_eq!(walk_keep.yaw, None);

        let path = preset_camera_pose(LandscapeViewMode::Path, &hf, (0.0, 0.0), false);
        assert!(path.rebuild_collider);
        assert!(path.pitch < -0.3);

        let cliff = preset_camera_pose(LandscapeViewMode::Cliff, &hf, (0.0, 0.0), false);
        assert_eq!(cliff.camera_pos, Some(Vec3::new(174.0, 76.0, -250.0)));
        assert_eq!(fly_speed_for_mode(LandscapeViewMode::Cliff), 35.0);
        assert_eq!(fly_speed_for_mode(LandscapeViewMode::WetValley), 35.0);
        assert_eq!(fly_speed_for_mode(LandscapeViewMode::Fly2km), 120.0);

        let fly2km = preset_camera_pose(LandscapeViewMode::Fly2km, &hf, (0.0, 0.0), false);
        assert_eq!(fly2km.camera_pos, Some(Vec3::new(-180.0, 420.0, 430.0)));

        let wet = preset_camera_pose(LandscapeViewMode::WetValley, &hf, (0.0, 0.0), false);
        assert_eq!(wet.camera_pos, Some(Vec3::new(-120.0, 88.0, -335.0)));

        let fly = preset_camera_pose(LandscapeViewMode::Fly, &hf, (10.0, 20.0), true);
        assert_eq!(
            fly.camera_pos,
            Some(Vec3::new(10.0, 50.0 + FLY_ALTITUDE_M, 160.0))
        );
    }

    /// Packs every readout slot in the exact layout expected by JS.
    #[test]
    fn pack_landscape_readouts_populates_all_sixteen_slots() {
        let lighting = compute_sky_lighting(12.0, 2.0);
        let stats = InstanceStats {
            lod0: 12,
            lod_coarse: 34,
            impostors: 567,
            culled: 0,
        };
        let r = pack_landscape_readouts(
            Vec3::new(1.0, 62.0, -3.0),
            60.0,
            12.0,
            2.0,
            &lighting,
            7,
            16_807,
            stats,
        );
        assert_eq!(r[0], 1.0);
        assert_eq!(r[3], 60.0);
        assert_eq!(r[11], 7.0);
        assert_eq!(r[12], 16_807.0);
        assert_eq!(r[13], 12.0);
        assert_eq!(r[14], 34.0);
        assert_eq!(r[15], 567.0);
    }

    /// Outdoor landscape SkyIbl matches `ambient_lux / π` radiance across the
    /// sky dome and marks the IBL outdoor.
    #[test]
    fn build_landscape_sky_ibl_matches_ambient_radiance() {
        let ibl = build_landscape_sky_ibl(14_000.0, 3);
        assert!(ibl.outdoor);
        assert_eq!(ibl.version, 3);
        let expected = 14_000.0 / core::f64::consts::PI;
        let up = ibl.sample_prefiltered(Vec3::Y, 0.5);
        assert!((up[1] - expected).abs() / expected < 0.02);
    }
}
