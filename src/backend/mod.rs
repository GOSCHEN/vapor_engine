//! Render-backend abstraction. `WebGl2Backend` is the production implementation;
//! `WebGpuBackend` is a stub kept behind the `webgpu` cargo feature for forward
//! work — its `render` returns a clear error until the WebGPU bindings stabilise.

use crate::camera::PerspectiveCamera;
use crate::material::Material;
use crate::mesh::Mesh;
use crate::scene::Scene;
use crate::texture::TextureData;

pub mod webgl2;
#[cfg(feature = "webgpu")]
pub mod webgpu;

/// Opaque handle returned by `upload_mesh` — index into backend-owned storage.
#[derive(Clone, Copy, Debug)]
pub struct MeshHandle(pub usize);

/// Opaque handle returned by `upload_texture`.
#[derive(Clone, Copy, Debug)]
pub struct TextureHandle(pub usize);

#[derive(Clone, Copy, Debug)]
pub struct ShadowSettings {
    pub enabled: bool,
    pub map_size: u32,
    pub ortho_half_size: f32,
    pub z_near: f32,
    pub z_far: f32,
}

impl Default for ShadowSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            map_size: 1024,
            ortho_half_size: 8.0,
            z_near: 1.0,
            z_far: 30.0,
        }
    }
}

pub trait Backend {
    fn name(&self) -> &'static str;
    fn resize(&mut self, w: i32, h: i32, camera: &mut PerspectiveCamera);
    fn upload_mesh(&mut self, mesh: &Mesh) -> Result<MeshHandle, String>;
    fn upload_texture(&mut self, tex: &TextureData) -> Result<TextureHandle, String>;
    fn set_clear_color(&mut self, color: [f32; 4]);
    fn set_shadow_settings(&mut self, settings: ShadowSettings);
    fn render(
        &mut self,
        scene: &Scene,
        camera: &PerspectiveCamera,
        materials: &[Material],
    ) -> Result<(), String>;
}
