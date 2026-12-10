use crate::dimensions::{FIREPLACE_DEPTH, FIREPLACE_HEIGHT, FIREPLACE_WIDTH};
use crate::{bevel_box, ConvexPart, Prop, PropPart};
use simbiguity_materials::Finish;
use simbiguity_math::Vec3;

/// A fireplace.
pub fn fireplace(seed: u64) -> Result<Prop, crate::PropError> {
    let mut prop = Prop::new();
    let mesh = bevel_box(
        Vec3::new(0.0, FIREPLACE_HEIGHT * 0.5, 0.0),
        Vec3::new(FIREPLACE_WIDTH, FIREPLACE_HEIGHT, FIREPLACE_DEPTH),
        0.01,
        2,
    );
    prop.push_part(PropPart::new(mesh, "cast-iron", Finish::Raw, seed));
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, FIREPLACE_HEIGHT * 0.5, 0.0),
        Vec3::new(FIREPLACE_WIDTH, FIREPLACE_HEIGHT, FIREPLACE_DEPTH),
    ));
    Ok(prop)
}
