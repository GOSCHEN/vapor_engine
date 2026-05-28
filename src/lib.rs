//! Vapor — tiny 3D engine in Rust targeting browsers via WebAssembly.
//!
//! The public surface for JS is the [`Engine`] struct in this file. Pure-Rust
//! users can pull modules directly (e.g. `vapor::mesh::cube`,
//! `vapor::camera::Camera`).

pub mod backend;
pub mod camera;
pub mod gltf;
pub mod input;
pub mod material;
pub mod math;
pub mod mesh;
pub mod picking;
pub mod scene;
pub mod shader;
pub mod texture;
pub mod transform;

use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use crate::backend::{webgl2::WebGl2Backend, Backend, ShadowSettings};
use crate::camera::Camera;
use crate::input::{InputState, PointerKind};
use crate::material::Material;
use crate::math::{Quat, Vec3};
use crate::mesh::{cube, plane, quad, sphere, Mesh};
use crate::scene::Scene;
use crate::texture::TextureData;
use crate::transform::Transform;

#[wasm_bindgen(start)]
pub fn _start() {
    #[cfg(feature = "panic-hook")]
    console_error_panic_hook::set_once();
}

#[wasm_bindgen]
pub struct Engine {
    backend: Box<dyn Backend>,
    canvas: HtmlCanvasElement,
    canvas_w: f32,
    canvas_h: f32,
    cpu_meshes: Vec<Mesh>,
    materials: Vec<Material>,
    texture_count: usize,
    scene: Scene,
    camera: Camera,
    input: InputState,
    time: f32,
    shadow_settings: ShadowSettings,
    orbit_enabled: bool,
    orbit_radius: f32,
    orbit_height: f32,
    orbit_speed: f32,
}

#[wasm_bindgen]
impl Engine {
    /// Look up `<canvas id="…">` and bind the requested backend ("webgl2" or "webgpu").
    #[wasm_bindgen(constructor)]
    pub fn new(canvas_id: &str, backend_name: Option<String>) -> Result<Engine, JsValue> {
        #[cfg(feature = "panic-hook")]
        console_error_panic_hook::set_once();

        let window = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
        let document = window
            .document()
            .ok_or_else(|| JsValue::from_str("no document"))?;
        let element = document
            .get_element_by_id(canvas_id)
            .ok_or_else(|| JsValue::from_str(&format!("no element #{canvas_id}")))?;
        let canvas: HtmlCanvasElement = element
            .dyn_into()
            .map_err(|_| JsValue::from_str("element is not a canvas"))?;

        let backend: Box<dyn Backend> = match backend_name.as_deref().unwrap_or("webgl2") {
            "webgl2" => Box::new(WebGl2Backend::new(canvas.clone()).map_err(js_err)?),
            #[cfg(feature = "webgpu")]
            "webgpu" => Box::new(
                crate::backend::webgpu::WebGpuBackend::new(canvas.clone()).map_err(js_err)?,
            ),
            other => return Err(JsValue::from_str(&format!("unknown backend '{other}'"))),
        };

        let w = canvas.width().max(1) as f32;
        let h = canvas.height().max(1) as f32;

        Ok(Engine {
            backend,
            canvas,
            canvas_w: w,
            canvas_h: h,
            cpu_meshes: Vec::new(),
            materials: Vec::new(),
            texture_count: 0,
            scene: Scene::default(),
            camera: Camera::default(),
            input: InputState::default(),
            time: 0.0,
            shadow_settings: ShadowSettings::default(),
            orbit_enabled: true,
            orbit_radius: 4.5,
            orbit_height: 1.8,
            orbit_speed: 0.25,
        })
    }

    pub fn backend_name(&self) -> String {
        self.backend.name().to_string()
    }

    /// Sync viewport and camera aspect to the canvas' current backing size.
    pub fn resize(&mut self) {
        let w = self.canvas.width().max(1) as i32;
        let h = self.canvas.height().max(1) as i32;
        self.canvas_w = w as f32;
        self.canvas_h = h as f32;
        self.backend.resize(w, h, &mut self.camera);
    }

