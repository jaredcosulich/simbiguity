//! Cortical V1 lesion-to-scotoma forward mapping, inverse scotoma recovery,
//! and equivalent-lesion search.

use alloc::vec::Vec;
use simbiguity_math::float;

use crate::error::{check_finite, check_positive, PerceptionError};
use crate::retinotopy::{BlindSpot, CorticalPoint, Eye, Hemisphere, RetinotopyParams, VisualPoint};

/// A circular cortical lesion on one hemisphere's V1 sheet (or straddling its border).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CorticalLesion {
    /// Hemisphere affected.
    pub hemisphere: Hemisphere,
    /// Centre of the lesion in flattened V1 coordinates (mm).
    /// Note: the centre may lie outside the V1 vertical-meridian border
    /// (extending from extrastriate cortex into V1).
    pub center: CorticalPoint,
    /// Radius of the lesion in millimetres (`> 0`).
    pub radius_mm: f64,
}

impl CorticalLesion {
    /// Creates a validated cortical lesion.
    pub fn try_new(
        hemisphere: Hemisphere,
        center: CorticalPoint,
        radius_mm: f64,
    ) -> Result<Self, PerceptionError> {
        check_finite("u_mm", center.u_mm)?;
        check_finite("v_mm", center.v_mm)?;
        let radius_mm = check_positive("radius_mm", radius_mm)?;
        Ok(Self {
            hemisphere,
            center,
            radius_mm,
        })
    }

    /// Reports whether a cortical point on `hemisphere` is damaged by this lesion.
    pub fn covers_cortical(self, hemisphere: Hemisphere, point: CorticalPoint) -> bool {
        self.hemisphere == hemisphere && self.center.distance_mm(point) <= self.radius_mm
    }

    /// Reports whether `point` in the visual field is blinded by this cortical lesion.
    pub fn blinds_visual_point(self, point: VisualPoint, params: RetinotopyParams) -> bool {
        let Ok((hemi, cp)) = params.visual_to_cortical(point) else {
            return false;
        };
        self.covers_cortical(hemi, cp)
    }

    /// Samples the boundary of the resulting visual-field scotoma (the portion
    /// of this lesion's perimeter that lies inside V1, plus V1 boundary clips).
    pub fn scotoma_boundary(self, params: RetinotopyParams, samples: usize) -> Vec<VisualPoint> {
        let n = samples.max(16);
        let mut pts = Vec::with_capacity(n);
        for i in 0..n {
            let theta = (core::f64::consts::TAU * i as f64) / n as f64;
            let (s, c) = float::sin_cos(theta);
            let cp = CorticalPoint::new(
                self.center.u_mm + self.radius_mm * c,
                self.center.v_mm + self.radius_mm * s,
            );
            if let Ok(vp) = params.cortical_to_visual(self.hemisphere, cp) {
                pts.push(vp);
            }
        }
        pts
    }
}

/// Evaluates which visual-field `probe_points` are blinded by `lesions`
/// (optionally unioned with a monocular physiological [`BlindSpot`]).
pub fn scotoma_mask(
    lesions: &[CorticalLesion],
    probe_points: &[VisualPoint],
    monocular_eye: Option<Eye>,
    params: RetinotopyParams,
) -> Vec<bool> {
    let blind_spot = monocular_eye.map(BlindSpot::standard);
    probe_points
        .iter()
        .map(|&vp| {
            let hit_bs = blind_spot.is_some_and(|bs| bs.contains(vp));
            hit_bs || lesions.iter().any(|l| l.blinds_visual_point(vp, params))
        })
        .collect()
}

/// Computes the Intersection-over-Union (Jaccard similarity) between two
/// boolean visual-field scotoma masks (`1.0` = identical blind patch).
pub fn scotoma_iou(mask_a: &[bool], mask_b: &[bool]) -> f64 {
    let n = mask_a.len().min(mask_b.len());
    let mut inter = 0usize;
    let mut union = 0usize;
    for i in 0..n {
        if mask_a[i] && mask_b[i] {
            inter += 1;
        }
        if mask_a[i] || mask_b[i] {
            union += 1;
        }
    }
    if union == 0 {
        1.0
    } else {
        inter as f64 / union as f64
    }
}

/// An inverse-problem candidate: a cortical lesion explaining a drawn blind
/// patch, together with how closely its forward-mapped scotoma matches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LesionCandidate {
    /// Proposed cortical lesion.
    pub lesion: CorticalLesion,
    /// Jaccard similarity (IoU in `[0, 1]`) against the target blind patch.
    pub match_iou: f64,
    /// Whether this candidate extends outside V1 (or into the monocular blind spot).
    pub extends_beyond_v1_or_blind_spot: bool,
}

