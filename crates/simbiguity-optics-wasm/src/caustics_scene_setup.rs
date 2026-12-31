//! Scene construction and depth-dependent basin transform layout for
//! [`super::CausticsScene`].

use alloc::vec;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    CommandBuffer, FrameBuf, Look, LookFlags, NodeId, OrbitCamera, Scene, Texture,
};

use crate::caustics_geometry::{
    add_node_at, build_creek_environment, build_pool_architecture, build_water_volume_mesh,
    build_xy_quad, build_xz_quad, make_mat, trs_yaw, COPING_HEIGHT, WATER_RES,
};
use crate::caustics_lens::CausticsLens;
use crate::caustics_textures::{
    build_creek_floor_albedo, build_pebble_normal_texture, build_pool_floor_albedo,
    build_riverbank_texture, build_tile_normal_texture, build_travertine_texture, SrgbLut,
};

use super::{BasinKind, CausticsScene};

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(super) fn set_nodes_visible(scene: &mut Scene, nodes: &[NodeId], visible: bool) {
    for &n in nodes {
        scene.nodes[n.0].visible = visible;
    }
}

impl CausticsScene {
    /// Constructs a new 3D sunlit pool & creek scene matching a `nx × ny` pool
    /// of physical width `span` metres.
    #[inline(never)]
    pub fn new(nx: usize, ny: usize, span: f64) -> Self {
        let mut scene = Scene::new();
        let depth = 1.0;
        let sun_alt_deg = 75.0;
        let sun_az_deg = 28.0;

        let floor_tex_id = scene.add_texture(Texture {
            width: nx as u32,
            height: ny as u32,
            pixels: vec![128; nx * ny * 4],
            srgb: true,
        });
        let wall_tex_id = scene.add_texture(Texture {
            width: nx as u32,
            height: 64,
            pixels: vec![128; nx * 64 * 4],
            srgb: true,
        });
        let coping_tex_id = scene.add_texture(build_travertine_texture(128));
        let bank_tex_id = scene.add_texture(build_riverbank_texture(128));
        let tile_normal_id = scene.add_texture(build_tile_normal_texture(128));
        let pebble_normal_id = scene.add_texture(build_pebble_normal_texture(128));

        let pool_floor_base = build_pool_floor_albedo(nx, ny);
        let creek_floor_base = build_creek_floor_albedo(nx, ny);

        let floor_mesh = scene.add_mesh(build_xz_quad(span, span));
        let floor_mat = make_mat(
            Some(floor_tex_id),
            Some(tile_normal_id),
            0.45,
            [1.0, 1.0],
            0.24,
            0.0,
        )
        .with_emissive(0.72);
        let floor_node = add_node_at(
            &mut scene,
            floor_mesh,
            Vec3::new(0.0, -depth, 0.0),
            floor_mat,
        );

        let wall_mesh = scene.add_mesh(build_xy_quad(1.0, 1.0));
        let wall_mat = make_mat(
            Some(wall_tex_id),
            Some(tile_normal_id),
            0.35,
            [1.0, 1.0],
            0.26,
            0.0,
        )
        .with_emissive(0.42);
        let pool_wall_nodes = [
            scene.add_node(wall_mesh, Mat4::IDENTITY, wall_mat),
            scene.add_node(wall_mesh, Mat4::IDENTITY, wall_mat),
            scene.add_node(wall_mesh, Mat4::IDENTITY, wall_mat),
            scene.add_node(wall_mesh, Mat4::IDENTITY, wall_mat),
        ];

        let (pool_coping_nodes, pool_ladder_nodes, apron_long, apron_side) =
            build_pool_architecture(&mut scene, span, coping_tex_id);
        let (creek_stone_nodes, creek_bank_nodes) = build_creek_environment(
            &mut scene,
            span,
            coping_tex_id,
            bank_tex_id,
            pebble_normal_id,
            apron_long,
            apron_side,
        );

        let water_mesh_id = scene.add_mesh(build_water_volume_mesh(WATER_RES, span));
        scene.dynamic_meshes.push(water_mesh_id);
        let water_mat = make_mat(None, None, 1.0, [1.0, 1.0], 0.028, 0.0)
            .with_tint([0.97, 0.995, 1.0])
            .with_transmission(0.96)
            .with_ior(1.333)
            .with_attenuation([0.86, 0.97, 0.99], 1.6)
            .with_dispersion(0.0031);
        let water_node = scene.add_node(water_mesh_id, Mat4::IDENTITY, water_mat);

        let camera = OrbitCamera {
            target: Vec3::new(0.0, -0.26, 0.0),
            yaw: 0.58,
            pitch: 0.72,
            distance: 2.68,
            fov_y: 44f64.to_radians(),
            near: 0.08,
            far: 60.0,
            min_pitch: 0.14,
            max_pitch: 1.48,
            min_distance: 1.35,
            max_distance: 7.5,
        };

        let mut this = CausticsScene {
            span,
            depth,
            sun_alt_deg,
            sun_az_deg,
            dispersion_scale: 1.0,
            basin: BasinKind::Pool,
            sky_version: 0,
            camera,
            lens: CausticsLens::default(),
            scene,
            buf: FrameBuf::new(),
            cmds: CommandBuffer::new(),
            floor_tex_id,
            wall_tex_id,
            water_mesh_id,
            water_node,
            floor_node,
            pool_wall_nodes,
            pool_coping_nodes,
            pool_ladder_nodes,
            creek_stone_nodes,
            creek_bank_nodes,
            pool_floor_base,
            creek_floor_base,
            tex_w: nx,
            tex_h: ny,
            srgb_lut: SrgbLut::new(),
            last_baked_key: None,
            texture_bake_count: 0,
        };
        this.sync_basin_geometry(depth);
        this.update_lighting(sun_alt_deg, sun_az_deg);
        let mut look = Look::teaching(
            LookFlags::ALL
                .without_taa()
                .without_auto_exposure()
                .without_dynamic_resolution()
                .without_probes(),
        );
        look.post.bloom = 0.14;
        look.post.glow = 1.0;
        look.apply_to_scene(&mut this.scene);
        this
    }

