//! Cited layered-surface parameter blocks (`Layers`) referenced by
//! [`crate::catalog::MATERIALS`].

use crate::{cite, AnisotropyLayer, ClearcoatLayer, Layers, SheenLayer};

/// Shorthand for a cited clearcoat layer.
const fn clearcoat(strength: f64, roughness: f64, source: &'static str) -> Option<ClearcoatLayer> {
    Some(ClearcoatLayer {
        strength: cite(strength, source),
        roughness: cite(roughness, source),
    })
}

/// Shorthand for a cited sheen layer.
const fn sheen(color: [f64; 3], roughness: f64, source: &'static str) -> Option<SheenLayer> {
    Some(SheenLayer {
        color: cite(color, source),
        roughness: cite(roughness, source),
    })
}

/// Shorthand for a cited anisotropy layer.
const fn anisotropy(
    strength: f64,
    direction: f64,
    source: &'static str,
) -> Option<AnisotropyLayer> {
    Some(AnisotropyLayer {
        strength: cite(strength, source),
        direction: cite(direction, source),
    })
}

pub(crate) static OAK: Layers = Layers {
    clearcoat: clearcoat(0.75, 0.15, "filament"),
    sheen: None,
    anisotropy: None,
};

pub(crate) static WALNUT: Layers = Layers {
    clearcoat: clearcoat(0.65, 0.18, "filament"),
    sheen: None,
    anisotropy: None,
};

pub(crate) static STEEL: Layers = Layers {
    clearcoat: None,
    sheen: None,
    anisotropy: anisotropy(0.25, 0.0, "openpbr"),
};

pub(crate) static BRUSHED_STEEL: Layers = Layers {
    clearcoat: None,
    sheen: None,
    anisotropy: anisotropy(0.80, 0.0, "filament"),
};

pub(crate) static WOOL_CARPET: Layers = Layers {
    clearcoat: None,
    sheen: sheen([0.45, 0.22, 0.18], 0.85, "estevez-kulla"),
    anisotropy: None,
};

pub(crate) static COTTON: Layers = Layers {
    clearcoat: None,
    sheen: sheen([0.85, 0.85, 0.83], 0.75, "estevez-kulla"),
    anisotropy: None,
};

pub(crate) static LINEN: Layers = Layers {
    clearcoat: None,
    sheen: sheen([0.78, 0.75, 0.66], 0.70, "estevez-kulla"),
    anisotropy: None,
};

pub(crate) static VELVET: Layers = Layers {
    clearcoat: None,
    sheen: sheen([0.75, 0.22, 0.28], 0.35, "estevez-kulla"),
    anisotropy: None,
};

pub(crate) static SATIN: Layers = Layers {
    clearcoat: None,
    sheen: sheen([0.55, 0.65, 0.90], 0.30, "estevez-kulla"),
    anisotropy: anisotropy(0.60, 0.0, "openpbr"),
};

pub(crate) static LEATHER: Layers = Layers {
    clearcoat: clearcoat(0.35, 0.35, "filament"),
    sheen: None,
    anisotropy: None,
};

pub(crate) static LACQUER: Layers = Layers {
    clearcoat: clearcoat(1.0, 0.05, "filament"),
    sheen: None,
    anisotropy: None,
};

#[cfg(test)]
mod tests {
    use super::*;
    use core::hint::black_box;

    /// Runtime invocation of `clearcoat`, `sheen`, and `anisotropy` populates
    /// their cited layer structs without compile-time folding.
    #[test]
    fn layer_builders_populate_cited_fields_at_runtime() {
        let cc = black_box(clearcoat(
            black_box(0.75),
            black_box(0.15),
            black_box("filament"),
        ))
        .unwrap();
        assert_eq!(cc.strength, cite(0.75, "filament"));
        assert_eq!(cc.roughness, cite(0.15, "filament"));

        let sh = black_box(sheen(
            black_box([0.75, 0.22, 0.28]),
            black_box(0.35),
            black_box("estevez-kulla"),
        ))
        .unwrap();
        assert_eq!(sh.color, cite([0.75, 0.22, 0.28], "estevez-kulla"));
        assert_eq!(sh.roughness, cite(0.35, "estevez-kulla"));

        let an = black_box(anisotropy(
            black_box(0.60),
            black_box(0.0),
            black_box("openpbr"),
        ))
        .unwrap();
        assert_eq!(an.strength, cite(0.60, "openpbr"));
        assert_eq!(an.direction, cite(0.0, "openpbr"));
    }
}
