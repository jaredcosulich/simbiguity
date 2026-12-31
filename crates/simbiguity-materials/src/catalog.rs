//! The catalog itself: about 25 materials that cover an old house and its
//! garden, the sources they cite, and lookup by id.
//!
//! Adding a material is one entry in [`MATERIALS`]: give it a new id and
//! cite a [`Source`] (adding one to [`SOURCES`] if needed) for every number.

use crate::{
    catalog_granular as granular, catalog_layers as layers, catalog_strength as strength,
    catalog_subsurface as sss, cite, Cited, Elastic, Geology, Heat, Layers, Look, Material,
    MaterialError, Mechanics, Phase, Porous, Sound, Source, Subsurface, Transmission,
};

/// The source key for numbers that are judged rather than measured. They
/// are honest placeholders: replace one with a measured value and a real
/// source when you find it.
pub const ESTIMATE: &str = "estimate";

/// Every source the catalog cites. Keep them in one place so a reviewer can
/// check them.
pub const SOURCES: &[Source] = &[
    Source {
        key: "incropera",
        title: "Bergman, Lavine, Incropera & DeWitt, Fundamentals of Heat and Mass Transfer, 7th ed., Appendix A, Tables A.1 and A.3 (properties at 300 K)",
        locator: "ISBN 978-0-470-50197-9",
    },
    Source {
        key: "et-density",
        title: "The Engineering ToolBox, Densities of Solids",
        locator: "https://www.engineeringtoolbox.com/density-solids-d_1265.html",
    },
    Source {
        key: "et-conductivity",
        title: "The Engineering ToolBox, Thermal Conductivity of Selected Materials and Gases",
        locator: "https://www.engineeringtoolbox.com/thermal-conductivity-d_429.html",
    },
    Source {
        key: "et-specific-heat",
        title: "The Engineering ToolBox, Specific Heat of Solids",
        locator: "https://www.engineeringtoolbox.com/specific-heat-solids-d_154.html",
    },
    Source {
        key: "et-emissivity",
        title: "The Engineering ToolBox, Emissivity Coefficients of Common Materials",
        locator: "https://www.engineeringtoolbox.com/emissivity-coefficients-d_447.html",
    },
    Source {
        key: "et-friction",
        title: "The Engineering ToolBox, Friction and Friction Coefficients for Various Materials",
        locator: "https://www.engineeringtoolbox.com/friction-coefficients-d_778.html",
    },
    Source {
        key: "serway",
        title: "Serway & Jewett, Physics for Scientists and Engineers, 9th ed., Table 5.1 (coefficients of friction)",
        locator: "ISBN 978-1-133-94727-1",
    },
    Source {
        key: "serway-density",
        title: "Serway & Jewett, Physics for Scientists and Engineers, 9th ed., Table 14.1 (densities of common substances)",
        locator: "ISBN 978-1-133-94727-1",
    },
    Source {
        key: "et-absorption",
        title: "The Engineering ToolBox, Sound Absorption Coefficients of Common Materials (octave bands 125 Hz to 4 kHz)",
        locator: "https://www.engineeringtoolbox.com/accoustic-sound-absorption-d_68.html",
    },
    Source {
        key: "et-air",
        title: "The Engineering ToolBox, Air: Thermophysical Properties (20 °C, 1 atm)",
        locator: "https://www.engineeringtoolbox.com/air-properties-d_156.html",
    },
    Source {
        key: "et-water",
        title: "The Engineering ToolBox, Water: Thermophysical Properties (20 °C)",
        locator: "https://www.engineeringtoolbox.com/water-thermal-properties-d_162.html",
    },
    Source {
        key: "physicallybased",
        title: "Physically Based: a database of physically based values for CG artists (metal base colours)",
        locator: "https://physicallybased.info/",
    },
    Source {
        key: "refractiveindex",
        title: "Polyanskiy, RefractiveIndex.INFO database (values at 589 nm)",
        locator: "https://refractiveindex.info/",
    },
    Source {
        key: "schott",
        title: "SCHOTT Optical Glass Data Sheets: N-BK7 (517642.251) and N-SF11 (785258.322), Sellmeier coefficients, two-point F/C Cauchy fit, density and elastic moduli",
        locator: "https://www.schott.com/shop/advanced-optics/en/Optical-Glass/c/glass-OpticalGlass",
    },
    Source {
        key: "et-youngs-modulus",
        title: "The Engineering ToolBox, Young's Modulus, Tensile Strength and Yield Strength Values for some Materials",
        locator: "https://www.engineeringtoolbox.com/young-modulus-d_417.html",
    },
    Source {
        key: "et-poisson",
        title: "The Engineering ToolBox, Poisson's Ratio for common materials",
        locator: "https://www.engineeringtoolbox.com/poissons-ratio-d_1224.html",
    },
    Source {
        key: "wood-handbook",
        title: "Forest Products Laboratory, Wood Handbook: Wood as an Engineering Material, FPL-GTR-190 (2010), Tables 5-2 and 5-3a (elastic ratios and moduli at 12% moisture)",
        locator: "https://www.fpl.fs.usda.gov/documnts/fplgtr/fpl_gtr190.pdf",
    },
    Source {
        key: "cremer-heckl",
        title: "Cremer, Heckl & Petersson, Structure-Borne Sound, 3rd ed. (Springer 2005), table of material constants and loss factors",
        locator: "ISBN 978-3-540-22696-3",
    },
    Source {
        key: "pope-fry",
        title: "Pope & Fry, Absorption spectrum (380-700 nm) of pure water. II. Integrating cavity measurements, Applied Optics 36(33), pp. 8710-8723 (1997)",
        locator: "https://doi.org/10.1364/AO.36.008710",
    },
    Source {
        key: "filament",
        title: "Guy & Agopian, Physically Based Rendering in Filament (§4.9 clearcoat, §4.10 cloth sheen, §4.11 anisotropy)",
        locator: "https://google.github.io/filament/Filament.html",
    },
    Source {
        key: "openpbr",
        title: "Academy Software Foundation, OpenPBR Surface Specification (coat, fuzz/sheen and specular anisotropy reference values)",
        locator: "https://academysoftwarefoundation.github.io/OpenPBR/",
    },
    Source {
        key: "estevez-kulla",
        title: "Estevez & Kulla, Production Friendly Microfacet Sheen BRDF, SIGGRAPH 2017 Course Notes (Charlie sheen parameters)",
        locator: "https://blog.selfshadow.com/publications/s2017-shading-course/",
    },
    Source {
        key: "hall-hoff",
        title: "Hall & Hoff, Water Transport in Brick, Stone and Concrete, 3rd ed. (CRC Press, 2021), Chapters 3–4 (porosity and capillary sorptivity tables)",
        locator: "ISBN 978-0-367-18954-9",
    },
    Source {
        key: "alava-niskanen",
        title: "Alava & Niskanen, The physics of paper, Reports on Progress in Physics 69(3), pp. 669–723 (2006)",
        locator: "https://doi.org/10.1088/0034-4885/69/3/R03",
    },
    Source {
        key: "pan-gibson",
        title: "Pan & Gibson, Thermal and Moisture Transport in Fibrous Materials (Woodhead Publishing, 2006), Chapter 3 (wicking and porosity of cotton and linen)",
        locator: "ISBN 978-1-84569-057-1",
    },
    Source {
        key: "ashby",
        title: "M. F. Ashby, Materials Selection in Mechanical Design, 4th ed. (Butterworth-Heinemann 2011), material property charts (fracture toughness, tensile strength, Weibull modulus)",
        locator: "ISBN 978-1-85617-663-7",
    },
    Source {
        key: "lawn",
        title: "B. R. Lawn, Fracture of Brittle Solids, 2nd ed. (Cambridge University Press 1993), Ch. 1-2 (Griffith-Irwin toughness, surface flaws, Hertzian cone cracks)",
        locator: "ISBN 978-0-521-40972-8",
    },
    Source {
        key: "anderson",
        title: "T. L. Anderson, Fracture Mechanics: Fundamentals and Applications, 4th ed. (CRC Press 2017), Tables 2.1-2.3 (fracture toughness of ceramics, rocks, ice and metals)",
        locator: "ISBN 978-1-4987-2813-3",
    },
    Source {
        key: "johnson-christy",
        title: "Johnson & Christy, Optical Constants of the Noble Metals, Physical Review B 6(12), pp. 4370–4379 (1972)",
        locator: "https://doi.org/10.1103/PhysRevB.6.4370",
    },
    Source {
        key: "jensen-2001",
        title: "Jensen, Marschner, Levoy & Hanrahan, A Practical Model for Subsurface Light Transport, SIGGRAPH 2001, Table 1 (measured σ_s' and σ_a)",
        locator: "https://doi.org/10.1145/383259.383319",
    },
    Source {
        key: "donner-jensen",
        title: "Donner & Jensen, Light Diffusion in Multi-Layered Translucent Materials, SIGGRAPH 2005 / A Spectral BSSRDF for Shading Human Skin, EGSR 2006",
        locator: "https://doi.org/10.1145/1073204.1073308",
    },
    Source {
        key: "fernandez-oliveras-2013",
        title: "Fernández-Oliveras, Rubiño & Pérez, Scattering and absorption properties of biomaterials for dental restorative applications, J. Eur. Opt. Soc. Rap. Public. 8, 13056 (2013), Table 4 (measured μ_a, μ_s', g and l_eff at 632.8, 514.5 and 457.9 nm)",
        locator: "https://doi.org/10.2971/jeos.2013.13056",
    },
    Source {
        key: "whipple-tucker",
        title: "Whipple & Tucker, Dynamics of the stream-power river incision model: Implications for height limits of mountain ranges, landscape response timescales, and research needs, J. Geophys. Res. 104(B8), pp. 17661–17674 (1999)",
        locator: "https://doi.org/10.1029/1999JB900120",
    },
    Source {
        key: "stock-montgomery",
        title: "Stock & Montgomery, Geologic constraints on bedrock river incision using the stream power law, J. Geophys. Res. 104(B3), pp. 4983–4993 (1999)",
        locator: "https://doi.org/10.1029/98JB02139",
    },
    Source {
        key: "selby",
        title: "M. J. Selby, Hillslope Materials and Processes, 2nd ed. (Oxford University Press, 1993), Tables 5.2 and 12.1 (rock mass strength and talus angles of repose)",
        locator: "ISBN 978-0-19-874183-1",
    },
    Source {
        key: "hedstrom-pomeroy",
        title: "Hedstrom & Pomeroy, Measurements and modelling of snow interception in the boreal forest, Hydrological Processes 12(10-11), pp. 1611–1625 (1998) (fresh snow density by air temperature)",
        locator: "https://doi.org/10.1002/(SICI)1099-1085(199808/09)12:10/11<1611::AID-HYP684>3.0.CO;2-4",
    },
    Source {
        key: "sturm-1997",
        title: "Sturm, Holmgren, König & Morris, The thermal conductivity of seasonal snow, Journal of Glaciology 43(143), pp. 26–41 (1997)",
        locator: "https://doi.org/10.3189/S0022143000002781",
    },
    Source {
        key: "warren-wiscombe",
        title: "Warren & Wiscombe, A model for the spectral albedo of snow, Journal of the Atmospheric Sciences 37(12), pp. 2734–2745 (1980)",
        locator: "https://doi.org/10.1175/1520-0469(1980)037<2734:AMFTSA>2.0.CO;2",
    },
    Source {
        key: "usace-1956",
        title: "U.S. Army Corps of Engineers, Snow Hydrology: Summary Report of the Snow Investigations (North Pacific Division, Portland, OR, 1956)",
        locator: "https://usace.contentdm.oclc.org/digital/collection/p266001coll1/id/4172",
    },
    Source {
        key: "beverloo",
        title: "W. A. Beverloo, H. A. Leniger & J. van de Velde, The flow of granular solids through orifices, Chemical Engineering Science 15(3-4), pp. 260–269 (1961)",
        locator: "https://doi.org/10.1016/0009-2509(61)85030-6",
    },
    Source {
        key: "nedderman",
        title: "R. M. Nedderman, Statics and Kinematics of Granular Materials (Cambridge University Press, 1992), Ch. 2 & 10 (angle of repose, Beverloo C ≈ 0.58, k ≈ 1.5)",
        locator: "ISBN 978-0-521-40435-8",
    },
    Source {
        key: "et-repose",
        title: "The Engineering ToolBox, Angle of Repose and Bulk Density of Granular Materials",
        locator: "https://www.engineeringtoolbox.com/angle-repose-d_1982.html",
    },
    Source {
        key: ESTIMATE,
        title: "Estimate: judged against reference photographs and the ranges in the handbooks above, not measured",
        locator: "https://github.com/jaredcosulich/simbiguity/tree/main/crates/simbiguity-materials",
    },
];