    /// Updates floor, wall, and creek-cobble node transforms for the current depth.
    pub(super) fn sync_basin_geometry(&mut self, depth: f64) {
        let half = self.span * 0.5;
        let wall_h = depth + COPING_HEIGHT;
        let wall_cy = COPING_HEIGHT - wall_h * 0.5;

        self.scene.nodes[self.floor_node.0].transform =
            Mat4::translation(Vec3::new(0.0, -depth, 0.0));
        let wall_scale = Vec3::new(self.span, wall_h, 1.0);
        self.scene.nodes[self.pool_wall_nodes[0].0].transform =
            trs_yaw(Vec3::new(0.0, wall_cy, -half), 0.0, wall_scale);
        self.scene.nodes[self.pool_wall_nodes[1].0].transform = trs_yaw(
            Vec3::new(0.0, wall_cy, half),
            core::f64::consts::PI,
            wall_scale,
        );
        self.scene.nodes[self.pool_wall_nodes[2].0].transform = trs_yaw(
            Vec3::new(-half, wall_cy, 0.0),
            core::f64::consts::FRAC_PI_2,
            wall_scale,
        );
        self.scene.nodes[self.pool_wall_nodes[3].0].transform = trs_yaw(
            Vec3::new(half, wall_cy, 0.0),
            -core::f64::consts::FRAC_PI_2,
            wall_scale,
        );

        for &(node, rx, rz, sx, sy, sz, yaw, _) in &self.creek_stone_nodes {
            self.scene.nodes[node.0].transform = trs_yaw(
                Vec3::new(rx, -depth + sy * 0.42, rz),
                yaw,
                Vec3::new(sx, sy, sz),
            );
        }
        self.camera.target = Vec3::new(0.0, -(depth * 0.28).min(0.42), 0.0);
    }
}
