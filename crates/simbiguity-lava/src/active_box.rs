//! Inclusive grid bounding box and per-row spans used to restrict lava solver
//! sweeps to active wet cells.

/// Inclusive horizontal span `[min_x..=max_x]` of active cells on one grid row.
/// Empty when `min_x > max_x`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RowSpan {
    pub(crate) min_x: usize,
    pub(crate) max_x: usize,
}

impl RowSpan {
    /// Empty row span containing no cells.
    pub(crate) const EMPTY: Self = Self {
        min_x: usize::MAX,
        max_x: 0,
    };

    /// Returns `true` when this span contains no cells.
    #[inline]
    pub(crate) const fn is_empty(self) -> bool {
        self.min_x > self.max_x
    }

    /// Expands this span to include column `x`.
    #[inline]
    pub(crate) fn include(&mut self, x: usize) {
        self.min_x = self.min_x.min(x);
        self.max_x = self.max_x.max(x);
    }

    /// Expands this span by one cell on each horizontal side, clamped to `0..width`.
    #[inline]
    pub(crate) fn expand_x(self, width: usize) -> Self {
        if self.is_empty() {
            return self;
        }
        Self {
            min_x: self.min_x.saturating_sub(1),
            max_x: (self.max_x + 1).min(width - 1),
        }
    }

    /// Returns the union of two spans.
    #[inline]
    pub(crate) fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        Self {
            min_x: self.min_x.min(other.min_x),
            max_x: self.max_x.max(other.max_x),
        }
    }

    /// Returns a span covering an entire row `0..width`.
    #[inline]
    pub(crate) const fn full(width: usize) -> Self {
        Self {
            min_x: 0,
            max_x: width - 1,
        }
    }
}

/// Inclusive grid bounding box `[min_x..=max_x] × [min_z..=max_z]` of cells
/// active during a solver substep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ActiveBox {
    pub(crate) min_x: usize,
    pub(crate) max_x: usize,
    pub(crate) min_z: usize,
    pub(crate) max_z: usize,
}

impl ActiveBox {
    /// Expands `slot` to include `(x, z)`, initializing it when empty.
    #[inline]
    pub(crate) fn include_point(slot: &mut Option<Self>, x: usize, z: usize) {
        match slot {
            Some(b) => {
                b.min_x = b.min_x.min(x);
                b.max_x = b.max_x.max(x);
                b.min_z = b.min_z.min(z);
                b.max_z = b.max_z.max(z);
            }
            None => {
                *slot = Some(Self {
                    min_x: x,
                    max_x: x,
                    min_z: z,
                    max_z: z,
                });
            }
        }
    }

    /// Expands this box by a one-cell halo clamped to `0..width` and `0..height`.
    #[inline]
    pub(crate) fn expand(self, width: usize, height: usize) -> Self {
        Self {
            min_x: self.min_x.saturating_sub(1),
            max_x: (self.max_x + 1).min(width - 1),
            min_z: self.min_z.saturating_sub(1),
            max_z: (self.max_z + 1).min(height - 1),
        }
    }

    /// Returns the union bounding box enclosing both `self` and `other`.
    #[inline]
    pub(crate) fn union(self, other: Self) -> Self {
        Self {
            min_x: self.min_x.min(other.min_x),
            max_x: self.max_x.max(other.max_x),
            min_z: self.min_z.min(other.min_z),
            max_z: self.max_z.max(other.max_z),
        }
    }

    /// Returns a box spanning the entire `width × height` grid.
    #[inline]
    pub(crate) fn full(width: usize, height: usize) -> Self {
        Self {
            min_x: 0,
            max_x: width - 1,
            min_z: 0,
            max_z: height - 1,
        }
    }

    /// Builds an `ActiveBox` from accumulated min/max bounds, returning `None`
    /// when no active cell was recorded (`min_x > max_x`).
    #[inline]
    pub(crate) fn from_bounds(
        min_x: usize,
        max_x: usize,
        min_z: usize,
        max_z: usize,
    ) -> Option<Self> {
        if min_x <= max_x {
            Some(Self {
                min_x,
                max_x,
                min_z,
                max_z,
            })
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ActiveBox, RowSpan};

    /// Verifies `ActiveBox` and `RowSpan` point inclusion, halo expansion
    /// clamping, union, full-grid construction, and empty-vs-populated bounds.
    #[test]
    fn active_box_operations_clamp_and_merge_cleanly() {
        let mut slot = None;
        ActiveBox::include_point(&mut slot, 4, 7);
        assert_eq!(
            slot,
            Some(ActiveBox {
                min_x: 4,
                max_x: 4,
                min_z: 7,
                max_z: 7,
            })
        );
        ActiveBox::include_point(&mut slot, 1, 9);
        let b = slot.expect("non-empty box");
        assert_eq!(
            b,
            ActiveBox {
                min_x: 1,
                max_x: 4,
                min_z: 7,
                max_z: 9,
            }
        );

        let expanded = b.expand(6, 10);
        assert_eq!(
            expanded,
            ActiveBox {
                min_x: 0,
                max_x: 5,
                min_z: 6,
                max_z: 9,
            }
        );

        let corner = ActiveBox {
            min_x: 0,
            max_x: 0,
            min_z: 0,
            max_z: 0,
        };
        assert_eq!(
            corner.expand(4, 4),
            ActiveBox {
                min_x: 0,
                max_x: 1,
                min_z: 0,
                max_z: 1,
            }
        );

        assert_eq!(
            corner.union(b),
            ActiveBox {
                min_x: 0,
                max_x: 4,
                min_z: 0,
                max_z: 9,
            }
        );
        assert_eq!(
            ActiveBox::full(12, 8),
            ActiveBox {
                min_x: 0,
                max_x: 11,
                min_z: 0,
                max_z: 7,
            }
        );
        assert_eq!(ActiveBox::from_bounds(usize::MAX, 0, usize::MAX, 0), None);
        assert_eq!(
            ActiveBox::from_bounds(2, 5, 3, 4),
            Some(ActiveBox {
                min_x: 2,
                max_x: 5,
                min_z: 3,
                max_z: 4,
            })
        );

        let mut rs = RowSpan::EMPTY;
        assert!(rs.is_empty());
        assert!(rs.expand_x(10).is_empty());
        rs.include(5);
        rs.include(2);
        assert_eq!(rs, RowSpan { min_x: 2, max_x: 5 });
        assert_eq!(rs.expand_x(6), RowSpan { min_x: 1, max_x: 5 });
        assert_eq!(rs.union(RowSpan::EMPTY), rs);
        assert_eq!(RowSpan::EMPTY.union(rs), rs);
        assert_eq!(
            rs.union(RowSpan { min_x: 4, max_x: 9 }),
            RowSpan { min_x: 2, max_x: 9 }
        );
        assert_eq!(RowSpan::full(8), RowSpan { min_x: 0, max_x: 7 });
    }
}
