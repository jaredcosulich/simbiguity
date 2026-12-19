//! Per-frame RGBA8 texture upload tracking for [`super::encode_inner`].

use crate::commands::CommandBuffer;
use crate::scene::{Scene, TextureId};

/// Emits [`crate::Command::UploadTexture`] once per newly registered entry in
/// [`Scene::textures`] when [`Scene::upload_textures_in_frame`] is enabled,
/// updating `sent` so subsequent frames do not re-upload unchanged textures.
/// Resets `sent` to `0` when the flag is disabled or when `scene.textures`
/// shrinks (for example after rebuilding or swapping a scene).
pub(super) fn upload_scene_textures(scene: &Scene, sent: &mut usize, out: &mut CommandBuffer) {
    if !scene.upload_textures_in_frame {
        *sent = 0;
        return;
    }
    if scene.textures.len() < *sent {
        *sent = 0;
    }
    while *sent < scene.textures.len() {
        let id = TextureId(*sent as u32);
        scene.encode_texture_upload(id, out);
        *sent += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Command;
    use crate::scene::Texture;

    fn solid_tex(rgba: [u8; 4], srgb: bool) -> Texture {
        Texture {
            width: 1,
            height: 1,
            pixels: alloc::vec![rgba[0], rgba[1], rgba[2], rgba[3]],
            srgb,
        }
    }

    /// When `upload_textures_in_frame` is `false`, `upload_scene_textures`
    /// emits no commands and resets `sent` to `0` so enabling the flag later
    /// uploads from texture 0.
    #[test]
    fn upload_scene_textures_skips_and_resets_when_disabled() {
        let mut scene = Scene::new();
        scene.add_texture(solid_tex([10, 20, 30, 255], true));
        let mut sent = 3;
        let mut out = CommandBuffer::new();

        upload_scene_textures(&scene, &mut sent, &mut out);

        assert_eq!(sent, 0);
        assert!(CommandBuffer::decode(out.words()).unwrap().is_empty());
    }

    /// With `upload_textures_in_frame` enabled, `upload_scene_textures` emits
    /// each newly added texture once, skips already-sent entries on subsequent
    /// frames, uploads newly appended textures, and resets when the texture
    /// table shrinks.
    #[test]
    fn upload_scene_textures_uploads_new_entries_and_resets_on_shrink() {
        let mut scene = Scene::new();
        scene.upload_textures_in_frame = true;
        scene.add_texture(solid_tex([200, 100, 50, 255], true));
        scene.add_texture(solid_tex([0, 180, 0, 255], false));

        let mut sent = 0;
        let mut out = CommandBuffer::new();
        upload_scene_textures(&scene, &mut sent, &mut out);
        assert_eq!(sent, 2);
        assert_eq!(
            CommandBuffer::decode(out.words()).unwrap(),
            alloc::vec![
                Command::UploadTexture {
                    id: 0,
                    width: 1,
                    height: 1,
                    srgb: true,
                    pixels: alloc::vec![200, 100, 50, 255],
                },
                Command::UploadTexture {
                    id: 1,
                    width: 1,
                    height: 1,
                    srgb: false,
                    pixels: alloc::vec![0, 180, 0, 255],
                },
            ]
        );

        // Repeat call emits nothing while texture count is unchanged.
        out.clear();
        upload_scene_textures(&scene, &mut sent, &mut out);
        assert_eq!(sent, 2);
        assert!(CommandBuffer::decode(out.words()).unwrap().is_empty());

        // Appending one more texture emits only texture 2.
        scene.add_texture(solid_tex([128, 128, 255, 255], false));
        out.clear();
        upload_scene_textures(&scene, &mut sent, &mut out);
        assert_eq!(sent, 3);
        assert_eq!(
            CommandBuffer::decode(out.words()).unwrap(),
            alloc::vec![Command::UploadTexture {
                id: 2,
                width: 1,
                height: 1,
                srgb: false,
                pixels: alloc::vec![128, 128, 255, 255],
            }]
        );

        // Shrinking the texture list resets `sent` and re-uploads from id 0.
        scene.textures.clear();
        scene.add_texture(solid_tex([1, 2, 3, 255], true));
        out.clear();
        upload_scene_textures(&scene, &mut sent, &mut out);
        assert_eq!(sent, 1);
        assert_eq!(
            CommandBuffer::decode(out.words()).unwrap(),
            alloc::vec![Command::UploadTexture {
                id: 0,
                width: 1,
                height: 1,
                srgb: true,
                pixels: alloc::vec![1, 2, 3, 255],
            }]
        );
    }
}