/// Inverse retinotopy: maps a set of blinded visual-field points onto V1 and
/// fits the minimal enclosing circular [`CorticalLesion`] in each affected hemisphere.
pub fn lesions_from_scotoma(
    blind_points: &[VisualPoint],
    params: RetinotopyParams,
) -> Result<Vec<CorticalLesion>, PerceptionError> {
    if blind_points.is_empty() {
        return Err(PerceptionError::EmptySample);
    }
    let mut left_pts = Vec::new();
    let mut right_pts = Vec::new();
    for &vp in blind_points {
        let (hemi, cp) = params.visual_to_cortical(vp)?;
        match hemi {
            Hemisphere::Left => left_pts.push(cp),
            Hemisphere::Right => right_pts.push(cp),
        }
    }
    let mut out = Vec::new();
    if let Some(l) = fit_enclosing_disk(Hemisphere::Left, &left_pts) {
        out.push(l);
    }
    if let Some(l) = fit_enclosing_disk(Hemisphere::Right, &right_pts) {
        out.push(l);
    }
    Ok(out)
}

fn fit_enclosing_disk(hemisphere: Hemisphere, pts: &[CorticalPoint]) -> Option<CorticalLesion> {
    if pts.is_empty() {
        return None;
    }
    let mut min_u = f64::INFINITY;
    let mut max_u = f64::NEG_INFINITY;
    let mut min_v = f64::INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    for &p in pts {
        if p.u_mm < min_u {
            min_u = p.u_mm;
        }
        if p.u_mm > max_u {
            max_u = p.u_mm;
        }
        if p.v_mm < min_v {
            min_v = p.v_mm;
        }
        if p.v_mm > max_v {
            max_v = p.v_mm;
        }
    }
    let center = CorticalPoint::new(0.5 * (min_u + max_u), 0.5 * (min_v + max_v));
    let mut radius = 0.0_f64;
    for &p in pts {
        let d = center.distance_mm(p);
        if d > radius {
            radius = d;
        }
    }
    Some(CorticalLesion {
        hemisphere,
        center,
        radius_mm: radius.max(0.5),
    })
}

/// Finds a canonical pair of distinct cortical lesions that produce an
/// identical (or near-identical) observable blind patch in the visual field.
///
/// Two mechanisms create non-unique inverse solutions in striate cortex:
/// 1. **Border-crossing ambiguity** (binocular or monocular): when a scotoma
///    touches the vertical meridian (`x = 0`), a smaller lesion wholly inside
///    V1 and a larger lesion centred across the V1/V2 border cut out the same
///    V1 crescent and therefore blind the same visual field.
/// 2. **Blind-spot masking** (monocular): any cortical damage whose visual
///    projection falls inside the eye's physiological optic disc (`15°`
///    temporal, `-1.5°` inferior) adds no new monocular blind area, so a
///    lesion stopping at the blind-spot edge and a shifted/larger lesion
///    reaching inside the blind spot produce the exact same monocular scotoma.
pub fn find_equivalent_lesions(
    target_lesion: CorticalLesion,
    probe_grid: &[VisualPoint],
    monocular_eye: Option<Eye>,
    params: RetinotopyParams,
) -> Vec<LesionCandidate> {
    let target_mask = scotoma_mask(&[target_lesion], probe_grid, monocular_eye, params);
    let mut results = Vec::new();
    results.push(LesionCandidate {
        lesion: target_lesion,
        match_iou: 1.0,
        extends_beyond_v1_or_blind_spot: !params.is_inside_v1(target_lesion.center),
    });

    // Search for a genuinely distinct lesion (centre shifted by >= 1.5 mm or
    // radius changed by >= 1.5 mm) whose forward-mapped scotoma has maximal IoU.
    let mut best: Option<LesionCandidate> = None;
    let base_u = target_lesion.center.u_mm;
    let base_v = target_lesion.center.v_mm;
    let base_r = target_lesion.radius_mm;

    for du_step in -6i32..=6 {
        let du = du_step as f64 * 0.75;
        for dv_step in -10i32..=10 {
            let dv = dv_step as f64 * 0.9;
            let shift = float::sqrt(du * du + dv * dv);
            for dr_step in -4i32..=8 {
                let dr = dr_step as f64 * 0.8;
                if shift < 1.5 && float::abs(dr) < 1.5 {
                    continue;
                }
                let r = base_r + dr;
                if r <= 1.0 {
                    continue;
                }
                let cand = CorticalLesion {
                    hemisphere: target_lesion.hemisphere,
                    center: CorticalPoint::new(base_u + du, base_v + dv),
                    radius_mm: r,
                };
                let mask = scotoma_mask(&[cand], probe_grid, monocular_eye, params);
                let iou = scotoma_iou(&target_mask, &mask);
                if iou >= 0.90 {
                    let cand_entry = LesionCandidate {
                        lesion: cand,
                        match_iou: iou,
                        extends_beyond_v1_or_blind_spot: !params.is_inside_v1(cand.center)
                            || monocular_eye.is_some(),
                    };
                    let replace = match best {
                        None => true,
                        Some(prev) => {
                            iou > prev.match_iou + 1e-6
                                || (float::abs(iou - prev.match_iou) <= 1e-6
                                    && cand.center.distance_mm(target_lesion.center)
                                        > prev.lesion.center.distance_mm(target_lesion.center))
                        }
                    };
                    if replace {
                        best = Some(cand_entry);
                    }
                }
            }
        }
    }

    if let Some(alt) = best {
        results.push(alt);
    }
    results
}
