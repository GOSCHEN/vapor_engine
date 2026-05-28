//! WebGL2 backend. Provides instanced forward rendering with a directional
//! depth-only shadow pre-pass and 2D base-color textures.

use js_sys::{Array, Float32Array, Uint32Array, Uint8Array};
use wasm_bindgen::JsCast;
use web_sys::{
    HtmlCanvasElement, WebGl2RenderingContext as Gl, WebGlBuffer, WebGlFramebuffer, WebGlProgram,
    WebGlShader, WebGlTexture, WebGlUniformLocation, WebGlVertexArrayObject,
};

use super::{Backend, MeshHandle, ShadowSettings, TextureHandle};
use crate::camera::PerspectiveCamera;
use crate::material::Material;
use crate::math::{Mat4, Vec3};
use crate::mesh::Mesh;
use crate::scene::Scene;
use crate::shader::{DEPTH_FRAG_SRC, DEPTH_VERT_SRC, FRAG_SRC, VERT_SRC};
use crate::texture::TextureData;

const INSTANCE_STRIDE_FLOATS: usize = 20; // 16 mat4 + 4 rgba
const INSTANCE_STRIDE_BYTES: i32 = (INSTANCE_STRIDE_FLOATS * 4) as i32;

struct GpuMesh {
    vao: WebGlVertexArrayObject,
    _vbo: WebGlBuffer,
    _ibo: WebGlBuffer,
    instance_vbo: WebGlBuffer,
    instance_capacity: usize,
    index_count: i32,
}

struct MainProg {
    program: WebGlProgram,
    u_view_proj: WebGlUniformLocation,
    u_light_view_proj: WebGlUniformLocation,
    u_base_color: WebGlUniformLocation,
    u_light_dir: WebGlUniformLocation,
    u_light_color: WebGlUniformLocation,
    u_light_intensity: WebGlUniformLocation,
    u_camera_pos: WebGlUniformLocation,
    u_use_texture: WebGlUniformLocation,
    u_shadows_enabled: WebGlUniformLocation,
    u_base_tex: WebGlUniformLocation,
    u_shadow_tex: WebGlUniformLocation,
}

struct DepthProg {
    program: WebGlProgram,
    u_light_view_proj: WebGlUniformLocation,
}

struct ShadowFbo {
    fbo: WebGlFramebuffer,
    depth_tex: WebGlTexture,
    size: u32,
}

pub struct WebGl2Backend {
    gl: Gl,
    canvas: HtmlCanvasElement,
    main: MainProg,
    depth: DepthProg,
    meshes: Vec<GpuMesh>,
    textures: Vec<WebGlTexture>,
    default_white: WebGlTexture,
    shadow: Option<ShadowFbo>,
    settings: ShadowSettings,
    clear_color: [f32; 4],
    instance_scratch: Vec<f32>,
}

impl WebGl2Backend {
    pub fn new(canvas: HtmlCanvasElement) -> Result<Self, String> {
        let gl = canvas
            .get_context("webgl2")
            .map_err(|_| "get_context threw")?
            .ok_or("WebGL2 unsupported")?
            .dyn_into::<Gl>()
            .map_err(|_| "context cast failed")?;

        let main = compile_main(&gl)?;
        let depth = compile_depth(&gl)?;

        gl.enable(Gl::DEPTH_TEST);
        gl.depth_func(Gl::LESS);
        gl.enable(Gl::CULL_FACE);
        gl.cull_face(Gl::BACK);
        gl.front_face(Gl::CCW);

        let default_white = create_solid_texture(&gl, [255, 255, 255, 255])?;

        let mut backend = Self {
            gl,
            canvas,
            main,
            depth,
            meshes: Vec::new(),
            textures: Vec::new(),
            default_white,
            shadow: None,
            settings: ShadowSettings::default(),
            clear_color: [0.05, 0.06, 0.09, 1.0],
            instance_scratch: Vec::new(),
        };
        backend.rebuild_shadow_fbo()?;
        Ok(backend)
    }

