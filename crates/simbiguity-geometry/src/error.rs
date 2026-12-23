//! What can go wrong when building or checking geometry.

use core::fmt;

use crate::sbmesh::SbmeshError;

/// Why a mesh or a shape could not be built.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GeometryError {
    /// The index list is not whole triangles (its length is not a multiple
    /// of three).
    NotTriangles {
        /// The number of indices.
        indices: usize,
    },
    /// A triangle names vertex `index`, but the mesh has only `vertices`.
    IndexOutOfRange {
        /// The offending index.
        index: u32,
        /// How many vertices the mesh has.
        vertices: usize,
    },
    /// A per-vertex or per-triangle list has the wrong length.
    WrongLength {
        /// Which list (`"normals"`, `"uvs"`, `"tangents"`, `"materials"`).
        list: &'static str,
        /// The length it should have.
        expected: usize,
        /// The length it has.
        found: usize,
    },
    /// A size that must be positive and finite was not (e.g. a room 0 m wide).
    InvalidSize(&'static str),
    /// Opening number `opening` does not fit inside its wall, or overlaps
    /// another opening.
    BadOpening {
        /// Zero-based opening number.
        opening: usize,
    },
    /// The `.sbmesh` bytes could not be read.
    Sbmesh(SbmeshError),
    /// An encoded [`crate::AcousticLayout`] buffer or its records are invalid.
    InvalidAcousticLayout(&'static str),
}

impl fmt::Display for GeometryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GeometryError::NotTriangles { indices } => {
                write!(f, "{indices} indices is not a whole number of triangles")
            }
            GeometryError::IndexOutOfRange { index, vertices } => {
                write!(
                    f,
                    "a triangle refers to vertex {index} but there are only {vertices}"
                )
            }
            GeometryError::WrongLength {
                list,
                expected,
                found,
            } => write!(f, "{list} has {found} entries, expected {expected}"),
            GeometryError::InvalidSize(what) => {
                write!(f, "{what} must be positive and finite")
            }
            GeometryError::BadOpening { opening } => write!(
                f,
                "opening {opening} does not fit inside its wall or overlaps another opening"
            ),
            GeometryError::Sbmesh(e) => write!(f, "{}", e.message()),
            GeometryError::InvalidAcousticLayout(what) => {
                write!(f, "invalid acoustic layout: {what}")
            }
        }
    }
}

impl From<SbmeshError> for GeometryError {
    fn from(e: SbmeshError) -> GeometryError {
        GeometryError::Sbmesh(e)
    }
}

#[cfg(feature = "std")]
impl std::error::Error for GeometryError {}