/// The source with this key, if the catalog has one.
pub fn source(key: &str) -> Option<&'static Source> {
    SOURCES.iter().find(|s| s.key == key)
}

/// Every material, in a stable order.
pub fn all() -> &'static [Material] {
    MATERIALS
}

/// The material with this stable id, e.g. `find("oak")`.
pub fn find(id: &str) -> Result<&'static Material, MaterialError> {
    MATERIALS
        .iter()
        .find(|m| m.id == id)
        .ok_or(MaterialError::UnknownMaterial)
}

// Octave-band absorption rows (125, 250, 500, 1k, 2k, 4k Hz) as the
// handbook tables give them, shared by every material they describe.
const ABS_WOOD_FLOOR: Cited<[f64; 6]> = cite([0.15, 0.11, 0.10, 0.07, 0.06, 0.07], "et-absorption");
const ABS_BRICK: Cited<[f64; 6]> = cite([0.03, 0.03, 0.03, 0.04, 0.05, 0.07], "et-absorption");
const ABS_PLASTER: Cited<[f64; 6]> = cite([0.013, 0.015, 0.02, 0.03, 0.04, 0.05], "et-absorption");
const ABS_CONCRETE: Cited<[f64; 6]> = cite([0.01, 0.01, 0.02, 0.02, 0.02, 0.03], "et-absorption");
const ABS_HARD_SMOOTH: Cited<[f64; 6]> =
    cite([0.01, 0.01, 0.01, 0.01, 0.02, 0.02], "et-absorption");
const ABS_GLASS: Cited<[f64; 6]> = cite([0.35, 0.25, 0.18, 0.12, 0.07, 0.04], "et-absorption");
const ABS_CARPET: Cited<[f64; 6]> = cite([0.02, 0.06, 0.14, 0.37, 0.60, 0.65], "et-absorption");
const ABS_LIGHT_FABRIC: Cited<[f64; 6]> =
    cite([0.03, 0.04, 0.11, 0.17, 0.24, 0.35], "et-absorption");
const ABS_RUBBER_TILE: Cited<[f64; 6]> =
    cite([0.02, 0.03, 0.03, 0.03, 0.03, 0.02], "et-absorption");
const ABS_WATER: Cited<[f64; 6]> =
    cite([0.008, 0.008, 0.013, 0.015, 0.020, 0.025], "et-absorption");
const ABS_SOIL: Cited<[f64; 6]> = cite([0.15, 0.25, 0.40, 0.55, 0.60, 0.60], "et-absorption");

/// A solid's look with no measured index of refraction.
const fn look(
    albedo: [f64; 3],
    albedo_src: &'static str,
    roughness: f64,
    texture: Option<&'static str>,
) -> Option<Look> {
    Some(Look {
        albedo: cite(albedo, albedo_src),
        roughness: cite(roughness, ESTIMATE),
        ior: None,
        texture,
        transmission: None,
        layers: None,
        optical_constants: None,
        subsurface: None,
    })
}

/// A metal's look backed by measured complex refractive indices (`n + i·k`)
/// in `simbiguity-colour::metals`.
const fn look_metal(
    albedo: [f64; 3],
    albedo_src: &'static str,
    roughness: f64,
    texture: Option<&'static str>,
    optical_constants: &'static str,
) -> Option<Look> {
    Some(Look {
        albedo: cite(albedo, albedo_src),
        roughness: cite(roughness, ESTIMATE),
        ior: None,
        texture,
        transmission: None,
        layers: None,
        optical_constants: Some(optical_constants),
        subsurface: None,
    })
}

/// A solid's look with layered-surface parameters (clearcoat, sheen, anisotropy).
const fn look_layered(
    albedo: [f64; 3],
    albedo_src: &'static str,
    roughness: f64,
    texture: Option<&'static str>,
    layers: &'static Layers,
) -> Option<Look> {
    Some(Look {
        albedo: cite(albedo, albedo_src),
        roughness: cite(roughness, ESTIMATE),
        ior: None,
        texture,
        transmission: None,
        layers: Some(layers),
        optical_constants: None,
        subsurface: None,
    })
}

/// A metal's look with both layered-surface parameters and measured optical constants.
const fn look_metal_layered(
    albedo: [f64; 3],
    albedo_src: &'static str,
    roughness: f64,
    texture: Option<&'static str>,
    layers: &'static Layers,
    optical_constants: &'static str,
) -> Option<Look> {
    Some(Look {
        albedo: cite(albedo, albedo_src),
        roughness: cite(roughness, ESTIMATE),
        ior: None,
        texture,
        transmission: None,
        layers: Some(layers),
        optical_constants: Some(optical_constants),
        subsurface: None,
    })
}

/// A solid's look with a measured index of refraction and optional texture recipe.
const fn look_ior_textured(
    albedo: [f64; 3],
    roughness: f64,
    ior: f64,
    texture: Option<&'static str>,
) -> Option<Look> {
    Some(Look {
        albedo: cite(albedo, ESTIMATE),
        roughness: cite(roughness, ESTIMATE),
        ior: Some(cite(ior, "refractiveindex")),
        texture,
        transmission: None,
        layers: None,
        optical_constants: None,
        subsurface: None,
    })
}

/// A solid's look with a measured index of refraction.
#[cfg(test)]
const fn look_ior(albedo: [f64; 3], roughness: f64, ior: f64) -> Option<Look> {
    look_ior_textured(albedo, roughness, ior, None)
}

/// A translucent dielectric's look with a measured index of refraction,
/// optional texture recipe, and measured subsurface scattering parameters.
const fn look_subsurface_textured(
    albedo: [f64; 3],
    roughness: f64,
    ior: f64,
    texture: Option<&'static str>,
    subsurface: &'static Subsurface,
) -> Option<Look> {
    Some(Look {
        albedo: cite(albedo, ESTIMATE),
        roughness: cite(roughness, ESTIMATE),
        ior: Some(cite(ior, "refractiveindex")),
        texture,
        transmission: None,
        layers: None,
        optical_constants: None,
        subsurface: Some(subsurface),
    })
}

/// A translucent dielectric's look with a measured index of refraction and
/// measured subsurface scattering parameters.
const fn look_subsurface(
    albedo: [f64; 3],
    roughness: f64,
    ior: f64,
    subsurface: &'static Subsurface,
) -> Option<Look> {
    look_subsurface_textured(albedo, roughness, ior, None, subsurface)
}

/// A see-through dielectric's look with measured index of refraction,
/// volumetric Beer–Lambert attenuation and optional Cauchy dispersion `B` (µm²).
#[allow(clippy::too_many_arguments)]
const fn look_transmissive(
    albedo: [f64; 3],
    roughness: f64,
    ior: f64,
    attenuation_color: [f64; 3],
    attenuation_src: &'static str,
    attenuation_distance: f64,
    dispersion: Option<f64>,
) -> Option<Look> {
    Some(Look {
        albedo: cite(albedo, ESTIMATE),
        roughness: cite(roughness, ESTIMATE),
        ior: Some(cite(ior, "refractiveindex")),
        texture: None,
        transmission: Some(Transmission {
            factor: cite(1.0, ESTIMATE),
            attenuation_color: cite(attenuation_color, attenuation_src),
            attenuation_distance: cite(attenuation_distance, attenuation_src),
            dispersion: match dispersion {
                Some(b) => Some(cite(b, "refractiveindex")),
                None => None,
            },
        }),
        layers: None,
        optical_constants: None,
        subsurface: None,
    })
}

/// Elastic constants, each with its own source: Young's modulus `e` (Pa),
/// Poisson's ratio `nu` and loss factor `eta`. Yield strength is `None`.
const fn elastic(
    e: f64,
    e_src: &'static str,
    nu: f64,
    nu_src: &'static str,
    eta: f64,
    eta_src: &'static str,
) -> Option<Elastic> {
    Some(Elastic {
        youngs_modulus: cite(e, e_src),
        poisson_ratio: cite(nu, nu_src),
        loss_factor: cite(eta, eta_src),
        yield_strength: None,
    })
}

/// Elastic constants for a ductile solid that yields plastically past
/// `yield_pa` (Pa).
#[allow(clippy::too_many_arguments)]
const fn elastic_plastic(
    e: f64,
    e_src: &'static str,
    nu: f64,
    nu_src: &'static str,
    eta: f64,
    eta_src: &'static str,
    yield_pa: f64,
    yield_src: &'static str,
) -> Option<Elastic> {
    Some(Elastic {
        youngs_modulus: cite(e, e_src),
        poisson_ratio: cite(nu, nu_src),
        loss_factor: cite(eta, eta_src),
        yield_strength: Some(cite(yield_pa, yield_src)),
    })
}

/// Porous water-transport constants, each with its source: open porosity `phi`,
/// capillary sorptivity `s` (`m / √s`), and saturated moisture content `theta_sat`.
const fn porous(
    phi: f64,
    phi_src: &'static str,
    s: f64,
    s_src: &'static str,
    theta_sat: f64,
    theta_src: &'static str,
) -> Option<Porous> {
    Some(Porous {
        porosity: cite(phi, phi_src),
        sorptivity: cite(s, s_src),
        saturated_moisture: cite(theta_sat, theta_src),
    })
}

/// Geomorphological erosion constants: stream-power erodibility `k` (`yr⁻¹` at
/// `m = 0.5, n = 1.0`) and critical talus angle of repose `talus_deg` (degrees,
/// stored in SI radians).
const fn geology(
    k: f64,
    k_src: &'static str,
    talus_deg: f64,
    talus_src: &'static str,
) -> Option<Geology> {
    Some(Geology {
        erodibility: cite(k, k_src),
        talus_angle: cite(talus_deg * (core::f64::consts::PI / 180.0), talus_src),
    })
}

