//! Writing small `.glb` files, the way Blender's exporter lays them out.
//!
//! The importer's tests need `.glb` inputs with known answers, and this
//! machine has no Blender, so the samples are built in code: a flat-shaded
//! cube, a chair made of several nodes and materials, and a skinned cube.
//! Each is a faithful glTF 2.0 file (accessor bounds, 4-byte alignment,
//! padded chunks), so it also opens in Blender or any glTF viewer.
//!
//! ```text
//! cargo run -p xtask -- sample-glb chair assets/models/chair.glb
//! ```

use simbiguity_math::{Quat, Vec3};
use simbiguity_render::mesh::Mesh;

/// One triangle list with an optional material.
#[derive(Debug, Clone, Default)]
pub struct Prim {
    /// Vertex positions.
    pub positions: Vec<[f32; 3]>,
    /// Vertex normals (same count), or empty.
    pub normals: Vec<[f32; 3]>,
    /// Texture coordinates in glTF's convention (`v = 0` at the top), or empty.
    pub uvs: Vec<[f32; 2]>,
    /// Triangle corners.
    pub indices: Vec<u32>,
    /// Index into [`Doc::materials`].
    pub material: Option<usize>,
    /// Skinning joints (four per vertex), or empty.
    pub joints: Vec<[u16; 4]>,
    /// Skinning weights (four per vertex), or empty.
    pub weights: Vec<[f32; 4]>,
}

impl Prim {
    /// A primitive from a simbiguity [`Mesh`], flipping `v` into glTF's
    /// convention so a round trip through the importer restores it.
    pub fn from_mesh(m: &Mesh, material: Option<usize>) -> Prim {
        let n = m.vertex_count();
        Prim {
            positions: (0..n)
                .map(|i| {
                    let p = m.position(i);
                    [p.x as f32, p.y as f32, p.z as f32]
                })
                .collect(),
            normals: (0..n)
                .map(|i| {
                    let p = m.normal(i);
                    [p.x as f32, p.y as f32, p.z as f32]
                })
                .collect(),
            uvs: if m.has_surface() {
                (0..n)
                    .map(|i| {
                        let [u, v] = m.uv(i);
                        [u as f32, (1.0 - v) as f32]
                    })
                    .collect()
            } else {
                Vec::new()
            },
            indices: m.indices.clone(),
            material,
            ..Prim::default()
        }
    }
}

/// A PBR metallic-roughness material.
#[derive(Debug, Clone)]
pub struct Mat {
    /// Name shown in Blender.
    pub name: String,
    /// Linear RGBA base colour.
    pub color: [f32; 4],
    /// Metalness.
    pub metallic: f32,
    /// Roughness.
    pub roughness: f32,
}

/// A scene node.
#[derive(Debug, Clone, Default)]
pub struct Node {
    /// Name shown in Blender.
    pub name: String,
    /// Index into [`Doc::meshes`].
    pub mesh: Option<usize>,
    /// Translation.
    pub translation: Option<[f64; 3]>,
    /// Rotation quaternion `(x, y, z, w)`.
    pub rotation: Option<[f64; 4]>,
    /// Scale.
    pub scale: Option<[f64; 3]>,
    /// Child node indices.
    pub children: Vec<usize>,
    /// Index into [`Doc::skins`].
    pub skin: Option<usize>,
}

/// A whole glTF document.
#[derive(Debug, Clone, Default)]
pub struct Doc {
    /// Meshes: each a list of primitives, with a name.
    pub meshes: Vec<(String, Vec<Prim>)>,
    /// Materials.
    pub materials: Vec<Mat>,
    /// Nodes.
    pub nodes: Vec<Node>,
    /// Root nodes of the one scene.
    pub roots: Vec<usize>,
    /// Skins: each a list of joint node indices.
    pub skins: Vec<Vec<usize>>,
}

fn num(x: f64) -> String {
    if x.is_finite() {
        format!("{x}")
    } else {
        "0".into()
    }
}

fn list<T>(xs: &[T], f: impl Fn(&T) -> String) -> String {
    xs.iter().map(f).collect::<Vec<_>>().join(",")
}

struct Bin {
    data: Vec<u8>,
    views: Vec<String>,
    accessors: Vec<String>,
}