    pub fn render(&mut self, dt: f32) -> Result<(), JsValue> {
        self.time += dt;

        if self.orbit_enabled {
            let t = self.time * self.orbit_speed;
            self.camera.position = Vec3::new(
                self.orbit_radius * t.cos(),
                self.orbit_height,
                self.orbit_radius * t.sin(),
            );
            self.camera.target = Vec3::ZERO;
        }

        self.backend
            .render(&self.scene, &self.camera, &self.materials)
            .map_err(js_err)?;
        self.input.end_frame();
        Ok(())
    }

    pub fn set_clear_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.backend.set_clear_color([r, g, b, a]);
    }

    pub fn set_light_direction(&mut self, x: f32, y: f32, z: f32) {
        let v = Vec3::new(x, y, z);
        self.scene.light.direction = v.try_normalize().unwrap_or(Vec3::NEG_Y);
    }

    pub fn set_light_color(&mut self, r: f32, g: f32, b: f32, intensity: f32) {
        self.scene.light.color = Vec3::new(r, g, b);
        self.scene.light.intensity = intensity;
    }

    pub fn enable_shadows(&mut self, enabled: bool) {
        self.shadow_settings.enabled = enabled;
        self.backend.set_shadow_settings(self.shadow_settings);
    }

    pub fn set_shadow_map_size(&mut self, size: u32) {
        self.shadow_settings.map_size = size.max(64);
        self.backend.set_shadow_settings(self.shadow_settings);
    }

    pub fn set_shadow_extent(&mut self, half_size: f32, z_near: f32, z_far: f32) {
        self.shadow_settings.ortho_half_size = half_size.max(0.1);
        self.shadow_settings.z_near = z_near.max(0.001);
        self.shadow_settings.z_far = z_far.max(self.shadow_settings.z_near + 0.1);
        self.backend.set_shadow_settings(self.shadow_settings);
    }

    pub fn add_cube_mesh(&mut self) -> Result<usize, JsValue> {
        self.add_mesh(cube())
    }

    pub fn add_sphere_mesh(&mut self, segments: u32) -> Result<usize, JsValue> {
        self.add_mesh(sphere(segments))
    }

    pub fn add_plane_mesh(&mut self, size: f32) -> Result<usize, JsValue> {
        self.add_mesh(plane(size))
    }

    /// 2D quad in the XY plane facing +Z, centered at origin, side length 1.
    pub fn add_quad_mesh(&mut self) -> Result<usize, JsValue> {
        self.add_mesh(quad())
    }

    fn add_mesh(&mut self, mesh: Mesh) -> Result<usize, JsValue> {
        let handle = self.backend.upload_mesh(&mesh).map_err(js_err)?;
        self.cpu_meshes.push(mesh);
        Ok(handle.0)
    }

    /// Upload RGBA8 pixels (length == w*h*4). Returns texture index.
    pub fn add_texture_rgba(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<usize, JsValue> {
        let data = TextureData::new(width, height, rgba.to_vec()).map_err(js_err)?;
        let h = self.backend.upload_texture(&data).map_err(js_err)?;
        self.texture_count += 1;
        Ok(h.0)
    }

    /// Built-in 2-colour checkerboard for testing.
    pub fn add_checkerboard_texture(&mut self, tiles: u32) -> Result<usize, JsValue> {
        let data = TextureData::checkerboard([220, 220, 230, 255], [40, 40, 55, 255], tiles);
        let h = self.backend.upload_texture(&data).map_err(js_err)?;
        self.texture_count += 1;
        Ok(h.0)
    }

    /// `texture_index < 0` means "no texture, use base_color only".
    pub fn add_material(
        &mut self,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
        texture_index: i32,
    ) -> usize {
        let texture = if texture_index >= 0 {
            Some(texture_index as usize)
        } else {
            None
        };
        self.materials.push(Material {
            base_color: [r, g, b, a],
            texture,
            ..Material::default()
        });
        self.materials.len() - 1
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_node(
        &mut self,
        mesh: usize,
        material: usize,
        tx: f32,
        ty: f32,
        tz: f32,
        sx: f32,
        sy: f32,
        sz: f32,
        qx: f32,
        qy: f32,
        qz: f32,
        qw: f32,
    ) -> u32 {
        let transform = Transform {
            translation: Vec3::new(tx, ty, tz),
            rotation: Quat::from_xyzw(qx, qy, qz, qw),
            scale: Vec3::new(sx, sy, sz),
        };
        self.scene.add(mesh, material, transform)
    }

    /// Shortcut for 2D rendering: place a quad at world-space `(x, y)` sized
    /// `(w, h)` with `z=0`. Shadows are disabled on the resulting node since
    /// they're meaningless for 2D content.
    pub fn add_sprite(
        &mut self,
        mesh: usize,
        material: usize,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) -> u32 {
        let id = self.scene.add(
            mesh,
            material,
            Transform {
                translation: Vec3::new(x, y, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::new(w, h, 1.0),
            },
        );
        if let Some(n) = self.scene.find_mut(id) {
            n.cast_shadow = false;
            n.receive_shadow = false;
        }
        id
    }

    pub fn clear_nodes(&mut self) {
        self.scene.clear();
    }

    pub fn set_node_translation(&mut self, id: u32, x: f32, y: f32, z: f32) {
        if let Some(n) = self.scene.find_mut(id) {
            n.transform.translation = Vec3::new(x, y, z);
        }
    }

    pub fn set_node_scale(&mut self, id: u32, x: f32, y: f32, z: f32) {
        if let Some(n) = self.scene.find_mut(id) {
            n.transform.scale = Vec3::new(x, y, z);
        }
    }

    pub fn set_node_rotation_euler(&mut self, id: u32, x: f32, y: f32, z: f32) {
        if let Some(n) = self.scene.find_mut(id) {
            n.transform.rotation = Quat::from_euler(glam::EulerRot::XYZ, x, y, z);
        }
    }

    pub fn set_node_visible(&mut self, id: u32, visible: bool) {
        if let Some(n) = self.scene.find_mut(id) {
            n.visible = visible;
        }
    }

    pub fn set_node_shadow(&mut self, id: u32, cast: bool, receive: bool) {
        if let Some(n) = self.scene.find_mut(id) {
            n.cast_shadow = cast;
            n.receive_shadow = receive;
        }
    }

    /// Parse a GLB blob and upload all primitives. Returns a `Uint32Array` where
    /// every pair is `[mesh_index, material_index]` in primitive order.
    pub fn load_glb(&mut self, bytes: &[u8]) -> Result<js_sys::Uint32Array, JsValue> {
        let data = gltf::parse_glb(bytes).map_err(js_err)?;
        let mut out: Vec<u32> = Vec::with_capacity(data.primitives.len() * 2);
        for prim in data.primitives {
            let mesh_idx = self.add_mesh(prim.mesh)?;
            self.materials.push(prim.material);
            let mat_idx = self.materials.len() - 1;
            out.push(mesh_idx as u32);
            out.push(mat_idx as u32);
        }
        let arr = js_sys::Uint32Array::new_with_length(out.len() as u32);
        arr.copy_from(&out);
        Ok(arr)
    }

    // --- Input ---

    /// kind: 0=move, 1=down, 2=up, 3=wheel. `value` is button index for down/up,
    /// scroll-delta-y for wheel, ignored for move.
    pub fn handle_pointer(&mut self, x: f32, y: f32, kind: u32, value: f32) {
        let pkind = match kind {
            1 => PointerKind::Down,
            2 => PointerKind::Up,
            3 => PointerKind::Wheel,
            _ => PointerKind::Move,
        };
        let canvas_w = self.canvas_w.max(1.0);
        let canvas_h = self.canvas_h.max(1.0);
        if matches!(pkind, PointerKind::Wheel) {
            self.input
                .handle_pointer(x, value, canvas_w, canvas_h, pkind, 0);
        } else {
            self.input
                .handle_pointer(x, y, canvas_w, canvas_h, pkind, value as i32);
        }
    }

    pub fn handle_key(&mut self, code: &str, down: bool) {
        self.input.handle_key(code, down);
    }

    /// Pick the node id under the given CSS pixel coordinate. Returns -1 on miss.
    pub fn pick(&self, x: f32, y: f32) -> i32 {
        let ndc_x = (x / self.canvas_w.max(1.0)) * 2.0 - 1.0;
        let ndc_y = 1.0 - (y / self.canvas_h.max(1.0)) * 2.0;
        let ray = self.camera.ray_from_ndc(ndc_x, ndc_y);
        match picking::pick(&self.scene, &self.cpu_meshes, &ray) {
            Some((id, _)) => id as i32,
            None => -1,
        }
    }

    // --- Camera ---

    pub fn set_camera_position(&mut self, x: f32, y: f32, z: f32) {
        self.camera.position = Vec3::new(x, y, z);
        self.orbit_enabled = false;
    }

    pub fn set_camera_target(&mut self, x: f32, y: f32, z: f32) {
        self.camera.target = Vec3::new(x, y, z);
    }

    pub fn set_camera_fov(&mut self, deg: f32) {
        self.camera.set_fov_deg(deg.clamp(5.0, 170.0));
    }

    /// Switch to 2D mode: orthographic projection with vertical half-height
    /// `half_height` world units, camera fixed looking down -Z at origin.
    /// Shadows are auto-disabled (directional shadow map is meaningless here).
    pub fn use_2d_camera(&mut self, half_height: f32) {
        self.camera = Camera::orthographic_2d(half_height.max(0.001));
        self.orbit_enabled = false;
        self.shadow_settings.enabled = false;
        self.backend.set_shadow_settings(self.shadow_settings);
        let w = self.canvas_w.max(1.0);
        let h = self.canvas_h.max(1.0);
        self.camera.set_aspect(w, h);
    }

    /// Switch to 3D mode: perspective projection with the given vertical FOV.
    pub fn use_3d_camera(&mut self, fov_deg: f32) {
        self.camera = Camera::perspective(fov_deg.clamp(5.0, 170.0));
        let w = self.canvas_w.max(1.0);
        let h = self.canvas_h.max(1.0);
        self.camera.set_aspect(w, h);
    }

    pub fn enable_orbit(&mut self, enabled: bool) {
        self.orbit_enabled = enabled;
    }

    pub fn set_orbit(&mut self, radius: f32, height: f32, speed: f32) {
        self.orbit_radius = radius;
        self.orbit_height = height;
        self.orbit_speed = speed;
    }

    pub fn pointer_x(&self) -> f32 {
        self.input.pointer.x
    }
    pub fn pointer_y(&self) -> f32 {
        self.input.pointer.y
    }
    pub fn pointer_button(&self, btn: u8) -> bool {
        self.input.button_down(btn)
    }
    pub fn key_down(&self, code: &str) -> bool {
        self.input.is_down(code)
    }
}

// --- Accessors used by downstream crates building higher-level layers
// (e.g. `vapor_game_engine`'s `Game` runtime). These exist because the
// renderer state is otherwise private; expose what an outer event loop needs
// to drive `Engine` from Rust without going through the JS bridge.

impl Engine {
    pub fn input(&self) -> &InputState {
        &self.input
    }

    pub fn camera(&self) -> &Camera {
        &self.camera
    }

    pub fn camera_mut(&mut self) -> &mut Camera {
        &mut self.camera
    }

    pub fn canvas_size(&self) -> (f32, f32) {
        (self.canvas_w, self.canvas_h)
    }

    pub fn disable_orbit(&mut self) {
        self.orbit_enabled = false;
    }
}

fn js_err<E: std::fmt::Display>(e: E) -> JsValue {
    JsValue::from_str(&e.to_string())
}