    /// Always allocates a depth texture + FBO, even when shadows are disabled, because the
    /// fragment shader binds `sampler2DShadow` regardless and an unbound depth-compare sampler
    /// makes the program incomplete for drawing. The `enabled` flag only gates the depth pass.
    fn rebuild_shadow_fbo(&mut self) -> Result<(), String> {
        if let Some(prev) = self.shadow.take() {
            self.gl.delete_framebuffer(Some(&prev.fbo));
            self.gl.delete_texture(Some(&prev.depth_tex));
        }
        let gl = &self.gl;
        let size = self.settings.map_size.max(64);
        let depth_tex = gl.create_texture().ok_or("shadow create_texture")?;
        gl.bind_texture(Gl::TEXTURE_2D, Some(&depth_tex));
        gl.tex_storage_2d(Gl::TEXTURE_2D, 1, Gl::DEPTH_COMPONENT24, size as i32, size as i32);
        gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_MIN_FILTER, Gl::LINEAR as i32);
        gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_MAG_FILTER, Gl::LINEAR as i32);
        gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_WRAP_S, Gl::CLAMP_TO_EDGE as i32);
        gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_WRAP_T, Gl::CLAMP_TO_EDGE as i32);
        gl.tex_parameteri(
            Gl::TEXTURE_2D,
            Gl::TEXTURE_COMPARE_MODE,
            Gl::COMPARE_REF_TO_TEXTURE as i32,
        );
        gl.tex_parameteri(
            Gl::TEXTURE_2D,
            Gl::TEXTURE_COMPARE_FUNC,
            Gl::LEQUAL as i32,
        );

        let fbo = gl.create_framebuffer().ok_or("shadow create_framebuffer")?;
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&fbo));
        gl.framebuffer_texture_2d(
            Gl::FRAMEBUFFER,
            Gl::DEPTH_ATTACHMENT,
            Gl::TEXTURE_2D,
            Some(&depth_tex),
            0,
        );
        let none_buffers = Array::new();
        none_buffers.push(&wasm_bindgen::JsValue::from_f64(Gl::NONE as f64));
        gl.draw_buffers(&none_buffers);
        gl.read_buffer(Gl::NONE);

        let status = gl.check_framebuffer_status(Gl::FRAMEBUFFER);
        gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        if status != Gl::FRAMEBUFFER_COMPLETE {
            return Err(format!("shadow FBO incomplete: 0x{:x}", status));
        }
        self.shadow = Some(ShadowFbo {
            fbo,
            depth_tex,
            size,
        });
        Ok(())
    }

    fn compute_light_view_proj(&self, scene: &Scene) -> Mat4 {
        let dir = scene.light.direction.normalize();
        let half = self.settings.ortho_half_size;
        let center = Vec3::ZERO;
        let distance = (self.settings.z_far + self.settings.z_near) * 0.5;
        let eye = center - dir * distance;
        let up = if dir.y.abs() > 0.95 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        let view = Mat4::look_at_rh(eye, center, up);
        let proj = Mat4::orthographic_rh_gl(
            -half,
            half,
            -half,
            half,
            self.settings.z_near,
            self.settings.z_far,
        );
        proj * view
    }

    /// Group nodes by (mesh, texture) and pack instance data into `instance_scratch`.
    /// Returned ranges are in instance units (one instance = INSTANCE_STRIDE_FLOATS floats).
    fn build_batches(
        &mut self,
        scene: &Scene,
        materials: &[Material],
    ) -> Vec<(usize, Option<usize>, std::ops::Range<usize>, bool)> {
        struct Entry {
            mesh: usize,
            tex: Option<usize>,
            matrix: [f32; 16],
            color: [f32; 4],
            cast: bool,
        }

        let mut entries: Vec<Entry> = scene
            .nodes
            .iter()
            .filter_map(|node| {
                if !node.visible || node.mesh_index >= self.meshes.len() {
                    return None;
                }
                let mat = materials
                    .get(node.material_index)
                    .copied()
                    .unwrap_or_default();
                Some(Entry {
                    mesh: node.mesh_index,
                    tex: mat.texture,
                    matrix: node.transform.matrix().to_cols_array(),
                    color: mat.base_color,
                    cast: node.cast_shadow,
                })
            })
            .collect();
        entries.sort_by_key(|e| (e.mesh, e.tex.map(|i| i as i64).unwrap_or(-1)));

        self.instance_scratch.clear();
        let mut batches: Vec<(usize, Option<usize>, std::ops::Range<usize>, bool)> = Vec::new();
        let mut cur_key: Option<(usize, Option<usize>)> = None;
        let mut cur_start = 0;
        let mut cur_cast = false;
        for entry in &entries {
            let key = (entry.mesh, entry.tex);
            if cur_key != Some(key) {
                if let Some((m, t)) = cur_key {
                    let end = self.instance_scratch.len() / INSTANCE_STRIDE_FLOATS;
                    batches.push((m, t, cur_start..end, cur_cast));
                }
                cur_key = Some(key);
                cur_start = self.instance_scratch.len() / INSTANCE_STRIDE_FLOATS;
                cur_cast = false;
            }
            self.instance_scratch.extend_from_slice(&entry.matrix);
            self.instance_scratch.extend_from_slice(&entry.color);
            cur_cast |= entry.cast;
        }
        if let Some((m, t)) = cur_key {
            let end = self.instance_scratch.len() / INSTANCE_STRIDE_FLOATS;
            batches.push((m, t, cur_start..end, cur_cast));
        }
        batches
    }
}