impl Bin {
    fn push(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        while self.data.len() % 4 != 0 {
            self.data.push(0);
        }
        let t = target.map_or(String::new(), |t| format!(",\"target\":{t}"));
        self.views.push(format!(
            "{{\"buffer\":0,\"byteOffset\":{},\"byteLength\":{}{t}}}",
            self.data.len(),
            bytes.len()
        ));
        self.data.extend_from_slice(bytes);
        self.views.len() - 1
    }

    fn floats<const N: usize>(&mut self, xs: &[[f32; N]], kind: &str, bounds: bool) -> usize {
        let bytes: Vec<u8> = xs.iter().flatten().flat_map(|f| f.to_le_bytes()).collect();
        let view = self.push(&bytes, Some(34962));
        let mut extra = String::new();
        if bounds && !xs.is_empty() {
            let mut lo = [f32::MAX; N];
            let mut hi = [f32::MIN; N];
            for x in xs {
                for k in 0..N {
                    lo[k] = lo[k].min(x[k]);
                    hi[k] = hi[k].max(x[k]);
                }
            }
            extra = format!(
                ",\"min\":[{}],\"max\":[{}]",
                list(&lo, |v| num(f64::from(*v))),
                list(&hi, |v| num(f64::from(*v)))
            );
        }
        self.accessors.push(format!(
            "{{\"bufferView\":{view},\"componentType\":5126,\"count\":{},\"type\":\"{kind}\"{extra}}}",
            xs.len()
        ));
        self.accessors.len() - 1
    }
}

impl Doc {
    /// The `.glb` bytes.
    pub fn to_glb(&self) -> Vec<u8> {
        let mut bin = Bin {
            data: Vec::new(),
            views: Vec::new(),
            accessors: Vec::new(),
        };
        let mut meshes = Vec::new();
        for (name, prims) in &self.meshes {
            let mut ps = Vec::new();
            for p in prims {
                let mut attrs = vec![format!(
                    "\"POSITION\":{}",
                    bin.floats(&p.positions, "VEC3", true)
                )];
                if !p.normals.is_empty() {
                    attrs.push(format!(
                        "\"NORMAL\":{}",
                        bin.floats(&p.normals, "VEC3", false)
                    ));
                }
                if !p.uvs.is_empty() {
                    attrs.push(format!(
                        "\"TEXCOORD_0\":{}",
                        bin.floats(&p.uvs, "VEC2", false)
                    ));
                }
                if !p.joints.is_empty() {
                    let bytes: Vec<u8> = p
                        .joints
                        .iter()
                        .flatten()
                        .flat_map(|j| j.to_le_bytes())
                        .collect();
                    let view = bin.push(&bytes, Some(34962));
                    bin.accessors.push(format!(
                        "{{\"bufferView\":{view},\"componentType\":5123,\"count\":{},\"type\":\"VEC4\"}}",
                        p.joints.len()
                    ));
                    attrs.push(format!("\"JOINTS_0\":{}", bin.accessors.len() - 1));
                }
                if !p.weights.is_empty() {
                    attrs.push(format!(
                        "\"WEIGHTS_0\":{}",
                        bin.floats(&p.weights, "VEC4", false)
                    ));
                }
                // Blender writes u16 indices whenever they fit.
                let small = p.positions.len() <= 65536;
                let bytes: Vec<u8> = if small {
                    p.indices
                        .iter()
                        .flat_map(|&i| (i as u16).to_le_bytes())
                        .collect()
                } else {
                    p.indices.iter().flat_map(|i| i.to_le_bytes()).collect()
                };
                let view = bin.push(&bytes, Some(34963));
                bin.accessors.push(format!(
                    "{{\"bufferView\":{view},\"componentType\":{},\"count\":{},\"type\":\"SCALAR\"}}",
                    if small { 5123 } else { 5125 },
                    p.indices.len()
                ));
                let mat = p
                    .material
                    .map_or(String::new(), |m| format!(",\"material\":{m}"));
                ps.push(format!(
                    "{{\"attributes\":{{{}}},\"indices\":{}{mat}}}",
                    attrs.join(","),
                    bin.accessors.len() - 1
                ));
            }
            meshes.push(format!(
                "{{\"name\":\"{name}\",\"primitives\":[{}]}}",
                ps.join(",")
            ));
        }
        let mut skins = Vec::new();
        for joints in &self.skins {
            // Identity inverse bind matrices, one per joint.
            let ident: Vec<[f32; 16]> = joints
                .iter()
                .map(|_| {
                    let mut m = [0.0; 16];
                    for k in 0..4 {
                        m[k * 5] = 1.0;
                    }
                    m
                })
                .collect();
            let acc = bin.floats(&ident, "MAT4", false);
            skins.push(format!(
                "{{\"inverseBindMatrices\":{acc},\"joints\":[{}]}}",
                list(joints, |j| j.to_string())
            ));
        }
        while bin.data.len() % 4 != 0 {
            bin.data.push(0);
        }

        let materials = list(&self.materials, |m| {
            format!(
                "{{\"name\":\"{}\",\"pbrMetallicRoughness\":{{\"baseColorFactor\":[{}],\"metallicFactor\":{},\"roughnessFactor\":{}}}}}",
                m.name,
                list(&m.color, |c| num(f64::from(*c))),
                num(f64::from(m.metallic)),
                num(f64::from(m.roughness))
            )
        });
        let nodes = list(&self.nodes, |n| {
            let mut f = vec![format!("\"name\":\"{}\"", n.name)];
            if let Some(m) = n.mesh {
                f.push(format!("\"mesh\":{m}"));
            }
            if let Some(s) = n.skin {
                f.push(format!("\"skin\":{s}"));
            }
            if let Some(t) = n.translation {
                f.push(format!("\"translation\":[{}]", list(&t, |v| num(*v))));
            }
            if let Some(r) = n.rotation {
                f.push(format!("\"rotation\":[{}]", list(&r, |v| num(*v))));
            }
            if let Some(s) = n.scale {
                f.push(format!("\"scale\":[{}]", list(&s, |v| num(*v))));
            }
            if !n.children.is_empty() {
                f.push(format!(
                    "\"children\":[{}]",
                    list(&n.children, |c| c.to_string())
                ));
            }
            format!("{{{}}}", f.join(","))
        });
        let mut json = format!(
            "{{\"asset\":{{\"version\":\"2.0\",\"generator\":\"simbiguity xtask sample-glb\"}},\"scene\":0,\"scenes\":[{{\"nodes\":[{}]}}],\"nodes\":[{nodes}],\"meshes\":[{}],\"accessors\":[{}],\"bufferViews\":[{}],\"buffers\":[{{\"byteLength\":{}}}]",
            list(&self.roots, |r| r.to_string()),
            meshes.join(","),
            bin.accessors.join(","),
            bin.views.join(","),
            bin.data.len()
        );
        if !self.materials.is_empty() {
            json.push_str(&format!(",\"materials\":[{materials}]"));
        }
        if !skins.is_empty() {
            json.push_str(&format!(",\"skins\":[{}]", skins.join(",")));
        }
        json.push('}');
        while json.len() % 4 != 0 {
            json.push(' ');
        }

        let total = 12 + 8 + json.len() + 8 + bin.data.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json.len() as u32).to_le_bytes());
        out.extend_from_slice(b"JSON");
        out.extend_from_slice(json.as_bytes());
        out.extend_from_slice(&(bin.data.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&bin.data);
        out
    }
}

