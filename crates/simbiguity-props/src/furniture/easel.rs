use crate::dimensions::{EASEL_DEPTH, EASEL_HEIGHT, EASEL_WIDTH};
use crate::{bevel_box, ConvexPart, Prop, PropPart};
use simbiguity_materials::Finish;
use simbiguity_math::Vec3;

/// An easel.
pub fn easel(seed: u64) -> Result<Prop, crate::PropError> {
    let mut prop = Prop::new();
    let mesh = bevel_box(
        Vec3::new(0.0, EASEL_HEIGHT * 0.5, 0.0),
        Vec3::new(EASEL_WIDTH, EASEL_HEIGHT, EASEL_DEPTH),
        0.01,
        2,
    );
    prop.push_part(PropPart::new(mesh, "oak", Finish::Varnished, seed));
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, EASEL_HEIGHT * 0.5, 0.0),
        Vec3::new(EASEL_WIDTH, EASEL_HEIGHT, EASEL_DEPTH),
    ));
    Ok(prop)
}