impl Backend for WebGl2Backend {
    fn name(&self) -> &'static str {
        "webgl2"
    }

    fn resize(&mut self, w: i32, h: i32, camera: &mut PerspectiveCamera) {
        self.gl.viewport(0, 0, w, h);
        camera.set_aspect(w as f32, h as f32);
    }

    fn upload_mesh(&mut self, mesh: &Mesh) -> Result<MeshHandle, String> {
        let gl = &self.gl;
        let vao = gl.create_vertex_array().ok_or("create_vertex_array")?;
        let vbo = gl.create_buffer().ok_or("create vbo")?;
        let ibo = gl.create_buffer().ok_or("create ibo")?;
        let instance_vbo = gl.create_buffer().ok_or("create instance vbo")?;

        gl.bind_vertex_array(Some(&vao));

        gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&vbo));
        let vbytes = mesh.vertex_bytes();
        let v_view = unsafe { Uint8Array::view(vbytes) };
        gl.buffer_data_with_array_buffer_view(Gl::ARRAY_BUFFER, &v_view, Gl::STATIC_DRAW);

        let stride = std::mem::size_of::<crate::mesh::Vertex>() as i32;
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_with_i32(0, 3, Gl::FLOAT, false, stride, 0);
        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_with_i32(1, 3, Gl::FLOAT, false, stride, 12);
        gl.enable_vertex_attrib_array(2);
        gl.vertex_attrib_pointer_with_i32(2, 2, Gl::FLOAT, false, stride, 24);

        gl.bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, Some(&ibo));
        let i_view = unsafe { Uint32Array::view(&mesh.indices) };
        gl.buffer_data_with_array_buffer_view(Gl::ELEMENT_ARRAY_BUFFER, &i_view, Gl::STATIC_DRAW);

        // Instance attribs (locs 3..=7). Buffer empty for now; data uploaded each frame.
        gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&instance_vbo));
        for col in 0..4 {
            let loc = 3 + col as u32;
            gl.enable_vertex_attrib_array(loc);
            gl.vertex_attrib_pointer_with_i32(
                loc,
                4,
                Gl::FLOAT,
                false,
                INSTANCE_STRIDE_BYTES,
                (col * 16) as i32,
            );
            gl.vertex_attrib_divisor(loc, 1);
        }
        gl.enable_vertex_attrib_array(7);
        gl.vertex_attrib_pointer_with_i32(7, 4, Gl::FLOAT, false, INSTANCE_STRIDE_BYTES, 64);
        gl.vertex_attrib_divisor(7, 1);

        gl.bind_vertex_array(None);
        gl.bind_buffer(Gl::ARRAY_BUFFER, None);
        gl.bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, None);

        self.meshes.push(GpuMesh {
            vao,
            _vbo: vbo,
            _ibo: ibo,
            instance_vbo,
            instance_capacity: 0,
            index_count: mesh.index_count(),
        });
        Ok(MeshHandle(self.meshes.len() - 1))
    }

    fn upload_texture(&mut self, tex: &TextureData) -> Result<TextureHandle, String> {
        let gl = &self.gl;
        let texture = gl.create_texture().ok_or("create_texture")?;
        gl.bind_texture(Gl::TEXTURE_2D, Some(&texture));
        let internal = if tex.srgb {
            Gl::SRGB8_ALPHA8 as i32
        } else {
            Gl::RGBA8 as i32
        };
        let pixels = unsafe { Uint8Array::view(&tex.rgba) };
        gl.tex_image_2d_with_i32_and_i32_and_i32_and_format_and_type_and_opt_array_buffer_view(
            Gl::TEXTURE_2D,
            0,
            internal,
            tex.width as i32,
            tex.height as i32,
            0,
            Gl::RGBA,
            Gl::UNSIGNED_BYTE,
            Some(&pixels),
        )
        .map_err(|e| format!("tex_image_2d: {:?}", e))?;
        if tex.mipmaps {
            gl.generate_mipmap(Gl::TEXTURE_2D);
            gl.tex_parameteri(
                Gl::TEXTURE_2D,
                Gl::TEXTURE_MIN_FILTER,
                Gl::LINEAR_MIPMAP_LINEAR as i32,
            );
        } else {
            gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_MIN_FILTER, Gl::LINEAR as i32);
        }
        gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_MAG_FILTER, Gl::LINEAR as i32);
        gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_WRAP_S, Gl::REPEAT as i32);
        gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_WRAP_T, Gl::REPEAT as i32);

        self.textures.push(texture);
        Ok(TextureHandle(self.textures.len() - 1))
    }

    fn set_clear_color(&mut self, color: [f32; 4]) {
        self.clear_color = color;
    }

    fn set_shadow_settings(&mut self, settings: ShadowSettings) {
        let needs_rebuild =
            self.settings.map_size != settings.map_size || self.shadow.is_none();
        self.settings = settings;
        if needs_rebuild {
            let _ = self.rebuild_shadow_fbo();
        }
    }

    fn render(
        &mut self,
        scene: &Scene,
        camera: &PerspectiveCamera,
        materials: &[Material],
    ) -> Result<(), String> {
        let batches = self.build_batches(scene, materials);
        let light_vp = self.compute_light_view_proj(scene);

        // Upload all instance data once per mesh (concatenated, then sliced via baseInstance not
        // available in WebGL2 — we instead split per-mesh buffers).
        // Simpler: upload per-batch contents into that mesh's instance_vbo, since each batch maps
        // to one (mesh, texture) pair. If the same mesh appears in multiple batches we still upload
        // per-batch which is fine because we draw immediately between uploads.

        let gl = self.gl.clone();

        // --- Depth pass ---
        let shadow_enabled = self.settings.enabled && self.shadow.is_some();
        // Always bind unit 1 so the sampler2DShadow has a valid backing texture.
        if let Some(shadow) = self.shadow.as_ref() {
            gl.active_texture(Gl::TEXTURE1);
            gl.bind_texture(Gl::TEXTURE_2D, Some(&shadow.depth_tex));
        }
        if shadow_enabled {
            let shadow = self.shadow.as_ref().unwrap();
            gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&shadow.fbo));
            gl.viewport(0, 0, shadow.size as i32, shadow.size as i32);
            gl.clear(Gl::DEPTH_BUFFER_BIT);
            gl.use_program(Some(&self.depth.program));
            upload_mat4(&gl, &self.depth.u_light_view_proj, &light_vp);
            gl.enable(Gl::POLYGON_OFFSET_FILL);
            gl.polygon_offset(1.5, 4.0);
            for batch in &batches {
                if !batch.3 {
                    continue;
                }
                self.draw_batch(batch);
            }
            gl.disable(Gl::POLYGON_OFFSET_FILL);
            gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        }

        // --- Main pass ---
        let cw = self.canvas.width() as i32;
        let ch = self.canvas.height() as i32;
        gl.viewport(0, 0, cw, ch);
        let [r, g, b, a] = self.clear_color;
        gl.clear_color(r, g, b, a);
        gl.clear(Gl::COLOR_BUFFER_BIT | Gl::DEPTH_BUFFER_BIT);

        gl.use_program(Some(&self.main.program));
        upload_mat4(&gl, &self.main.u_view_proj, &camera.view_proj());
        upload_mat4(&gl, &self.main.u_light_view_proj, &light_vp);
        gl.uniform4f(Some(&self.main.u_base_color), 1.0, 1.0, 1.0, 1.0);
        upload_vec3(&gl, &self.main.u_light_dir, scene.light.direction);
        upload_vec3(&gl, &self.main.u_light_color, scene.light.color);
        gl.uniform1f(Some(&self.main.u_light_intensity), scene.light.intensity);
        upload_vec3(&gl, &self.main.u_camera_pos, camera.position);
        gl.uniform1f(
            Some(&self.main.u_shadows_enabled),
            if shadow_enabled { 1.0 } else { 0.0 },
        );
        gl.uniform1i(Some(&self.main.u_base_tex), 0);
        gl.uniform1i(Some(&self.main.u_shadow_tex), 1);

        for batch in &batches {
            // Texture binding (slot 0).
            gl.active_texture(Gl::TEXTURE0);
            let tex_ref = batch
                .1
                .and_then(|i| self.textures.get(i))
                .unwrap_or(&self.default_white);
            gl.bind_texture(Gl::TEXTURE_2D, Some(tex_ref));
            gl.uniform1f(
                Some(&self.main.u_use_texture),
                if batch.1.is_some() { 1.0 } else { 0.0 },
            );
            self.draw_batch(batch);
        }

        gl.bind_vertex_array(None);
        Ok(())
    }
}