/// A 1 m flat-shaded cube: 6 faces × 4 vertices = 24 vertices, 12 triangles.
pub fn cube() -> Doc {
    Doc {
        meshes: vec![(
            "Cube".into(),
            vec![Prim::from_mesh(
                &Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)),
                None,
            )],
        )],
        nodes: vec![Node {
            name: "Cube".into(),
            mesh: Some(0),
            ..Node::default()
        }],
        roots: vec![0],
        ..Doc::default()
    }
}

/// The cube again, rigged to one bone the way Blender exports an armature:
/// `JOINTS_0`/`WEIGHTS_0` attributes and a skin. The importer cannot pose
/// it, so it must say so and import the rest pose.
pub fn skinned_cube() -> Doc {
    let mut d = cube();
    let n = d.meshes[0].1[0].positions.len();
    d.meshes[0].1[0].joints = vec![[0, 0, 0, 0]; n];
    d.meshes[0].1[0].weights = vec![[1.0, 0.0, 0.0, 0.0]; n];
    d.nodes[0].skin = Some(0);
    d.nodes.push(Node {
        name: "Bone".into(),
        ..Node::default()
    });
    d.roots = vec![0, 1];
    d.skins = vec![vec![1]];
    d
}

/// A dining chair: an oak frame (seat board, two back posts, three back
/// slats, four legs sharing one leg mesh), a fabric seat cushion and brass
/// feet. Built as a node hierarchy (everything is a child of `Chair`, the
/// back is tilted 8° by a quaternion), the way a Blender scene exports.
/// Units are metres; the seat is 0.45 m off the floor.
pub fn chair() -> Doc {
    let box_mesh = Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
    let leg = Mesh::cylinder(0.018, 1.0, 20);
    let cushion = {
        // A soft cushion: a squashed sphere.
        Mesh::sphere(0.5, 12, 24)
    };
    let foot = Mesh::cylinder(0.021, 0.02, 20);
    let mats = vec![
        Mat {
            name: "Oak".into(),
            color: [0.48, 0.31, 0.16, 1.0],
            metallic: 0.0,
            roughness: 0.6,
        },
        Mat {
            name: "Fabric".into(),
            color: [0.55, 0.12, 0.1, 1.0],
            metallic: 0.0,
            roughness: 0.95,
        },
        Mat {
            name: "Brass".into(),
            color: [0.91, 0.78, 0.42, 1.0],
            metallic: 1.0,
            roughness: 0.25,
        },
    ];
    let meshes = vec![
        ("Board".into(), vec![Prim::from_mesh(&box_mesh, Some(0))]),
        ("Leg".into(), vec![Prim::from_mesh(&leg, Some(0))]),
        ("Cushion".into(), vec![Prim::from_mesh(&cushion, Some(1))]),
        ("Foot".into(), vec![Prim::from_mesh(&foot, Some(2))]),
    ];
    let mut nodes = vec![Node {
        name: "Chair".into(),
        ..Node::default()
    }];
    let add = |nodes: &mut Vec<Node>, n: Node| {
        nodes.push(n);
        nodes.len() - 1
    };
    let mut kids = Vec::new();
    // Seat board.
    kids.push(add(
        &mut nodes,
        Node {
            name: "Seat".into(),
            mesh: Some(0),
            translation: Some([0.0, 0.43, 0.0]),
            scale: Some([0.44, 0.03, 0.42]),
            ..Node::default()
        },
    ));
    kids.push(add(
        &mut nodes,
        Node {
            name: "Cushion".into(),
            mesh: Some(2),
            translation: Some([0.0, 0.465, 0.01]),
            scale: Some([0.4, 0.05, 0.38]),
            ..Node::default()
        },
    ));
    // Legs and their brass feet.
    for (i, (x, z)) in [(-0.19, -0.18), (0.19, -0.18), (-0.19, 0.18), (0.19, 0.18)]
        .into_iter()
        .enumerate()
    {
        kids.push(add(
            &mut nodes,
            Node {
                name: format!("Leg.{i}"),
                mesh: Some(1),
                translation: Some([x, 0.215, z]),
                scale: Some([1.0, 0.39, 1.0]),
                ..Node::default()
            },
        ));
        kids.push(add(
            &mut nodes,
            Node {
                name: format!("Foot.{i}"),
                mesh: Some(3),
                translation: Some([x, 0.01, z]),
                ..Node::default()
            },
        ));
    }
    // The back: a group tilted backwards about X, with posts and slats.
    let tilt = Quat::from_axis_angle(Vec3::X, -8f64.to_radians());
    let mut back_kids = Vec::new();
    for (i, x) in [-0.19, 0.19].into_iter().enumerate() {
        back_kids.push(add(
            &mut nodes,
            Node {
                name: format!("Post.{i}"),
                mesh: Some(0),
                translation: Some([x, 0.22, 0.0]),
                scale: Some([0.035, 0.46, 0.035]),
                ..Node::default()
            },
        ));
    }
    for (i, y) in [0.16, 0.29, 0.42].into_iter().enumerate() {
        back_kids.push(add(
            &mut nodes,
            Node {
                name: format!("Slat.{i}"),
                mesh: Some(0),
                translation: Some([0.0, y, 0.0]),
                scale: Some([0.35, 0.06, 0.018]),
                ..Node::default()
            },
        ));
    }
    kids.push(add(
        &mut nodes,
        Node {
            name: "Back".into(),
            translation: Some([0.0, 0.45, -0.19]),
            rotation: Some([tilt.x, tilt.y, tilt.z, tilt.w]),
            children: back_kids,
            ..Node::default()
        },
    ));
    nodes[0].children = kids;
    Doc {
        meshes,
        materials: mats,
        nodes,
        roots: vec![0],
        skins: Vec::new(),
    }
}