/// The catalog. Ids are stable: programs and imported models name them.
pub const MATERIALS: &[Material] = &[
    Material {
        id: "paraffin-wax",
        name: "Paraffin wax",
        phase: Phase::Solid,
        metal: false,
        look: look_subsurface([0.90, 0.88, 0.82], 0.28, 1.45, &sss::CANDLE_WAX),
        mechanics: Mechanics {
            density: cite(900.0, "et-density"),
            friction: Some(cite(0.35, ESTIMATE)),
            friction_kinetic: Some(cite(0.25, ESTIMATE)),
            elastic: elastic(0.25e9, ESTIMATE, 0.40, ESTIMATE, 0.08, ESTIMATE),
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.25, "et-conductivity"),
            specific_heat: cite(2500.0, "et-specific-heat"),
            emissivity: Some(cite(0.92, ESTIMATE)),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_RUBBER_TILE),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "primed-canvas",
        name: "Primed canvas",
        phase: Phase::Solid,
        metal: false,
        look: look_layered(
            [0.88, 0.85, 0.80],
            ESTIMATE,
            0.85,
            Some("canvas"),
            &layers::LINEN,
        ),
        mechanics: Mechanics {
            density: cite(1500.0, ESTIMATE),
            friction: Some(cite(0.70, ESTIMATE)),
            friction_kinetic: Some(cite(0.55, ESTIMATE)),
            elastic: elastic(0.3e9, ESTIMATE, 0.30, ESTIMATE, 0.1, ESTIMATE),
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.1, ESTIMATE),
            specific_heat: cite(1300.0, ESTIMATE),
            emissivity: Some(cite(0.90, ESTIMATE)),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_LIGHT_FABRIC),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    // ── Woods ────────────────────────────────────────────────────────────
    Material {
        id: "oak",
        name: "Oak",
        phase: Phase::Solid,
        metal: false,
        look: look_layered(
            [0.42, 0.26, 0.13],
            ESTIMATE,
            0.55,
            Some("oak"),
            &layers::OAK,
        ),
        mechanics: Mechanics {
            density: cite(700.0, "et-density"),
            friction: Some(cite(0.62, "et-friction")),
            friction_kinetic: Some(cite(0.48, "et-friction")),
            elastic: elastic(
                12.3e9,
                "wood-handbook",
                0.37,
                "wood-handbook",
                0.01,
                "cremer-heckl",
            ),
            strength: Some(&strength::OAK),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.17, "incropera"),
            specific_heat: cite(2385.0, "incropera"),
            emissivity: Some(cite(0.90, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_WOOD_FLOOR),
            barrier_thickness: Some(cite(0.044, ESTIMATE)),
        },
        porous: porous(
            0.52,
            "wood-handbook",
            0.04e-3,
            "hall-hoff",
            0.45,
            "wood-handbook",
        ),
        geology: None,
    },
    Material {
        id: "pine",
        name: "Pine",
        phase: Phase::Solid,
        metal: false,
        look: look([0.60, 0.42, 0.22], ESTIMATE, 0.6, Some("pine")),
        mechanics: Mechanics {
            density: cite(500.0, "et-density"),
            friction: Some(cite(0.40, "et-friction")),
            friction_kinetic: Some(cite(0.30, ESTIMATE)),
            elastic: elastic(8.5e9, "wood-handbook", 0.33, ESTIMATE, 0.01, "cremer-heckl"),
            strength: Some(&strength::PINE),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.15, "incropera"),
            specific_heat: cite(2805.0, "incropera"),
            emissivity: Some(cite(0.90, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_WOOD_FLOOR),
            barrier_thickness: Some(cite(0.018, ESTIMATE)),
        },
        porous: porous(
            0.66,
            "wood-handbook",
            0.08e-3,
            "hall-hoff",
            0.58,
            "wood-handbook",
        ),
        geology: None,
    },
    Material {
        id: "walnut",
        name: "Walnut",
        phase: Phase::Solid,
        metal: false,
        look: look_layered(
            [0.16, 0.09, 0.05],
            ESTIMATE,
            0.5,
            Some("walnut"),
            &layers::WALNUT,
        ),
        mechanics: Mechanics {
            density: cite(640.0, "et-density"),
            friction: Some(cite(0.50, ESTIMATE)),
            friction_kinetic: Some(cite(0.375, ESTIMATE)),
            elastic: elastic(
                11.6e9,
                "wood-handbook",
                0.35,
                ESTIMATE,
                0.01,
                "cremer-heckl",
            ),
            strength: Some(&strength::WALNUT),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.15, ESTIMATE),
            specific_heat: cite(2385.0, ESTIMATE),
            emissivity: Some(cite(0.90, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_WOOD_FLOOR),
            barrier_thickness: Some(cite(0.044, ESTIMATE)),
        },
        porous: porous(0.56, "wood-handbook", 0.05e-3, ESTIMATE, 0.48, ESTIMATE),
        geology: None,
    },
    // ── Masonry and stone ────────────────────────────────────────────────
    Material {
        id: "brick",
        name: "Common brick",
        phase: Phase::Solid,
        metal: false,
        look: look([0.33, 0.12, 0.07], ESTIMATE, 0.85, None),
        mechanics: Mechanics {
            density: cite(1920.0, "incropera"),
            friction: Some(cite(0.60, "et-friction")),
            friction_kinetic: Some(cite(0.45, ESTIMATE)),
            elastic: elastic(16.0e9, "cremer-heckl", 0.2, ESTIMATE, 0.015, "cremer-heckl"),
            strength: Some(&strength::BRICK),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.72, "incropera"),
            specific_heat: cite(835.0, "incropera"),
            emissivity: Some(cite(0.93, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_BRICK),
            barrier_thickness: Some(cite(0.115, ESTIMATE)),
        },
        porous: porous(0.25, "hall-hoff", 0.20e-3, "hall-hoff", 0.22, "hall-hoff"),
        geology: None,
    },
    Material {
        id: "lime-plaster",
        name: "Lime plaster",
        phase: Phase::Solid,
        metal: false,
        look: look([0.75, 0.72, 0.65], ESTIMATE, 0.9, Some("plaster")),
        mechanics: Mechanics {
            density: cite(1600.0, "et-density"),
            friction: Some(cite(0.60, ESTIMATE)),
            friction_kinetic: Some(cite(0.45, ESTIMATE)),
            elastic: elastic(7.0e9, ESTIMATE, 0.2, ESTIMATE, 0.01, ESTIMATE),
            strength: Some(&strength::LIME_PLASTER),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.70, "et-conductivity"),
            specific_heat: cite(840.0, "incropera"),
            emissivity: Some(cite(0.91, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_PLASTER),
            barrier_thickness: Some(cite(0.02, ESTIMATE)),
        },
        porous: porous(0.32, "hall-hoff", 0.25e-3, "hall-hoff", 0.28, "hall-hoff"),
        geology: None,
    },
    Material {
        id: "concrete",
        name: "Concrete",
        phase: Phase::Solid,
        metal: false,
        look: look([0.40, 0.40, 0.38], ESTIMATE, 0.9, None),
        mechanics: Mechanics {
            density: cite(2300.0, "incropera"),
            friction: Some(cite(0.60, ESTIMATE)),
            friction_kinetic: Some(cite(0.45, ESTIMATE)),
            elastic: elastic(
                30.0e9,
                "et-youngs-modulus",
                0.2,
                "et-poisson",
                0.006,
                "cremer-heckl",
            ),
            strength: Some(&strength::CONCRETE),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(1.4, "incropera"),
            specific_heat: cite(880.0, "incropera"),
            emissivity: Some(cite(0.94, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_CONCRETE),
            barrier_thickness: Some(cite(0.15, ESTIMATE)),
        },
        porous: porous(0.14, "hall-hoff", 0.03e-3, "hall-hoff", 0.12, "hall-hoff"),
        geology: None,
    },
    Material {
        id: "marble",
        name: "Marble",
        phase: Phase::Solid,
        metal: false,
        look: look_subsurface_textured(
            [0.80, 0.78, 0.74],
            0.3,
            1.572,
            Some("marble"),
            &sss::MARBLE,
        ),
        mechanics: Mechanics {
            density: cite(2680.0, "incropera"),
            friction: Some(cite(0.50, ESTIMATE)),
            friction_kinetic: Some(cite(0.375, ESTIMATE)),
            elastic: elastic(
                50.0e9,
                "et-youngs-modulus",
                0.27,
                "et-poisson",
                0.003,
                ESTIMATE,
            ),
            strength: Some(&strength::MARBLE),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(2.8, "incropera"),
            specific_heat: cite(830.0, "incropera"),
            emissivity: Some(cite(0.89, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: geology(5.0e-6, "whipple-tucker", 38.0, "selby"),
    },
    Material {
        id: "granite",
        name: "Granite",
        phase: Phase::Solid,
        metal: false,
        look: look_ior_textured([0.35, 0.33, 0.31], 0.5, 1.544, Some("granite")),
        mechanics: Mechanics {
            density: cite(2630.0, "incropera"),
            friction: Some(cite(0.60, ESTIMATE)),
            friction_kinetic: Some(cite(0.45, ESTIMATE)),
            elastic: elastic(52.0e9, "et-youngs-modulus", 0.25, ESTIMATE, 0.003, ESTIMATE),
            strength: Some(&strength::GRANITE),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(2.79, "incropera"),
            specific_heat: cite(775.0, "incropera"),
            emissivity: Some(cite(0.45, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: geology(1.5e-6, "stock-montgomery", 40.0, "selby"),
    },
    Material {
        id: "slate",
        name: "Slate",
        phase: Phase::Solid,
        metal: false,
        look: look([0.10, 0.11, 0.12], ESTIMATE, 0.6, Some("slate")),
        mechanics: Mechanics {
            density: cite(2800.0, "et-density"),
            friction: Some(cite(0.60, ESTIMATE)),
            friction_kinetic: Some(cite(0.45, ESTIMATE)),
            elastic: elastic(60.0e9, ESTIMATE, 0.25, ESTIMATE, 0.004, ESTIMATE),
            strength: Some(&strength::SLATE),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(2.01, "et-conductivity"),
            specific_heat: cite(760.0, "et-specific-heat"),
            emissivity: Some(cite(0.70, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: geology(4.0e-6, "stock-montgomery", 38.0, "selby"),
    },
    Material {
        id: "sandstone",
        name: "Sandstone",
        phase: Phase::Solid,
        metal: false,
        look: look([0.56, 0.44, 0.30], ESTIMATE, 0.80, None),
        mechanics: Mechanics {
            density: cite(2320.0, "et-density"),
            friction: Some(cite(0.62, ESTIMATE)),
            friction_kinetic: Some(cite(0.46, ESTIMATE)),
            elastic: elastic(20.0e9, "et-youngs-modulus", 0.22, ESTIMATE, 0.008, ESTIMATE),
            strength: Some(&strength::SANDSTONE),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(2.3, "et-conductivity"),
            specific_heat: cite(920.0, "et-specific-heat"),
            emissivity: Some(cite(0.88, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_BRICK),
            barrier_thickness: None,
        },
        porous: porous(0.16, "hall-hoff", 0.12e-3, "hall-hoff", 0.14, "hall-hoff"),
        geology: geology(1.8e-5, "stock-montgomery", 35.0, "selby"),
    },
    Material {
        id: "limestone",
        name: "Limestone",
        phase: Phase::Solid,
        metal: false,
        look: look([0.64, 0.61, 0.54], ESTIMATE, 0.70, None),
        mechanics: Mechanics {
            density: cite(2550.0, "et-density"),
            friction: Some(cite(0.60, ESTIMATE)),
            friction_kinetic: Some(cite(0.45, ESTIMATE)),
            elastic: elastic(45.0e9, "et-youngs-modulus", 0.25, ESTIMATE, 0.005, ESTIMATE),
            strength: Some(&strength::LIMESTONE),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(1.3, "incropera"),
            specific_heat: cite(840.0, "incropera"),
            emissivity: Some(cite(0.90, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_CONCRETE),
            barrier_thickness: None,
        },
        porous: porous(0.12, "hall-hoff", 0.05e-3, "hall-hoff", 0.10, "hall-hoff"),
        geology: geology(6.0e-6, "whipple-tucker", 37.0, "selby"),
    },
    // ── Glass and ceramics ───────────────────────────────────────────────
    Material {
        id: "glass",
        name: "Window glass",
        phase: Phase::Solid,
        metal: false,
        look: look_transmissive(
            [0.90, 0.93, 0.91],
            0.02,
            1.52,
            [0.92, 0.98, 0.94],
            ESTIMATE,
            0.05,
            Some(0.0042),
        ),
        mechanics: Mechanics {
            density: cite(2500.0, "incropera"),
            friction: Some(cite(0.94, "serway")),
            friction_kinetic: Some(cite(0.40, "serway")),
            elastic: elastic(
                70.0e9,
                "et-youngs-modulus",
                0.22,
                "et-poisson",
                0.001,
                "cremer-heckl",
            ),
            strength: Some(&strength::GLASS),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(1.4, "incropera"),
            specific_heat: cite(750.0, "incropera"),
            emissivity: Some(cite(0.92, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_GLASS),
            barrier_thickness: Some(cite(0.004, ESTIMATE)),
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "frosted-glass",
        name: "Frosted glass",
        phase: Phase::Solid,
        metal: false,
        look: look_transmissive(
            [0.90, 0.93, 0.91],
            0.45,
            1.52,
            [0.92, 0.98, 0.94],
            ESTIMATE,
            0.05,
            Some(0.0042),
        ),
        mechanics: Mechanics {
            density: cite(2500.0, "incropera"),
            friction: Some(cite(0.94, "serway")),
            friction_kinetic: Some(cite(0.40, "serway")),
            elastic: elastic(
                70.0e9,
                "et-youngs-modulus",
                0.22,
                "et-poisson",
                0.001,
                "cremer-heckl",
            ),
            strength: Some(&strength::FROSTED_GLASS),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(1.4, "incropera"),
            specific_heat: cite(750.0, "incropera"),
            emissivity: Some(cite(0.92, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_GLASS),
            barrier_thickness: Some(cite(0.004, ESTIMATE)),
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "bottle-glass",
        name: "Green bottle glass",
        phase: Phase::Solid,
        metal: false,
        look: look_transmissive(
            [0.88, 0.94, 0.88],
            0.03,
            1.52,
            [0.18, 0.65, 0.16],
            ESTIMATE,
            0.05,
            Some(0.0042),
        ),
        mechanics: Mechanics {
            density: cite(2520.0, "et-density"),
            friction: Some(cite(0.94, "serway")),
            friction_kinetic: Some(cite(0.40, "serway")),
            elastic: elastic(
                70.0e9,
                "et-youngs-modulus",
                0.22,
                "et-poisson",
                0.001,
                "cremer-heckl",
            ),
            strength: Some(&strength::BOTTLE_GLASS),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(1.1, "et-conductivity"),
            specific_heat: cite(750.0, "incropera"),
            emissivity: Some(cite(0.92, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_GLASS),
            barrier_thickness: Some(cite(0.005, ESTIMATE)),
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "crystal",
        name: "Lead crystal glass",
        phase: Phase::Solid,
        metal: false,
        look: look_transmissive(
            [0.95, 0.95, 0.95],
            0.01,
            1.70,
            [0.99, 0.99, 0.99],
            ESTIMATE,
            0.10,
            Some(0.0145),
        ),
        mechanics: Mechanics {
            density: cite(3100.0, "et-density"),
            friction: Some(cite(0.90, ESTIMATE)),
            friction_kinetic: Some(cite(0.40, ESTIMATE)),
            elastic: elastic(62.0e9, ESTIMATE, 0.23, ESTIMATE, 0.0005, "cremer-heckl"),
            strength: Some(&strength::CRYSTAL),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.85, "et-conductivity"),
            specific_heat: cite(650.0, ESTIMATE),
            emissivity: Some(cite(0.92, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "bk7",
        name: "Schott N-BK7 crown glass",
        phase: Phase::Solid,
        metal: false,
        look: Some(Look {
            albedo: cite([0.95, 0.95, 0.95], ESTIMATE),
            roughness: cite(0.01, ESTIMATE),
            ior: Some(cite(1.5168, "schott")),
            texture: None,
            transmission: Some(Transmission {
                factor: cite(1.0, ESTIMATE),
                attenuation_color: cite([0.996, 0.998, 0.996], "schott"),
                attenuation_distance: cite(0.25, "schott"),
                dispersion: Some(cite(0.00422, "schott")),
            }),
            layers: None,
            optical_constants: None,
            subsurface: None,
        }),
        mechanics: Mechanics {
            density: cite(2510.0, "schott"),
            friction: Some(cite(0.90, ESTIMATE)),
            friction_kinetic: Some(cite(0.40, ESTIMATE)),
            elastic: elastic(82.0e9, "schott", 0.206, "schott", 0.0005, "cremer-heckl"),
            strength: Some(&strength::GLASS),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(1.114, "schott"),
            specific_heat: cite(858.0, "schott"),
            emissivity: Some(cite(0.92, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "sf11",
        name: "Schott N-SF11 dense flint glass",
        phase: Phase::Solid,
        metal: false,
        look: Some(Look {
            albedo: cite([0.95, 0.95, 0.95], ESTIMATE),
            roughness: cite(0.01, ESTIMATE),
            ior: Some(cite(1.78472, "schott")),
            texture: None,
            transmission: Some(Transmission {
                factor: cite(1.0, ESTIMATE),
                attenuation_color: cite([0.994, 0.996, 0.990], "schott"),
                attenuation_distance: cite(0.25, "schott"),
                dispersion: Some(cite(0.01600, "schott")),
            }),
            layers: None,
            optical_constants: None,
            subsurface: None,
        }),
        mechanics: Mechanics {
            density: cite(3220.0, "schott"),
            friction: Some(cite(0.90, ESTIMATE)),
            friction_kinetic: Some(cite(0.40, ESTIMATE)),
            elastic: elastic(66.0e9, "schott", 0.237, "schott", 0.0005, "cremer-heckl"),
            strength: Some(&strength::CRYSTAL),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.737, "schott"),
            specific_heat: cite(431.0, "schott"),
            emissivity: Some(cite(0.92, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "ice",
        name: "Ice",
        phase: Phase::Solid,
        metal: false,
        look: look_transmissive(
            [0.92, 0.94, 0.95],
            0.08,
            1.309,
            [0.78, 0.94, 0.98],
            ESTIMATE,
            0.50,
            Some(0.0028),
        ),
        mechanics: Mechanics {
            density: cite(917.0, "serway-density"),
            friction: Some(cite(0.10, "serway")),
            friction_kinetic: Some(cite(0.03, "serway")),
            elastic: elastic(9.3e9, ESTIMATE, 0.33, ESTIMATE, 0.01, ESTIMATE),
            strength: Some(&strength::ICE),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(2.22, "incropera"),
            specific_heat: cite(2040.0, "incropera"),
            emissivity: Some(cite(0.97, "et-emissivity")),
            latent_heat_fusion: Some(cite(334_000.0, "incropera")),
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "diamond",
        name: "Diamond",
        phase: Phase::Solid,
        metal: false,
        look: look_transmissive(
            [0.95, 0.95, 0.95],
            0.01,
            2.417,
            [0.995, 0.995, 0.995],
            ESTIMATE,
            0.10,
            Some(0.0142),
        ),
        mechanics: Mechanics {
            density: cite(3515.0, "et-density"),
            friction: Some(cite(0.10, ESTIMATE)),
            friction_kinetic: Some(cite(0.05, ESTIMATE)),
            elastic: elastic(
                1050.0e9,
                "et-youngs-modulus",
                0.20,
                ESTIMATE,
                0.0001,
                ESTIMATE,
            ),
            strength: Some(&strength::DIAMOND),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(2200.0, "incropera"),
            specific_heat: cite(509.0, "incropera"),
            emissivity: Some(cite(0.05, ESTIMATE)),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "porcelain",
        name: "Glazed porcelain",
        phase: Phase::Solid,
        metal: false,
        look: look_subsurface([0.85, 0.85, 0.83], 0.1, 1.50, &sss::PORCELAIN),
        mechanics: Mechanics {
            density: cite(2400.0, "et-density"),
            friction: Some(cite(0.50, ESTIMATE)),
            friction_kinetic: Some(cite(0.375, ESTIMATE)),
            elastic: elastic(70.0e9, ESTIMATE, 0.22, ESTIMATE, 0.001, ESTIMATE),
            strength: Some(&strength::PORCELAIN),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(1.5, "et-conductivity"),
            specific_heat: cite(1085.0, "et-specific-heat"),
            emissivity: Some(cite(0.92, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    // ── Metals ───────────────────────────────────────────────────────────
    Material {
        id: "brass",
        name: "Brass",
        phase: Phase::Solid,
        metal: true,
        look: look_metal(
            [0.910, 0.778, 0.423],
            "physicallybased",
            0.25,
            Some("brass"),
            "brass",
        ),
        mechanics: Mechanics {
            density: cite(8500.0, "et-density"),
            friction: Some(cite(0.50, ESTIMATE)),
            friction_kinetic: Some(cite(0.375, ESTIMATE)),
            elastic: elastic_plastic(
                110.0e9,
                "et-youngs-modulus",
                0.34,
                "et-poisson",
                0.001,
                "cremer-heckl",
                200.0e6,
                "et-youngs-modulus",
            ),
            strength: Some(&strength::BRASS),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(109.0, "et-conductivity"),
            specific_heat: cite(380.0, "et-specific-heat"),
            emissivity: Some(cite(0.03, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "copper",
        name: "Copper",
        phase: Phase::Solid,
        metal: true,
        look: look_metal(
            [0.926, 0.721, 0.504],
            "physicallybased",
            0.3,
            None,
            "copper",
        ),
        mechanics: Mechanics {
            density: cite(8933.0, "incropera"),
            friction: Some(cite(0.50, ESTIMATE)),
            friction_kinetic: Some(cite(0.375, ESTIMATE)),
            elastic: elastic_plastic(
                117.0e9,
                "et-youngs-modulus",
                0.34,
                "et-poisson",
                0.002,
                "cremer-heckl",
                70.0e6,
                "et-youngs-modulus",
            ),
            strength: Some(&strength::COPPER),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(401.0, "incropera"),
            specific_heat: cite(385.0, "incropera"),
            emissivity: Some(cite(0.03, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "cast-iron",
        name: "Cast iron",
        phase: Phase::Solid,
        metal: true,
        look: look_metal([0.531, 0.512, 0.496], "physicallybased", 0.6, None, "iron"),
        mechanics: Mechanics {
            density: cite(7200.0, "et-density"),
            friction: Some(cite(0.60, ESTIMATE)),
            friction_kinetic: Some(cite(0.45, ESTIMATE)),
            elastic: elastic(
                100.0e9,
                "et-youngs-modulus",
                0.26,
                "et-poisson",
                0.005,
                ESTIMATE,
            ),
            strength: Some(&strength::CAST_IRON),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(52.0, "et-conductivity"),
            specific_heat: cite(460.0, "et-specific-heat"),
            emissivity: Some(cite(0.64, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "steel",
        name: "Carbon steel",
        phase: Phase::Solid,
        metal: true,
        look: look_metal_layered(
            [0.56, 0.57, 0.58],
            ESTIMATE,
            0.35,
            None,
            &layers::STEEL,
            "iron",
        ),
        mechanics: Mechanics {
            density: cite(7854.0, "incropera"),
            friction: Some(cite(0.50, ESTIMATE)),
            friction_kinetic: Some(cite(0.375, ESTIMATE)),
            elastic: elastic_plastic(
                200.0e9,
                "et-youngs-modulus",
                0.30,
                "et-poisson",
                0.0002,
                "cremer-heckl",
                250.0e6,
                "et-youngs-modulus",
            ),
            strength: Some(&strength::STEEL),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(60.5, "incropera"),
            specific_heat: cite(434.0, "incropera"),
            emissivity: Some(cite(0.07, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: Some(cite(0.0015, ESTIMATE)),
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "brushed-steel",
        name: "Brushed steel",
        phase: Phase::Solid,
        metal: true,
        look: look_metal_layered(
            [0.64, 0.65, 0.67],
            "physicallybased",
            0.36,
            Some("brushed-steel"),
            &layers::BRUSHED_STEEL,
            "iron",
        ),
        mechanics: Mechanics {
            density: cite(7854.0, "incropera"),
            friction: Some(cite(0.50, ESTIMATE)),
            friction_kinetic: Some(cite(0.375, ESTIMATE)),
            elastic: elastic(
                200.0e9,
                "et-youngs-modulus",
                0.30,
                "et-poisson",
                0.0002,
                "cremer-heckl",
            ),
            strength: Some(&strength::STEEL),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(60.5, "incropera"),
            specific_heat: cite(434.0, "incropera"),
            emissivity: Some(cite(0.15, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: Some(cite(0.0015, ESTIMATE)),
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "silver",
        name: "Silver",
        phase: Phase::Solid,
        metal: true,
        look: look_metal(
            [0.962, 0.949, 0.922],
            "physicallybased",
            0.15,
            None,
            "silver",
        ),
        mechanics: Mechanics {
            density: cite(10500.0, "incropera"),
            friction: Some(cite(0.50, ESTIMATE)),
            friction_kinetic: Some(cite(0.375, ESTIMATE)),
            elastic: elastic_plastic(
                83.0e9,
                "et-youngs-modulus",
                0.37,
                "et-poisson",
                0.001,
                ESTIMATE,
                55.0e6,
                "et-youngs-modulus",
            ),
            strength: Some(&strength::SILVER),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(429.0, "incropera"),
            specific_heat: cite(235.0, "incropera"),
            emissivity: Some(cite(0.02, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "aluminium",
        name: "Aluminium",
        phase: Phase::Solid,
        metal: true,
        look: look_metal(
            [0.912, 0.914, 0.920],
            "physicallybased",
            0.25,
            None,
            "aluminium",
        ),
        mechanics: Mechanics {
            density: cite(2702.0, "incropera"),
            friction: Some(cite(0.61, "et-friction")),
            friction_kinetic: Some(cite(0.47, "et-friction")),
            elastic: elastic_plastic(
                69.0e9,
                "et-youngs-modulus",
                0.33,
                "et-poisson",
                0.0001,
                "cremer-heckl",
                95.0e6,
                "et-youngs-modulus",
            ),
            strength: Some(&strength::ALUMINIUM),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(237.0, "incropera"),
            specific_heat: cite(903.0, "incropera"),
            emissivity: Some(cite(0.09, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "lead",
        name: "Lead",
        phase: Phase::Solid,
        metal: true,
        look: look([0.632, 0.626, 0.641], "physicallybased", 0.45, None),
        mechanics: Mechanics {
            density: cite(11340.0, "incropera"),
            friction: Some(cite(0.43, ESTIMATE)),
            friction_kinetic: Some(cite(0.32, ESTIMATE)),
            elastic: elastic_plastic(
                16.0e9,
                "et-youngs-modulus",
                0.44,
                "et-poisson",
                0.015,
                "cremer-heckl",
                12.0e6,
                "et-youngs-modulus",
            ),
            strength: Some(&strength::LEAD),
            granular: None,
        },
        heat: Heat {
            conductivity: cite(35.3, "incropera"),
            specific_heat: cite(129.0, "incropera"),
            emissivity: Some(cite(0.28, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "gold",
        name: "Gold",
        phase: Phase::Solid,
        metal: true,
        look: look_metal([1.000, 0.734, 0.353], "johnson-christy", 0.15, None, "gold"),
        mechanics: Mechanics {
            density: cite(19300.0, "incropera"),
            friction: Some(cite(0.50, ESTIMATE)),
            friction_kinetic: Some(cite(0.375, ESTIMATE)),
            elastic: elastic_plastic(
                79.0e9,
                "et-youngs-modulus",
                0.42,
                "et-poisson",
                0.001,
                ESTIMATE,
                205.0e6,
                "et-youngs-modulus",
            ),
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(317.0, "incropera"),
            specific_heat: cite(129.0, "incropera"),
            emissivity: Some(cite(0.02, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "chromium",
        name: "Chromium",
        phase: Phase::Solid,
        metal: true,
        look: look_metal(
            [0.550, 0.556, 0.554],
            "physicallybased",
            0.10,
            None,
            "chromium",
        ),
        mechanics: Mechanics {
            density: cite(7160.0, "incropera"),
            friction: Some(cite(0.41, "et-friction")),
            friction_kinetic: Some(cite(0.31, ESTIMATE)),
            elastic: elastic(
                279.0e9,
                "et-youngs-modulus",
                0.21,
                "et-poisson",
                0.0005,
                ESTIMATE,
            ),
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(93.7, "incropera"),
            specific_heat: cite(449.0, "incropera"),
            emissivity: Some(cite(0.08, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    // ── Fibres, leather, paper and rubber ────────────────────────────────
    Material {
        id: "wool-carpet",
        name: "Wool carpet",
        phase: Phase::Solid,
        metal: false,
        look: look_layered(
            [0.30, 0.10, 0.08],
            ESTIMATE,
            1.0,
            Some("wool"),
            &layers::WOOL_CARPET,
        ),
        mechanics: Mechanics {
            density: cite(1310.0, "et-density"),
            friction: Some(cite(0.60, ESTIMATE)),
            friction_kinetic: Some(cite(0.45, ESTIMATE)),
            // The pile as a whole, not the fibre: it gives like a mattress.
            elastic: elastic(2.0e5, ESTIMATE, 0.2, ESTIMATE, 0.3, ESTIMATE),
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.06, "et-conductivity"),
            specific_heat: cite(1360.0, "et-specific-heat"),
            emissivity: Some(cite(0.95, ESTIMATE)),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_CARPET),
            barrier_thickness: None,
        },
        porous: porous(0.75, "pan-gibson", 0.15e-3, ESTIMATE, 0.65, ESTIMATE),
        geology: None,
    },
    Material {
        id: "cotton",
        name: "Cotton",
        phase: Phase::Solid,
        metal: false,
        look: look_layered([0.80, 0.80, 0.78], ESTIMATE, 0.95, None, &layers::COTTON),
        mechanics: Mechanics {
            density: cite(1540.0, "et-density"),
            friction: Some(cite(0.50, ESTIMATE)),
            friction_kinetic: Some(cite(0.375, ESTIMATE)),
            elastic: None,
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.04, "et-conductivity"),
            specific_heat: cite(1340.0, "et-specific-heat"),
            emissivity: Some(cite(0.77, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_LIGHT_FABRIC),
            barrier_thickness: None,
        },
        porous: porous(
            0.70,
            "pan-gibson",
            0.45e-3,
            "pan-gibson",
            0.65,
            "pan-gibson",
        ),
        geology: None,
    },
    Material {
        id: "linen",
        name: "Linen",
        phase: Phase::Solid,
        metal: false,
        look: look_layered(
            [0.72, 0.68, 0.58],
            ESTIMATE,
            0.9,
            Some("linen"),
            &layers::LINEN,
        ),
        mechanics: Mechanics {
            density: cite(1500.0, "et-density"),
            friction: Some(cite(0.50, ESTIMATE)),
            friction_kinetic: Some(cite(0.375, ESTIMATE)),
            elastic: None,
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.09, ESTIMATE),
            specific_heat: cite(1300.0, ESTIMATE),
            emissivity: Some(cite(0.88, ESTIMATE)),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_LIGHT_FABRIC),
            barrier_thickness: None,
        },
        porous: porous(
            0.65,
            "pan-gibson",
            0.40e-3,
            "pan-gibson",
            0.60,
            "pan-gibson",
        ),
        geology: None,
    },
    Material {
        id: "velvet",
        name: "Velvet",
        phase: Phase::Solid,
        metal: false,
        look: look_layered([0.22, 0.03, 0.05], ESTIMATE, 0.90, None, &layers::VELVET),
        mechanics: Mechanics {
            density: cite(1350.0, ESTIMATE),
            friction: Some(cite(0.60, ESTIMATE)),
            friction_kinetic: Some(cite(0.45, ESTIMATE)),
            elastic: None,
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.05, ESTIMATE),
            specific_heat: cite(1350.0, ESTIMATE),
            emissivity: Some(cite(0.92, ESTIMATE)),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_LIGHT_FABRIC),
            barrier_thickness: None,
        },
        porous: porous(
            0.75,
            "pan-gibson",
            0.35e-3,
            "pan-gibson",
            0.65,
            "pan-gibson",
        ),
        geology: None,
    },
    Material {
        id: "satin",
        name: "Satin",
        phase: Phase::Solid,
        metal: false,
        look: look_layered([0.16, 0.24, 0.48], ESTIMATE, 0.42, None, &layers::SATIN),
        mechanics: Mechanics {
            density: cite(1340.0, ESTIMATE),
            friction: Some(cite(0.30, ESTIMATE)),
            friction_kinetic: Some(cite(0.225, ESTIMATE)),
            elastic: None,
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.05, ESTIMATE),
            specific_heat: cite(1380.0, ESTIMATE),
            emissivity: Some(cite(0.85, ESTIMATE)),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_LIGHT_FABRIC),
            barrier_thickness: None,
        },
        porous: porous(
            0.55,
            "pan-gibson",
            0.25e-3,
            "pan-gibson",
            0.48,
            "pan-gibson",
        ),
        geology: None,
    },
    Material {
        id: "leather",
        name: "Leather",
        phase: Phase::Solid,
        metal: false,
        look: look_layered(
            [0.20, 0.09, 0.04],
            ESTIMATE,
            0.6,
            Some("leather"),
            &layers::LEATHER,
        ),
        mechanics: Mechanics {
            density: cite(860.0, "et-density"),
            friction: Some(cite(0.60, ESTIMATE)),
            friction_kinetic: Some(cite(0.45, ESTIMATE)),
            elastic: elastic(1.0e8, ESTIMATE, 0.4, ESTIMATE, 0.1, ESTIMATE),
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.14, "et-conductivity"),
            specific_heat: cite(1500.0, "et-specific-heat"),
            emissivity: Some(cite(0.95, ESTIMATE)),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: None,
            barrier_thickness: None,
        },
        porous: porous(0.40, ESTIMATE, 0.05e-3, ESTIMATE, 0.35, ESTIMATE),
        geology: None,
    },
    Material {
        id: "paper",
        name: "Paper",
        phase: Phase::Solid,
        metal: false,
        look: look([0.85, 0.85, 0.82], ESTIMATE, 0.85, None),
        mechanics: Mechanics {
            density: cite(930.0, "incropera"),
            friction: Some(cite(0.40, ESTIMATE)),
            friction_kinetic: Some(cite(0.30, ESTIMATE)),
            elastic: elastic(4.0e9, ESTIMATE, 0.3, ESTIMATE, 0.03, ESTIMATE),
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.18, "incropera"),
            specific_heat: cite(1340.0, "incropera"),
            emissivity: Some(cite(0.93, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: None,
            barrier_thickness: None,
        },
        porous: porous(
            0.55,
            "alava-niskanen",
            0.35e-3,
            "alava-niskanen",
            0.50,
            "alava-niskanen",
        ),
        geology: None,
    },
    Material {
        id: "rubber",
        name: "Soft rubber",
        phase: Phase::Solid,
        metal: false,
        look: look([0.05, 0.05, 0.05], ESTIMATE, 0.9, None),
        mechanics: Mechanics {
            density: cite(1100.0, "incropera"),
            friction: Some(cite(0.90, ESTIMATE)),
            friction_kinetic: Some(cite(0.675, ESTIMATE)),
            elastic: elastic(
                0.05e9,
                "et-youngs-modulus",
                0.49,
                "et-poisson",
                0.1,
                "cremer-heckl",
            ),
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.13, "incropera"),
            specific_heat: cite(2010.0, "incropera"),
            emissivity: Some(cite(0.94, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_RUBBER_TILE),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "lacquer",
        name: "Lacquer",
        phase: Phase::Solid,
        metal: false,
        look: look_layered([0.06, 0.04, 0.04], ESTIMATE, 0.35, None, &layers::LACQUER),
        mechanics: Mechanics {
            density: cite(1200.0, ESTIMATE),
            friction: Some(cite(0.35, ESTIMATE)),
            friction_kinetic: Some(cite(0.26, ESTIMATE)),
            elastic: elastic(3.5e9, ESTIMATE, 0.35, ESTIMATE, 0.02, ESTIMATE),
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.20, ESTIMATE),
            specific_heat: cite(1400.0, ESTIMATE),
            emissivity: Some(cite(0.88, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    // ── Ground, water and air ────────────────────────────────────────────
    Material {
        id: "soil",
        name: "Garden soil",
        phase: Phase::Solid,
        metal: false,
        look: look([0.13, 0.09, 0.06], ESTIMATE, 1.0, None),
        mechanics: Mechanics {
            density: cite(2050.0, "incropera"),
            friction: Some(cite(0.60, ESTIMATE)),
            friction_kinetic: Some(cite(0.45, ESTIMATE)),
            elastic: elastic(50.0e6, ESTIMATE, 0.3, ESTIMATE, 0.1, ESTIMATE),
            strength: None,
            granular: Some(&granular::SOIL),
        },
        heat: Heat {
            conductivity: cite(0.52, "incropera"),
            specific_heat: cite(1840.0, "incropera"),
            emissivity: Some(cite(0.94, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_SOIL),
            barrier_thickness: None,
        },
        porous: porous(0.45, "hall-hoff", 0.30e-3, "hall-hoff", 0.40, "hall-hoff"),
        geology: geology(1.2e-4, "whipple-tucker", 34.0, "selby"),
    },
    Material {
        id: "dry-sand",
        name: "Dry sand",
        phase: Phase::Solid,
        metal: false,
        look: look([0.72, 0.59, 0.40], ESTIMATE, 0.95, None),
        mechanics: Mechanics {
            density: cite(2650.0, "et-density"),
            friction: Some(cite(0.67, "nedderman")),
            friction_kinetic: Some(cite(0.55, ESTIMATE)),
            elastic: elastic(40.0e6, ESTIMATE, 0.30, ESTIMATE, 0.12, ESTIMATE),
            strength: None,
            granular: Some(&granular::DRY_SAND),
        },
        heat: Heat {
            conductivity: cite(0.27, "incropera"),
            specific_heat: cite(800.0, "incropera"),
            emissivity: Some(cite(0.90, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_SOIL),
            barrier_thickness: None,
        },
        porous: porous(0.42, "hall-hoff", 0.40e-3, "hall-hoff", 0.38, "hall-hoff"),
        geology: None,
    },
    Material {
        id: "wet-sand",
        name: "Wet sand",
        phase: Phase::Solid,
        metal: false,
        look: look([0.42, 0.33, 0.21], ESTIMATE, 0.62, None),
        mechanics: Mechanics {
            density: cite(2650.0, "et-density"),
            friction: Some(cite(0.90, "et-repose")),
            friction_kinetic: Some(cite(0.72, ESTIMATE)),
            elastic: elastic(55.0e6, ESTIMATE, 0.32, ESTIMATE, 0.14, ESTIMATE),
            strength: None,
            granular: Some(&granular::WET_SAND),
        },
        heat: Heat {
            conductivity: cite(1.13, "incropera"),
            specific_heat: cite(1480.0, "incropera"),
            emissivity: Some(cite(0.94, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_SOIL),
            barrier_thickness: None,
        },
        porous: porous(0.42, "hall-hoff", 0.40e-3, "hall-hoff", 0.38, "hall-hoff"),
        geology: None,
    },
    Material {
        id: "gravel",
        name: "Crushed gravel",
        phase: Phase::Solid,
        metal: false,
        look: look([0.42, 0.41, 0.39], ESTIMATE, 0.92, None),
        mechanics: Mechanics {
            density: cite(2650.0, "et-density"),
            friction: Some(cite(0.84, "et-repose")),
            friction_kinetic: Some(cite(0.68, ESTIMATE)),
            elastic: elastic(120.0e6, ESTIMATE, 0.28, ESTIMATE, 0.10, ESTIMATE),
            strength: None,
            granular: Some(&granular::GRAVEL),
        },
        heat: Heat {
            conductivity: cite(0.70, "et-conductivity"),
            specific_heat: cite(840.0, "et-specific-heat"),
            emissivity: Some(cite(0.90, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_SOIL),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "sugar",
        name: "Granulated sugar",
        phase: Phase::Solid,
        metal: false,
        look: look([0.92, 0.90, 0.86], ESTIMATE, 0.55, None),
        mechanics: Mechanics {
            density: cite(1590.0, "et-density"),
            friction: Some(cite(0.62, "et-repose")),
            friction_kinetic: Some(cite(0.50, ESTIMATE)),
            elastic: elastic(30.0e6, ESTIMATE, 0.30, ESTIMATE, 0.10, ESTIMATE),
            strength: None,
            granular: Some(&granular::SUGAR),
        },
        heat: Heat {
            conductivity: cite(0.20, ESTIMATE),
            specific_heat: cite(1250.0, "et-specific-heat"),
            emissivity: Some(cite(0.88, ESTIMATE)),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_SOIL),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "water",
        name: "Water",
        phase: Phase::Liquid,
        metal: false,
        look: Some(Look {
            albedo: cite([0.02, 0.03, 0.03], ESTIMATE),
            roughness: cite(0.05, ESTIMATE),
            ior: Some(cite(1.333, "refractiveindex")),
            texture: None,
            transmission: Some(Transmission {
                factor: cite(1.0, ESTIMATE),
                attenuation_color: cite([0.65, 0.93, 0.96], "pope-fry"),
                attenuation_distance: cite(1.0, "pope-fry"),
                dispersion: Some(cite(0.0031, "refractiveindex")),
            }),
            layers: None,
            optical_constants: None,
            subsurface: None,
        }),
        mechanics: Mechanics {
            // The textbook round value: a litre of water is a kilogram.
            // Measured, it is 999.97 at 4 °C and 998.2 at 20 °C.
            density: cite(1000.0, "serway-density"),
            friction: None,
            friction_kinetic: None,
            elastic: None,
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.598, "et-water"),
            specific_heat: cite(4182.0, "et-water"),
            emissivity: Some(cite(0.96, "et-emissivity")),
            latent_heat_fusion: Some(cite(334_000.0, "incropera")),
        },
        sound: Sound {
            absorption: Some(ABS_WATER),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "fresh-snow",
        name: "Fresh snow",
        phase: Phase::Solid,
        metal: false,
        look: Some(Look {
            albedo: cite([0.85, 0.87, 0.90], "warren-wiscombe"),
            roughness: cite(0.85, ESTIMATE),
            ior: Some(cite(1.309, "refractiveindex")),
            texture: None,
            transmission: None,
            layers: None,
            optical_constants: None,
            subsurface: None,
        }),
        mechanics: Mechanics {
            density: cite(100.0, "hedstrom-pomeroy"),
            friction: Some(cite(0.15, ESTIMATE)),
            friction_kinetic: Some(cite(0.08, ESTIMATE)),
            elastic: elastic(1.0e6, ESTIMATE, 0.25, ESTIMATE, 0.15, ESTIMATE),
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.06, "sturm-1997"),
            specific_heat: cite(2040.0, "incropera"),
            emissivity: Some(cite(0.98, "warren-wiscombe")),
            latent_heat_fusion: Some(cite(334_000.0, "incropera")),
        },
        sound: Sound {
            absorption: Some(cite([0.15, 0.35, 0.60, 0.75, 0.85, 0.90], ESTIMATE)),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "old-snow",
        name: "Old snow",
        phase: Phase::Solid,
        metal: false,
        look: Some(Look {
            albedo: cite([0.52, 0.55, 0.60], "warren-wiscombe"),
            roughness: cite(0.72, ESTIMATE),
            ior: Some(cite(1.309, "refractiveindex")),
            texture: None,
            transmission: None,
            layers: None,
            optical_constants: None,
            subsurface: None,
        }),
        mechanics: Mechanics {
            density: cite(400.0, "usace-1956"),
            friction: Some(cite(0.12, ESTIMATE)),
            friction_kinetic: Some(cite(0.05, ESTIMATE)),
            elastic: elastic(1.0e8, ESTIMATE, 0.28, ESTIMATE, 0.08, ESTIMATE),
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.35, "sturm-1997"),
            specific_heat: cite(2040.0, "incropera"),
            emissivity: Some(cite(0.97, "warren-wiscombe")),
            latent_heat_fusion: Some(cite(334_000.0, "incropera")),
        },
        sound: Sound {
            absorption: Some(cite([0.08, 0.15, 0.30, 0.45, 0.55, 0.60], ESTIMATE)),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    // ── Translucent organic & subsurface-scattering materials ────────────
    Material {
        id: "candle-wax",
        name: "Candle wax",
        phase: Phase::Solid,
        metal: false,
        look: look_subsurface([0.86, 0.74, 0.54], 0.32, 1.44, &sss::CANDLE_WAX),
        mechanics: Mechanics {
            density: cite(900.0, "et-density"),
            friction: Some(cite(0.35, ESTIMATE)),
            friction_kinetic: Some(cite(0.25, ESTIMATE)),
            elastic: elastic(0.25e9, ESTIMATE, 0.40, ESTIMATE, 0.08, ESTIMATE),
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.25, "et-conductivity"),
            specific_heat: cite(2500.0, "et-specific-heat"),
            emissivity: Some(cite(0.92, ESTIMATE)),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_RUBBER_TILE),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "skin",
        name: "Human skin",
        phase: Phase::Solid,
        metal: false,
        look: look_subsurface([0.74, 0.49, 0.38], 0.38, 1.40, &sss::SKIN),
        mechanics: Mechanics {
            density: cite(1100.0, ESTIMATE),
            friction: Some(cite(0.60, ESTIMATE)),
            friction_kinetic: Some(cite(0.45, ESTIMATE)),
            elastic: elastic(0.02e9, ESTIMATE, 0.48, ESTIMATE, 0.15, ESTIMATE),
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.37, "incropera"),
            specific_heat: cite(3390.0, "incropera"),
            emissivity: Some(cite(0.98, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_RUBBER_TILE),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "milk",
        name: "Whole milk",
        phase: Phase::Liquid,
        metal: false,
        look: look_subsurface([0.94, 0.91, 0.84], 0.06, 1.35, &sss::MILK),
        mechanics: Mechanics {
            density: cite(1030.0, "et-density"),
            friction: None,
            friction_kinetic: None,
            elastic: None,
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.55, "et-water"),
            specific_heat: cite(3930.0, "et-water"),
            emissivity: Some(cite(0.96, "et-emissivity")),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_WATER),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "jade",
        name: "Jade",
        phase: Phase::Solid,
        metal: false,
        look: look_subsurface([0.36, 0.64, 0.40], 0.16, 1.61, &sss::JADE),
        mechanics: Mechanics {
            density: cite(3000.0, "et-density"),
            friction: Some(cite(0.45, ESTIMATE)),
            friction_kinetic: Some(cite(0.35, ESTIMATE)),
            elastic: elastic(120.0e9, ESTIMATE, 0.24, ESTIMATE, 0.002, ESTIMATE),
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(3.0, ESTIMATE),
            specific_heat: cite(820.0, ESTIMATE),
            emissivity: Some(cite(0.88, ESTIMATE)),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_HARD_SMOOTH),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "soap",
        name: "Translucent soap",
        phase: Phase::Solid,
        metal: false,
        look: look_subsurface([0.88, 0.84, 0.76], 0.26, 1.45, &sss::SOAP),
        mechanics: Mechanics {
            density: cite(1050.0, ESTIMATE),
            friction: Some(cite(0.25, ESTIMATE)),
            friction_kinetic: Some(cite(0.18, ESTIMATE)),
            elastic: elastic(0.15e9, ESTIMATE, 0.42, ESTIMATE, 0.10, ESTIMATE),
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.22, ESTIMATE),
            specific_heat: cite(1900.0, ESTIMATE),
            emissivity: Some(cite(0.92, ESTIMATE)),
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: Some(ABS_RUBBER_TILE),
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
    Material {
        id: "air",
        name: "Air",
        phase: Phase::Gas,
        metal: false,
        look: None,
        mechanics: Mechanics {
            density: cite(1.204, "et-air"),
            friction: None,
            friction_kinetic: None,
            elastic: None,
            strength: None,
            granular: None,
        },
        heat: Heat {
            conductivity: cite(0.0257, "et-air"),
            specific_heat: cite(1005.0, "et-air"),
            emissivity: None,
            latent_heat_fusion: None,
        },
        sound: Sound {
            absorption: None,
            barrier_thickness: None,
        },
        porous: None,
        geology: None,
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    /// The point of the catalog: no property without a citation. Every
    /// number on every material names a source that exists, with a title
    /// and a link or ISBN a reader can follow.
    #[test]
    fn every_number_has_a_source() {
        let mut missing = Vec::new();
        let mut cited = 0;
        for m in all() {
            m.for_each_citation(|prop, key| {
                cited += 1;
                match source(key) {
                    Some(s) if !s.title.is_empty() && !s.locator.is_empty() => {}
                    _ => missing.push((m.id, prop, key)),
                }
            });
        }
        assert_eq!(missing, Vec::new());
        assert!(cited > 150, "{cited}");
    }

    /// Ids are what programs and imported Blender models refer to, so they
    /// must be unique, lowercase words joined by `-`, and pinned: renaming
    /// one would silently break every scene that names it.
    #[test]
    fn ids_are_unique_and_stable() {
        let ids: Vec<&str> = all().iter().map(|m| m.id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        let duplicates = ids.len() - sorted.len();
        assert_eq!(duplicates, 0, "duplicate ids");
        for id in &ids {
            assert!(
                id.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "{id}"
            );
        }
        assert_eq!(
            ids,
            [
                "paraffin-wax",
                "primed-canvas",
                "oak",
                "pine",
                "walnut",
                "brick",
                "lime-plaster",
                "concrete",
                "marble",
                "granite",
                "slate",
                "sandstone",
                "limestone",
                "glass",
                "frosted-glass",
                "bottle-glass",
                "crystal",
                "bk7",
                "sf11",
                "ice",
                "diamond",
                "porcelain",
                "brass",
                "copper",
                "cast-iron",
                "steel",
                "brushed-steel",
                "silver",
                "aluminium",
                "lead",
                "gold",
                "chromium",
                "wool-carpet",
                "cotton",
                "linen",
                "velvet",
                "satin",
                "leather",
                "paper",
                "rubber",
                "lacquer",
                "soil",
                "dry-sand",
                "wet-sand",
                "gravel",
                "sugar",
                "water",
                "fresh-snow",
                "old-snow",
                "candle-wax",
                "skin",
                "milk",
                "jade",
                "soap",
                "air",
            ]
        );
    }

    /// No real surface reflects more than about 95% or less than about 2%
    /// of the light that falls on it diffusely, so every non-metal base
    /// colour must sit in that range. (A metal's colour is its mirror
    /// reflection, so silver may go higher.)
    #[test]
    fn albedos_are_physically_plausible() {
        for m in all().iter().filter(|m| !m.metal) {
            if let Some(look) = m.look {
                for c in look.albedo.value {
                    assert!((0.02..=0.95).contains(&c), "{} albedo {c}", m.id);
                }
            }
        }
    }

    /// Every bounded property is inside its physical range: roughness,
    /// emissivity and absorption are fractions 0..=1, and density,
    /// conductivity and specific heat are positive.
    #[test]
    fn every_value_is_in_its_physical_range() {
        let fraction = |x: f64| (0.0..=1.0).contains(&x);
        for m in all() {
            if let Some(look) = m.look {
                assert!(fraction(look.roughness.value), "{}", m.id);
                if let Some(n) = look.ior {
                    assert!(n.value >= 1.0, "{}", m.id);
                }
            }
            assert!(m.mechanics.density.value > 0.0, "{}", m.id);
            assert!(m.heat.conductivity.value > 0.0, "{}", m.id);
            assert!(m.heat.specific_heat.value > 0.0, "{}", m.id);
            if let Some(e) = m.heat.emissivity {
                assert!(fraction(e.value), "{}", m.id);
            }
            if let Some(a) = m.sound.absorption {
                assert!(a.value.iter().all(|&x| fraction(x)), "{}", m.id);
            }
        }
    }

    /// Every solid's elastic constants are physical: a positive stiffness,
    /// a Poisson's ratio from 0 up to (not including) rubber's 0.5, and a
    /// loss factor that is a small positive fraction. Fluids and cloth carry
    /// none, because they do not ring when struck.
    #[test]
    fn elastic_constants_are_in_their_physical_range() {
        for m in all() {
            let floppy = matches!(
                m.id,
                "water" | "milk" | "air" | "cotton" | "linen" | "velvet" | "satin"
            );
            match m.mechanics.elastic {
                Some(el) => {
                    assert!(!floppy, "{} should have no elastic data", m.id);
                    assert!(el.youngs_modulus.value > 0.0, "{}", m.id);
                    assert!((0.0..0.5).contains(&el.poisson_ratio.value), "{}", m.id);
                    assert!(
                        el.loss_factor.value > 0.0 && el.loss_factor.value < 1.0,
                        "{}",
                        m.id
                    );
                }
                None => assert!(floppy, "{} is missing elastic data", m.id),
            }
        }
    }

    /// Textbook anchors: steel's Young's modulus is about 200 GPa, oak's
    /// along the grain about 12 GPa, and steel rings far longer than oak
    /// because its loss factor is many times smaller.
    #[test]
    fn steel_is_stiffer_and_rings_longer_than_oak() {
        let el = |id| find(id).unwrap().mechanics.elastic.unwrap();
        let (steel, oak) = (el("steel"), el("oak"));
        assert!((190.0e9..=215.0e9).contains(&steel.youngs_modulus.value));
        assert!((9.0e9..=15.0e9).contains(&oak.youngs_modulus.value));
        assert!(oak.loss_factor.value > 10.0 * steel.loss_factor.value);
    }

    /// The three elastic numbers are cited like every other property, so
    /// the status page can show where each came from.
    #[test]
    fn elastic_constants_are_cited() {
        let mut props = Vec::new();
        find("oak")
            .unwrap()
            .for_each_citation(|prop, _| props.push(prop));
        for p in ["youngs_modulus", "poisson_ratio", "loss_factor"] {
            assert!(props.contains(&p), "{p}");
        }
    }

    /// Lookup by id finds the entry; a misspelt id is an error, not a
    /// panic or a default material.
    #[test]
    fn find_by_id() {
        assert_eq!(find("oak").unwrap().name, "Oak");
        assert_eq!(find("Oak"), Err(MaterialError::UnknownMaterial));
        assert_eq!(find(""), Err(MaterialError::UnknownMaterial));
    }

    /// Every source key is unique and every source is actually cited, so
    /// the list a reviewer checks has no duplicates and no dead entries.
    #[test]
    fn sources_are_unique_and_used() {
        let mut used = Vec::new();
        for m in all() {
            m.for_each_citation(|_, key| used.push(key));
        }
        for p in crate::MEASURED_PAIRS {
            used.push(p.mu.source);
            used.push(p.mu_kinetic.source);
        }
        for (i, s) in SOURCES.iter().enumerate() {
            assert!(
                SOURCES[..i].iter().all(|t| t.key != s.key),
                "duplicate {}",
                s.key
            );
            assert!(used.contains(&s.key), "unused source {}", s.key);
        }
    }

    /// Texture recipes name presets that `simbiguity-texture` really has,
    /// so a renderer can paint oak with the oak generator.
    #[test]
    fn texture_recipes_name_real_presets() {
        let presets = [
            "oak",
            "walnut",
            "floorboards",
            "plaster",
            "damask",
            "brass",
            "tarnished-brass",
            "marble",
            "granite",
            "slate",
            "leather",
            "linen",
            "wool",
            "canvas",
            "pine",
            "pine-floorboards",
            "brushed-steel",
            "rust",
        ];
        for m in all() {
            if let Some(t) = m.look.and_then(|l| l.texture) {
                assert!(presets.contains(&t), "{} → {t}", m.id);
            }
        }
    }

    /// `look_ior` builds the look of a clear solid whose index of
    /// refraction was measured. Window glass bends light with n = 1.52, so
    /// its look must carry exactly that number, cited to the
    /// refractive-index database, while its colour and roughness are
    /// marked as estimates and it has no texture recipe. Building it by
    /// hand must give the very look the catalog stores for `"glass"`.
    #[test]
    fn look_ior_cites_the_measured_index_of_refraction() {
        let look = look_ior([0.90, 0.93, 0.91], 0.02, 1.52).unwrap();
        assert_eq!(look.ior, Some(cite(1.52, "refractiveindex")));
        assert_eq!(look.albedo, cite([0.90, 0.93, 0.91], ESTIMATE));
        assert_eq!(look.roughness, cite(0.02, ESTIMATE));
        assert_eq!(look.texture, None);
        let glass = find("glass").unwrap().look.unwrap();
        assert_eq!(glass.ior, look.ior);
        assert_eq!(glass.albedo, look.albedo);
        assert_eq!(glass.roughness, look.roughness);
        assert_eq!(
            find("glass").unwrap().look,
            look_transmissive(
                [0.90, 0.93, 0.91],
                0.02,
                1.52,
                [0.92, 0.98, 0.94],
                ESTIMATE,
                0.05,
                Some(0.0042),
            )
        );
    }

    /// Transmissive catalog materials (glass, frosted glass, bottle glass,
    /// crystal, ice, diamond, water) all carry cited attenuation and positive
    /// refractive index, and dispersive gems/crystals carry Cauchy B > 0.
    #[test]
    fn transmissive_materials_carry_attenuation_and_dispersion() {
        for id in [
            "glass",
            "frosted-glass",
            "bottle-glass",
            "crystal",
            "ice",
            "diamond",
            "water",
        ] {
            let look = find(id).unwrap().look.unwrap();
            assert!(look.ior.unwrap().value > 1.3, "{id}");
            let tx = look.transmission.expect(id);
            assert!(tx.factor.value > 0.9, "{id}");
            assert!(tx.attenuation_distance.value > 0.0, "{id}");
            assert!(
                tx.attenuation_color
                    .value
                    .iter()
                    .all(|&c| c > 0.0 && c <= 1.0),
                "{id}"
            );
        }
        assert!(find("frosted-glass").unwrap().look.unwrap().roughness.value >= 0.4);
        assert!(
            find("crystal")
                .unwrap()
                .look
                .unwrap()
                .transmission
                .unwrap()
                .dispersion
                .unwrap()
                .value
                > 0.01
        );
        assert!(find("diamond").unwrap().look.unwrap().ior.unwrap().value > 2.4);
    }

    /// Kinetic friction can never exceed static friction: breaking free
    /// takes at least as much push as sliding does. Every catalog material
    /// with a static friction also carries a positive kinetic friction no
    /// greater than it, and every measured pair satisfies μk ≤ μs; the
    /// count of violations across materials and pairs must be 0.
    #[test]
    fn kinetic_never_exceeds_static_in_the_catalog() {
        let mut violations = 0usize;
        for m in all() {
            match (m.mechanics.friction, m.mechanics.friction_kinetic) {
                (Some(s), Some(k)) => {
                    if !(k.value > 0.0 && k.value <= s.value) {
                        violations += 1;
                    }
                }
                (None, None) => {}
                _ => violations += 1,
            }
        }
        for p in crate::MEASURED_PAIRS {
            if !(p.mu_kinetic.value > 0.0 && p.mu_kinetic.value <= p.mu.value) {
                violations += 1;
            }
        }
        assert_eq!(violations, 0);
    }

    /// Layered-surface catalog entries expose cited clearcoat, sheen and
    /// anisotropy blocks in physical ranges.
    #[test]
    fn layered_catalog_entries_carry_cited_layers() {
        let oak = find("oak").unwrap().look.unwrap().layers.unwrap();
        assert!(oak.clearcoat.is_some());
        let velvet = find("velvet").unwrap().look.unwrap().layers.unwrap();
        assert!(velvet.sheen.is_some());
        let satin = find("satin").unwrap().look.unwrap().layers.unwrap();
        assert!(satin.sheen.is_some() && satin.anisotropy.is_some());
        let brushed = find("brushed-steel").unwrap().look.unwrap().layers.unwrap();
        assert!(brushed.anisotropy.is_some());
        let lacquer = find("lacquer").unwrap().look.unwrap().layers.unwrap();
        assert!(lacquer.clearcoat.is_some());
    }

    /// Subsurface-scattering catalog entries (marble, porcelain, candle-wax,
    /// skin, milk, jade, soap) all carry cited positive RGB mean free paths,
    /// single-scattering albedos in (0, 1], and Henyey–Greenstein `g` in (-1, 1).
    #[test]
    fn subsurface_catalog_entries_carry_measured_parameters_and_citations() {
        for id in [
            "marble",
            "porcelain",
            "candle-wax",
            "skin",
            "milk",
            "jade",
            "soap",
        ] {
            let look = find(id).unwrap().look.unwrap();
            let sss = look.subsurface.expect(id);
            assert!(
                sss.mean_free_path.value.iter().all(|&m| m > 0.0 && m < 0.1),
                "{id}: mfp = {:?}",
                sss.mean_free_path.value
            );
            assert!(
                sss.single_scatter_albedo
                    .value
                    .iter()
                    .all(|&a| a > 0.0 && a <= 1.0),
                "{id}: albedo = {:?}",
                sss.single_scatter_albedo.value
            );
            assert!(sss.g.value.abs() < 1.0, "{id}: g = {}", sss.g.value);
        }
        // Marble, skin and milk cite Jensen et al. (2001) measured scattering data.
        assert_eq!(
            find("marble")
                .unwrap()
                .look
                .unwrap()
                .subsurface
                .unwrap()
                .mean_free_path
                .source,
            "jensen-2001"
        );
        assert_eq!(
            find("skin")
                .unwrap()
                .look
                .unwrap()
                .subsurface
                .unwrap()
                .g
                .source,
            "donner-jensen"
        );
        assert_eq!(
            find("milk")
                .unwrap()
                .look
                .unwrap()
                .subsurface
                .unwrap()
                .mean_free_path
                .source,
            "jensen-2001"
        );
    }

    /// Glazed porcelain carries measured Inverse Adding-Doubling subsurface
    /// scattering from Fernández-Oliveras, Rubiño & Pérez (2013) Table 4
    /// (632.8 / 514.5 / 457.9 nm) rather than `ESTIMATE`, matching diffusion
    /// `ℓ_d = 1 / √(3 σ_a (σ_s' + σ_a))` and `α' = σ_s' / (σ_s' + σ_a)` and
    /// round-tripping through `find_optical("porcelain")`.
    #[test]
    fn porcelain_subsurface_cites_measured_table_4_and_matches_diffusion() {
        let mat = find("porcelain").unwrap();
        let sss = mat.look.unwrap().subsurface.unwrap();

        // All three subsurface fields cite the measured paper, never ESTIMATE.
        assert_eq!(sss.mean_free_path.source, "fernandez-oliveras-2013");
        assert_eq!(sss.single_scatter_albedo.source, "fernandez-oliveras-2013");
        assert_eq!(sss.g.source, "fernandez-oliveras-2013");
        assert_ne!(sss.mean_free_path.source, ESTIMATE);
        assert_ne!(sss.single_scatter_albedo.source, ESTIMATE);
        assert_ne!(sss.g.source, ESTIMATE);

        // Source record exists with DOI locator.
        let src = source("fernandez-oliveras-2013").expect("source must exist");
        assert!(src.locator.contains("10.2971/jeos.2013.13056"));

        // Table 4 measured coefficients in mm^-1 at 632.8, 514.5, 457.9 nm.
        let sigma_sp_mm = [0.7400_f64, 0.769, 0.999];
        let sigma_a_mm = [0.01705_f64, 0.0281, 0.0704];
        let g_channels = [0.98297_f64, 0.9570, 0.9617];

        for ch in 0..3 {
            let sigma_t_p = sigma_sp_mm[ch] + sigma_a_mm[ch];
            let sigma_tr_mm = (3.0 * sigma_a_mm[ch] * sigma_t_p).sqrt();
            let expected_mfp_m = 1.0e-3 / sigma_tr_mm;
            let expected_albedo = sigma_sp_mm[ch] / sigma_t_p;
            assert!(
                (sss.mean_free_path.value[ch] - expected_mfp_m).abs() < 1e-5,
                "ch {ch}: got mfp {}, expected {expected_mfp_m}",
                sss.mean_free_path.value[ch]
            );
            assert!(
                (sss.single_scatter_albedo.value[ch] - expected_albedo).abs() < 1e-5,
                "ch {ch}: got albedo {}, expected {expected_albedo}",
                sss.single_scatter_albedo.value[ch]
            );
        }

        let mean_g = (g_channels[0] + g_channels[1] + g_channels[2]) / 3.0;
        assert!(
            (sss.g.value - mean_g).abs() < 1e-3,
            "got g {}, expected mean {mean_g}",
            sss.g.value
        );

        // Red diffuses farther than green, which diffuses farther than blue.
        assert!(sss.mean_free_path.value[0] > sss.mean_free_path.value[1]);
        assert!(sss.mean_free_path.value[1] > sss.mean_free_path.value[2]);

        // Compact optical projection matches full catalog values bit-for-bit.
        let compact_sss = crate::find_optical("porcelain")
            .unwrap()
            .subsurface
            .expect("porcelain compact subsurface");
        assert_eq!(compact_sss.mean_free_path, sss.mean_free_path.value);
        assert_eq!(
            compact_sss.single_scatter_albedo,
            sss.single_scatter_albedo.value
        );
        assert_eq!(compact_sss.g, sss.g.value);
    }

    /// Granular catalog entries (soil, dry-sand, wet-sand, gravel, sugar) carry
    /// cited static angle of repose, bulk density, grain diameter, Beverloo
    /// parameters, and default moisture in physical ranges.
    #[test]
    fn granular_catalog_entries_carry_cited_properties() {
        for id in ["soil", "dry-sand", "wet-sand", "gravel", "sugar"] {
            let m = find(id).unwrap();
            let g = m.mechanics.granular.expect(id);
            let deg = g.angle_of_repose.value * 180.0 / core::f64::consts::PI;
            assert!((25.0..=55.0).contains(&deg), "{id}: repose {deg}");
            assert!(
                g.bulk_density.value > 500.0 && g.bulk_density.value < m.mechanics.density.value,
                "{id}: bulk density {}",
                g.bulk_density.value
            );
            assert!(g.grain_diameter.value > 0.0 && g.grain_diameter.value < 0.05);
            assert!((0.4..=0.8).contains(&g.beverloo_c.value));
            assert!((1.0..=2.5).contains(&g.beverloo_k.value));
            assert!((0.0..=1.0).contains(&g.moisture.value));
        }
        // Wet sand carries higher repose angle and positive moisture vs dry sand.
        let dry = find("dry-sand").unwrap().mechanics.granular.unwrap();
        let wet = find("wet-sand").unwrap().mechanics.granular.unwrap();
        assert!(wet.angle_of_repose.value > dry.angle_of_repose.value);
        assert!(wet.moisture.value > 0.0 && dry.moisture.value == 0.0);
        // Dry sand matches the classic Beverloo & Nedderman parameters.
        assert!((dry.bulk_density.value - 1500.0).abs() < 1e-9);
        assert!((dry.beverloo_c.value - 0.58).abs() < 1e-9);
        assert!((dry.beverloo_k.value - 1.5).abs() < 1e-9);
    }

    /// Runtime invocation of the `look_metal`, `look_layered`,
    /// `look_metal_layered`, `look_subsurface`, and `look_subsurface_textured`
    /// `const fn` helpers preserves cited albedo, roughness, texture, layer,
    /// optical-constant, and subsurface fields without compile-time folding.
    #[test]
    fn look_const_builders_populate_runtime_fields() {
        use core::hint::black_box;

        let metal = black_box(look_metal(
            black_box([0.95, 0.64, 0.54]),
            black_box("physicallybased"),
            black_box(0.25),
            black_box(Some("copper")),
            black_box("copper"),
        ))
        .unwrap();
        assert_eq!(metal.albedo, cite([0.95, 0.64, 0.54], "physicallybased"));
        assert_eq!(metal.roughness, cite(0.25, ESTIMATE));
        assert_eq!(metal.texture, Some("copper"));
        assert_eq!(metal.optical_constants, Some("copper"));
        assert!(metal.layers.is_none() && metal.subsurface.is_none());

        let layered = black_box(look_layered(
            black_box([0.42, 0.26, 0.13]),
            black_box(ESTIMATE),
            black_box(0.55),
            black_box(Some("oak")),
            black_box(&layers::OAK),
        ))
        .unwrap();
        assert_eq!(layered.albedo, cite([0.42, 0.26, 0.13], ESTIMATE));
        assert_eq!(layered.texture, Some("oak"));
        assert!(layered.layers.is_some() && layered.optical_constants.is_none());

        let metal_layered = black_box(look_metal_layered(
            black_box([0.56, 0.57, 0.58]),
            black_box("physicallybased"),
            black_box(0.30),
            black_box(Some("steel")),
            black_box(&layers::BRUSHED_STEEL),
            black_box("steel"),
        ))
        .unwrap();
        assert_eq!(metal_layered.optical_constants, Some("steel"));
        assert!(metal_layered.layers.is_some());

        let sss_tex = black_box(look_subsurface_textured(
            black_box([0.80, 0.78, 0.74]),
            black_box(0.3),
            black_box(1.572),
            black_box(Some("marble")),
            black_box(&sss::MARBLE),
        ))
        .unwrap();
        assert_eq!(sss_tex.ior, Some(cite(1.572, "refractiveindex")));
        assert_eq!(sss_tex.texture, Some("marble"));
        assert!(sss_tex.subsurface.is_some());

        let sss_plain = black_box(look_subsurface(
            black_box([0.95, 0.94, 0.91]),
            black_box(0.2),
            black_box(1.35),
            black_box(&sss::MILK),
        ))
        .unwrap();
        assert_eq!(sss_plain.ior, Some(cite(1.35, "refractiveindex")));
        assert_eq!(sss_plain.texture, None);
        assert!(sss_plain.subsurface.is_some());
    }

    /// Runtime invocation of `elastic_plastic`, `porous`, and `geology`
    /// `const fn` helpers preserves cited values, yield strength, and degree-
    /// to-radian conversion for talus angle.
    #[test]
    fn mechanics_and_transport_const_builders_populate_runtime_fields() {
        use core::hint::black_box;

        let ep = black_box(elastic_plastic(
            black_box(200.0e9),
            black_box("et-youngs-modulus"),
            black_box(0.30),
            black_box("et-poisson"),
            black_box(0.001),
            black_box("cremer-heckl"),
            black_box(250.0e6),
            black_box("et-youngs-modulus"),
        ))
        .unwrap();
        assert_eq!(ep.youngs_modulus, cite(200.0e9, "et-youngs-modulus"));
        assert_eq!(ep.poisson_ratio, cite(0.30, "et-poisson"));
        assert_eq!(ep.loss_factor, cite(0.001, "cremer-heckl"));
        assert_eq!(ep.yield_strength, Some(cite(250.0e6, "et-youngs-modulus")));

        let p = black_box(porous(
            black_box(0.25),
            black_box("hall-hoff"),
            black_box(0.20e-3),
            black_box("hall-hoff"),
            black_box(0.22),
            black_box("hall-hoff"),
        ))
        .unwrap();
        assert_eq!(p.porosity, cite(0.25, "hall-hoff"));
        assert_eq!(p.sorptivity, cite(0.20e-3, "hall-hoff"));
        assert_eq!(p.saturated_moisture, cite(0.22, "hall-hoff"));

        let g = black_box(geology(
            black_box(5.0e-6),
            black_box("whipple-tucker"),
            black_box(38.0),
            black_box("selby"),
        ))
        .unwrap();
        assert_eq!(g.erodibility, cite(5.0e-6, "whipple-tucker"));
        assert_eq!(g.talus_angle.source, "selby");
        assert!((g.talus_angle.value - 38.0_f64.to_radians()).abs() < 1e-12);
    }

    fn sellmeier_n(lam_um: f64, b: [f64; 3], c: [f64; 3]) -> f64 {
        let l2 = lam_um * lam_um;
        let n2 = 1.0 + b[0] * l2 / (l2 - c[0]) + b[1] * l2 / (l2 - c[1]) + b[2] * l2 / (l2 - c[2]);
        n2.sqrt()
    }

    fn cauchy_fc_n(a_fc: f64, b_um2: f64, lam_um: f64) -> f64 {
        a_fc + b_um2 / (lam_um * lam_um)
    }

    fn prism_60_min_dev_deg(n: f64) -> f64 {
        (2.0 * (0.5 * n).asin()).to_degrees() - 60.0
    }

    /// Acceptance test: two-point Cauchy fit through Fraunhofer F (486.13 nm)
    /// and C (656.27 nm) using catalog `bk7`'s Cauchy slope matches Schott
    /// N-BK7 Sellmeier minimum-deviation angle across 450–700 nm within `0.01°`.
    #[test]
    fn cauchy_vs_sellmeier_bk7_deviation() {
        let bk7 = find("bk7").unwrap().look.unwrap();
        let b_um2 = bk7.transmission.unwrap().dispersion.unwrap().value;
        // Schott N-BK7 Sellmeier coefficients (datasheet).
        let sb = [1.03961212, 0.231792344, 1.01046945];
        let sc = [0.00600069867, 0.0200179144, 103.560653];
        let n_f = sellmeier_n(0.48613, sb, sc);
        let a_fc = n_f - b_um2 / (0.48613 * 0.48613);
        let mut max_err = 0.0f64;
        for nm in (450..=700).step_by(5) {
            let lam_um = nm as f64 * 1e-3;
            let err = (prism_60_min_dev_deg(cauchy_fc_n(a_fc, b_um2, lam_um))
                - prism_60_min_dev_deg(sellmeier_n(lam_um, sb, sc)))
            .abs();
            max_err = max_err.max(err);
        }
        assert!(
            max_err <= 0.01,
            "BK7 Cauchy vs Sellmeier max deviation error {max_err:.4}° > 0.01°"
        );
    }

    /// Acceptance test: two-point Cauchy fit through Fraunhofer F (486.13 nm)
    /// and C (656.27 nm) using catalog `sf11`'s Cauchy slope matches Schott
    /// N-SF11 Sellmeier minimum-deviation angle across 450–700 nm within the
    /// documented `0.20°` model limit (~0.184° at 450 nm).
    #[test]
    fn cauchy_vs_sellmeier_sf11_deviation() {
        let sf11 = find("sf11").unwrap().look.unwrap();
        let b_um2 = sf11.transmission.unwrap().dispersion.unwrap().value;
        // Schott N-SF11 Sellmeier coefficients (datasheet).
        let sb = [1.73759695, 0.313747346, 1.89878101];
        let sc = [0.013188707, 0.0623068142, 155.23629];
        let n_f = sellmeier_n(0.48613, sb, sc);
        let a_fc = n_f - b_um2 / (0.48613 * 0.48613);
        let mut max_err = 0.0f64;
        for nm in (450..=700).step_by(5) {
            let lam_um = nm as f64 * 1e-3;
            let err = (prism_60_min_dev_deg(cauchy_fc_n(a_fc, b_um2, lam_um))
                - prism_60_min_dev_deg(sellmeier_n(lam_um, sb, sc)))
            .abs();
            max_err = max_err.max(err);
        }
        assert!(
            max_err <= 0.20,
            "SF11 Cauchy vs Sellmeier max deviation error {max_err:.4}° > 0.20°"
        );
    }
}