impl WebGl2Backend {
    fn draw_batch(
        &mut self,
        batch: &(usize, Option<usize>, std::ops::Range<usize>, bool),
    ) {
        let (mesh_idx, _tex, range, _caster) = batch;
        let count = range.end - range.start;
        if count == 0 {
            return;
        }
        let mesh = &mut self.meshes[*mesh_idx];
        let start_float = range.start * INSTANCE_STRIDE_FLOATS;
        let end_float = range.end * INSTANCE_STRIDE_FLOATS;
        let slice = &self.instance_scratch[start_float..end_float];

        self.gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&mesh.instance_vbo));
        // Orphan + re-upload. If capacity is enough we could buffer_sub_data, but simpler to
        // resize when growing only.
        let needed_bytes = slice.len() * 4;
        if count > mesh.instance_capacity {
            let view = unsafe { Float32Array::view(slice) };
            self.gl
                .buffer_data_with_array_buffer_view(Gl::ARRAY_BUFFER, &view, Gl::DYNAMIC_DRAW);
            mesh.instance_capacity = count;
        } else {
            let view = unsafe { Float32Array::view(slice) };
            self.gl.buffer_sub_data_with_i32_and_array_buffer_view(
                Gl::ARRAY_BUFFER,
                0,
                &view,
            );
            let _ = needed_bytes;
        }

        self.gl.bind_vertex_array(Some(&mesh.vao));
        self.gl.draw_elements_instanced_with_i32(
            Gl::TRIANGLES,
            mesh.index_count,
            Gl::UNSIGNED_INT,
            0,
            count as i32,
        );
    }
}

