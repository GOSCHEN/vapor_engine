//! Placeholder WebGPU backend. Implements the `Backend` trait but every entry
//! point returns `Err` until the `web-sys` WebGPU bindings stabilise. Lives
//! behind the `webgpu` cargo feature; the lib still compiles without it.

use web_sys::HtmlCanvasElement;

use super::{Backend, MeshHandle, ShadowSettings, TextureHandle};
use crate::camera::PerspectiveCamera;
use crate::material::Material;
use crate::mesh::Mesh;
use crate::scene::Scene;
use crate::texture::TextureData;

pub struct WebGpuBackend {
    _canvas: HtmlCanvasElement,
    settings: ShadowSettings,
    clear_color: [f32; 4],
}

impl WebGpuBackend {
    pub fn new(canvas: HtmlCanvasElement) -> Result<Self, String> {
        // Real path: navigator.gpu → request_adapter → request_device → configure context.
        // Skipped until web-sys ships stable WebGPU bindings; until then, callers should
        // detect this and fall back to `WebGl2Backend::new`.
        Err("WebGPU backend not implemented".to_string()).map(|()| Self {
            _canvas: canvas,
            settings: ShadowSettings::default(),
            clear_color: [0.0; 4],
        })
    }
}

impl Backend for WebGpuBackend {
    fn name(&self) -> &'static str {
        "webgpu"
    }
    fn resize(&mut self, _w: i32, _h: i32, _camera: &mut PerspectiveCamera) {}
    fn upload_mesh(&mut self, _mesh: &Mesh) -> Result<MeshHandle, String> {
        Err("webgpu upload_mesh not implemented".into())
    }
    fn upload_texture(&mut self, _tex: &TextureData) -> Result<TextureHandle, String> {
        Err("webgpu upload_texture not implemented".into())
    }
    fn set_clear_color(&mut self, color: [f32; 4]) {
        self.clear_color = color;
    }
    fn set_shadow_settings(&mut self, settings: ShadowSettings) {
        self.settings = settings;
    }
    fn render(
        &mut self,
        _scene: &Scene,
        _camera: &PerspectiveCamera,
        _materials: &[Material],
    ) -> Result<(), String> {
        Err("webgpu render not implemented".into())
    }
}
