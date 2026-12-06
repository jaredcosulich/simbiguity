//! Axis-aligned bounding boxes.
//!
//! The cheapest useful shape around anything: six numbers, the smallest and
//! largest `x`, `y` and `z`. Two boxes overlap only if they overlap on all
//! three axes, and a ray enters a box where it has crossed all three pairs
//! of walls (the slab method). Cheap tests like these are what make a
//! [`Bvh`](crate::Bvh) fast.

use simbiguity_math::{Mat4, Vec3};

use crate::ray::Ray;

/// An axis-aligned bounding box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    /// Minimum corner.
    pub min: Vec3,
    /// Maximum corner.
    pub max: Vec3,
}

impl Aabb {
    /// The box that contains nothing; growing it by a point gives that point.
    pub const EMPTY: Aabb = Aabb {
        min: Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY),
        max: Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
    };

    /// A box around a single point.
    pub fn point(p: Vec3) -> Aabb {
        Aabb { min: p, max: p }
    }

    /// The smallest box holding every point (empty for no points).
    pub fn around(points: impl IntoIterator<Item = Vec3>) -> Aabb {
        points.into_iter().fold(Aabb::EMPTY, Aabb::including)
    }

    /// `true` for [`Aabb::EMPTY`] (min above max on some axis).
    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x || self.min.y > self.max.y || self.min.z > self.max.z
    }

    /// The box grown to contain `p`.
    pub fn including(self, p: Vec3) -> Aabb {
        Aabb {
            min: Vec3::new(
                self.min.x.min(p.x),
                self.min.y.min(p.y),
                self.min.z.min(p.z),
            ),
            max: Vec3::new(
                self.max.x.max(p.x),
                self.max.y.max(p.y),
                self.max.z.max(p.z),
            ),
        }
    }

    /// The smallest box holding both boxes.
    pub fn union(self, other: Aabb) -> Aabb {
        if other.is_empty() {
            return self;
        }
        self.including(other.min).including(other.max)
    }

    /// The box grown by `margin` on every side.
    pub fn expanded(self, margin: f64) -> Aabb {
        let m = Vec3::new(margin, margin, margin);
        Aabb {
            min: self.min - m,
            max: self.max + m,
        }
    }

    /// The middle of the box.
    pub fn centre(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    /// Width, height and depth.
    pub fn size(&self) -> Vec3 {
        self.max - self.min
    }

    /// The axis (`0` = x, `1` = y, `2` = z) along which the box is longest.
    pub fn longest_axis(&self) -> usize {
        let s = self.size();
        if s.x >= s.y && s.x >= s.z {
            0
        } else if s.y >= s.z {
            1
        } else {
            2
        }
    }

    /// `true` when the boxes share any point (touching counts).
    pub fn overlaps(&self, other: &Aabb) -> bool {
        self.min.x <= other.max.x
            && other.min.x <= self.max.x
            && self.min.y <= other.max.y
            && other.min.y <= self.max.y
            && self.min.z <= other.max.z
            && other.min.z <= self.max.z
    }

    /// `true` when `p` is inside the box or on its surface.
    pub fn contains(&self, p: Vec3) -> bool {
        (self.min.x..=self.max.x).contains(&p.x)
            && (self.min.y..=self.max.y).contains(&p.y)
            && (self.min.z..=self.max.z).contains(&p.z)
    }

    /// The world-space box around this box after `transform`.
    pub fn transformed(&self, transform: &Mat4) -> Aabb {
        let mut out = Aabb::EMPTY;
        for i in 0..8 {
            let corner = Vec3::new(
                if i & 1 == 0 { self.min.x } else { self.max.x },
                if i & 2 == 0 { self.min.y } else { self.max.y },
                if i & 4 == 0 { self.min.z } else { self.max.z },
            );
            out = out.including(transform.transform_point(corner));
        }
        out
    }

    /// Distance along `ray` to where it enters this box (`0` if it starts
    /// inside), or `None` if it misses. The **slab method**: between each
    /// pair of parallel walls the ray is inside for one interval of `t`;
    /// it is inside the box where all three intervals overlap.
    pub fn intersect(&self, ray: &Ray) -> Option<f64> {
        let mut t_near: f64 = 0.0;
        let mut t_far = f64::INFINITY;
        for (o, d, lo, hi) in [
            (ray.origin.x, ray.dir.x, self.min.x, self.max.x),
            (ray.origin.y, ray.dir.y, self.min.y, self.max.y),
            (ray.origin.z, ray.dir.z, self.min.z, self.max.z),
        ] {
            if d == 0.0 {
                if o < lo || o > hi {
                    return None;
                }
                continue;
            }
            let (a, b) = ((lo - o) / d, (hi - o) / d);
            let (a, b) = if a < b { (a, b) } else { (b, a) };
            t_near = t_near.max(a);
            t_far = t_far.min(b);
            if t_near > t_far {
                return None;
            }
        }
        Some(t_near)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::{Mat4, Quat, Vec3};

    fn unit() -> Aabb {
        Aabb {
            min: Vec3::new(-1.0, -1.0, -1.0),
            max: Vec3::new(1.0, 1.0, 1.0),
        }
    }

    fn ray(origin: Vec3, dir: Vec3) -> Ray {
        Ray::new(origin, dir.normalize().unwrap())
    }

    /// A ray from 5 m in front of a 2 m box, aimed straight at it, enters
    /// at the near face 4 m away: the slab method's `t_near`.
    #[test]
    fn ray_hits_the_near_face() {
        let r = ray(Vec3::new(0.0, 0.0, 5.0), -Vec3::Z);
        assert_eq!(unit().intersect(&r), Some(4.0));
        assert_eq!(r.at(4.0), Vec3::new(0.0, 0.0, 1.0));
    }

    /// A ray that passes beside the box, points away from it, or crosses
    /// two slabs at different times (the diagonal) misses.
    #[test]
    fn ray_misses() {
        assert_eq!(
            unit().intersect(&ray(Vec3::new(3.0, 0.0, 5.0), -Vec3::Z)),
            None
        );
        assert_eq!(
            unit().intersect(&ray(Vec3::new(0.0, 0.0, 5.0), Vec3::Z)),
            None
        );
        let diagonal = ray(Vec3::new(5.0, 0.0, 5.0), Vec3::new(-1.0, 0.0, 0.2));
        assert_eq!(unit().intersect(&diagonal), None);
    }

    /// A ray that starts inside the box is "in it" straight away, at
    /// distance zero, which is what picking from inside a room needs.
    #[test]
    fn ray_from_inside_hits_at_zero() {
        assert_eq!(unit().intersect(&ray(Vec3::ZERO, Vec3::X)), Some(0.0));
    }

    /// A ray parallel to a pair of walls only hits if it runs between
    /// them: the `dir = 0` case of the slab method.
    #[test]
    fn parallel_ray_hits_only_between_the_walls() {
        let inside = Ray::new(Vec3::new(0.5, 5.0, 0.0), -Vec3::Y);
        assert_eq!(unit().intersect(&inside), Some(4.0));
        let outside = Ray::new(Vec3::new(1.5, 5.0, 0.0), -Vec3::Y);
        assert_eq!(unit().intersect(&outside), None);
    }

    /// The empty box grows to a point, then to the box around every point
    /// it has been given.
    #[test]
    fn boxes_grow_by_points() {
        assert!(Aabb::EMPTY.is_empty());
        let b = Aabb::EMPTY.including(Vec3::X);
        assert_eq!(b, Aabb::point(Vec3::X));
        let b = b.including(Vec3::new(-1.0, 2.0, 0.0));
        assert_eq!(
            (b.min, b.max),
            (Vec3::new(-1.0, 0.0, 0.0), Vec3::new(1.0, 2.0, 0.0))
        );
        assert!(!b.is_empty());
    }

    /// `around` folds `including` over a list: no points is the empty box.
    #[test]
    fn around_holds_every_point() {
        assert!(Aabb::around([]).is_empty());
        let b = Aabb::around([Vec3::new(1.0, -2.0, 3.0), Vec3::new(-1.0, 4.0, 0.0)]);
        assert_eq!(b.min, Vec3::new(-1.0, -2.0, 0.0));
        assert_eq!(b.max, Vec3::new(1.0, 4.0, 3.0));
    }

    /// Joining with the empty box changes nothing; joining two boxes gives
    /// the box around both.
    #[test]
    fn union_ignores_the_empty_box() {
        assert_eq!(unit().union(Aabb::EMPTY), unit());
        assert_eq!(Aabb::EMPTY.union(unit()), unit());
        let far = Aabb::point(Vec3::new(3.0, 0.0, 0.0));
        assert_eq!(unit().union(far).max, Vec3::new(3.0, 1.0, 1.0));
    }

    /// Expanding adds the margin on every side.
    #[test]
    fn expanded_adds_margin() {
        let b = Aabb::point(Vec3::ZERO).expanded(0.5);
        assert_eq!(b.min, Vec3::new(-0.5, -0.5, -0.5));
        assert_eq!(b.max, Vec3::new(0.5, 0.5, 0.5));
    }

    /// A box 4 × 2 × 6 m from (0, 0, 0) is centred at (2, 1, 3), and its
    /// longest axis is z (number 2); ties go to the earlier axis.
    #[test]
    fn centre_size_and_longest_axis() {
        let b = Aabb {
            min: Vec3::ZERO,
            max: Vec3::new(4.0, 2.0, 6.0),
        };
        assert_eq!(b.centre(), Vec3::new(2.0, 1.0, 3.0));
        assert_eq!(b.size(), Vec3::new(4.0, 2.0, 6.0));
        assert_eq!(b.longest_axis(), 2);
        assert_eq!(unit().longest_axis(), 0);
        let tall = Aabb::point(Vec3::ZERO).including(Vec3::new(1.0, 3.0, 3.0));
        assert_eq!(tall.longest_axis(), 1);
    }

    /// Boxes overlap only if they overlap on all three axes; touching
    /// faces count, and a point on the surface is contained.
    #[test]
    fn overlap_and_containment_include_the_surface() {
        let right = Aabb {
            min: Vec3::new(1.0, -1.0, -1.0),
            max: Vec3::new(3.0, 1.0, 1.0),
        };
        assert!(unit().overlaps(&right));
        let above_right = Aabb {
            min: Vec3::new(1.5, 1.5, -1.0),
            max: Vec3::new(3.0, 3.0, 1.0),
        };
        assert!(!unit().overlaps(&above_right));
        assert!(unit().contains(Vec3::new(1.0, 0.0, 0.0)));
        assert!(!unit().contains(Vec3::new(1.0, 0.0, 1.5)));
    }

    /// A moved box is the box around every moved corner; a box turned 45°
    /// about y reaches √2 out in x (its corner now points along x).
    #[test]
    fn transformed_bounds_the_moved_box() {
        let b = unit().transformed(&Mat4::translation(Vec3::new(5.0, 0.0, 0.0)));
        assert_eq!((b.min.x, b.max.x), (4.0, 6.0));
        let r = Mat4::rotation(Quat::from_axis_angle(Vec3::Y, core::f64::consts::FRAC_PI_4));
        let rb = unit().transformed(&r);
        assert!((rb.max.x - core::f64::consts::SQRT_2).abs() < 1e-9);
    }
}