fn compile_main(gl: &Gl) -> Result<MainProg, String> {
    let vs = compile_shader(gl, Gl::VERTEX_SHADER, VERT_SRC)?;
    let fs = compile_shader(gl, Gl::FRAGMENT_SHADER, FRAG_SRC)?;
    let program = link_program(gl, &vs, &fs)?;
    Ok(MainProg {
        u_view_proj: uniform(gl, &program, "u_view_proj")?,
        u_light_view_proj: uniform(gl, &program, "u_light_view_proj")?,
        u_base_color: uniform(gl, &program, "u_base_color")?,
        u_light_dir: uniform(gl, &program, "u_light_dir")?,
        u_light_color: uniform(gl, &program, "u_light_color")?,
        u_light_intensity: uniform(gl, &program, "u_light_intensity")?,
        u_camera_pos: uniform(gl, &program, "u_camera_pos")?,
        u_use_texture: uniform(gl, &program, "u_use_texture")?,
        u_shadows_enabled: uniform(gl, &program, "u_shadows_enabled")?,
        u_base_tex: uniform(gl, &program, "u_base_tex")?,
        u_shadow_tex: uniform(gl, &program, "u_shadow_tex")?,
        program,
    })
}

fn compile_depth(gl: &Gl) -> Result<DepthProg, String> {
    let vs = compile_shader(gl, Gl::VERTEX_SHADER, DEPTH_VERT_SRC)?;
    let fs = compile_shader(gl, Gl::FRAGMENT_SHADER, DEPTH_FRAG_SRC)?;
    let program = link_program(gl, &vs, &fs)?;
    Ok(DepthProg {
        u_light_view_proj: uniform(gl, &program, "u_light_view_proj")?,
        program,
    })
}

fn create_solid_texture(gl: &Gl, rgba: [u8; 4]) -> Result<WebGlTexture, String> {
    let tex = gl.create_texture().ok_or("solid texture")?;
    gl.bind_texture(Gl::TEXTURE_2D, Some(&tex));
    let pixels = Uint8Array::from(&rgba[..]);
    gl.tex_image_2d_with_i32_and_i32_and_i32_and_format_and_type_and_opt_array_buffer_view(
        Gl::TEXTURE_2D,
        0,
        Gl::RGBA8 as i32,
        1,
        1,
        0,
        Gl::RGBA,
        Gl::UNSIGNED_BYTE,
        Some(&pixels),
    )
    .map_err(|e| format!("solid tex_image: {:?}", e))?;
    gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_MIN_FILTER, Gl::NEAREST as i32);
    gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_MAG_FILTER, Gl::NEAREST as i32);
    gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_WRAP_S, Gl::CLAMP_TO_EDGE as i32);
    gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_WRAP_T, Gl::CLAMP_TO_EDGE as i32);
    Ok(tex)
}

fn compile_shader(gl: &Gl, kind: u32, src: &str) -> Result<WebGlShader, String> {
    let shader = gl.create_shader(kind).ok_or("create_shader")?;
    gl.shader_source(&shader, src);
    gl.compile_shader(&shader);
    if gl
        .get_shader_parameter(&shader, Gl::COMPILE_STATUS)
        .as_bool()
        .unwrap_or(false)
    {
        Ok(shader)
    } else {
        Err(gl
            .get_shader_info_log(&shader)
            .unwrap_or_else(|| "unknown shader error".to_string()))
    }
}

fn link_program(gl: &Gl, vs: &WebGlShader, fs: &WebGlShader) -> Result<WebGlProgram, String> {
    let program = gl.create_program().ok_or("create_program")?;
    gl.attach_shader(&program, vs);
    gl.attach_shader(&program, fs);
    gl.link_program(&program);
    if gl
        .get_program_parameter(&program, Gl::LINK_STATUS)
        .as_bool()
        .unwrap_or(false)
    {
        Ok(program)
    } else {
        Err(gl
            .get_program_info_log(&program)
            .unwrap_or_else(|| "unknown link error".to_string()))
    }
}

fn uniform(gl: &Gl, program: &WebGlProgram, name: &str) -> Result<WebGlUniformLocation, String> {
    gl.get_uniform_location(program, name)
        .ok_or_else(|| format!("missing uniform {name}"))
}

fn upload_mat4(gl: &Gl, loc: &WebGlUniformLocation, m: &Mat4) {
    let cols = m.to_cols_array();
    gl.uniform_matrix4fv_with_f32_array(Some(loc), false, &cols);
}

fn upload_vec3(gl: &Gl, loc: &WebGlUniformLocation, v: Vec3) {
    gl.uniform3f(Some(loc), v.x, v.y, v.z);
}
