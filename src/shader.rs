/// Main forward shader. Per-instance model matrix (locs 3-6) and color (loc 7).
/// Samples a 2D base-color texture, blended with `base_color` factor, and projects
/// world position into light space for shadow lookup.
pub const VERT_SRC: &str = r#"#version 300 es
precision highp float;

layout(location = 0) in vec3 a_position;
layout(location = 1) in vec3 a_normal;
layout(location = 2) in vec2 a_uv;
layout(location = 3) in vec4 a_model_c0;
layout(location = 4) in vec4 a_model_c1;
layout(location = 5) in vec4 a_model_c2;
layout(location = 6) in vec4 a_model_c3;
layout(location = 7) in vec4 a_inst_color;

uniform mat4 u_view_proj;
uniform mat4 u_light_view_proj;

out vec3 v_world_pos;
out vec3 v_normal;
out vec2 v_uv;
out vec4 v_inst_color;
out vec4 v_light_space;

void main() {
    mat4 model = mat4(a_model_c0, a_model_c1, a_model_c2, a_model_c3);
    vec4 world = model * vec4(a_position, 1.0);
    v_world_pos = world.xyz;
    // 3x3 inverse-transpose for normals (model has uniform-ish scale in our demos).
    mat3 nm = transpose(inverse(mat3(model)));
    v_normal = normalize(nm * a_normal);
    v_uv = a_uv;
    v_inst_color = a_inst_color;
    v_light_space = u_light_view_proj * world;
    gl_Position = u_view_proj * world;
}
"#;

pub const FRAG_SRC: &str = r#"#version 300 es
precision highp float;
precision highp sampler2DShadow;

in vec3 v_world_pos;
in vec3 v_normal;
in vec2 v_uv;
in vec4 v_inst_color;
in vec4 v_light_space;

uniform vec4 u_base_color;
uniform vec3 u_light_dir;
uniform vec3 u_light_color;
uniform float u_light_intensity;
uniform vec3 u_camera_pos;
uniform float u_use_texture;
uniform float u_shadows_enabled;
uniform sampler2D u_base_tex;
uniform sampler2DShadow u_shadow_tex;

out vec4 frag_color;

float sample_shadow(vec3 ls) {
    // ls already in [0,1]
    if (ls.z > 1.0) return 1.0;
    float bias = 0.0015;
    ls.z -= bias;
    float result = 0.0;
    vec2 texel = 1.0 / vec2(textureSize(u_shadow_tex, 0));
    for (int y = -1; y <= 1; ++y) {
        for (int x = -1; x <= 1; ++x) {
            vec2 off = vec2(float(x), float(y)) * texel;
            result += texture(u_shadow_tex, vec3(ls.xy + off, ls.z));
        }
    }
    return result / 9.0;
}

void main() {
    vec3 n = normalize(v_normal);
    vec3 l = normalize(-u_light_dir);
    vec3 v = normalize(u_camera_pos - v_world_pos);
    vec3 h = normalize(l + v);

    vec4 tex = mix(vec4(1.0), texture(u_base_tex, v_uv), u_use_texture);
    vec4 base = u_base_color * v_inst_color * tex;

    float ndotl = max(dot(n, l), 0.0);
    float ndoth = max(dot(n, h), 0.0);

    float shadow = 1.0;
    if (u_shadows_enabled > 0.5) {
        vec3 ls = v_light_space.xyz / v_light_space.w;
        ls = ls * 0.5 + 0.5;
        if (ls.x >= 0.0 && ls.x <= 1.0 && ls.y >= 0.0 && ls.y <= 1.0) {
            shadow = sample_shadow(ls);
        }
    }

    vec3 ambient = 0.18 * base.rgb;
    vec3 diffuse = ndotl * base.rgb * u_light_color * u_light_intensity * shadow;
    vec3 specular = pow(ndoth, 32.0) * vec3(0.5) * shadow;

    vec3 color = ambient + diffuse + specular;
    color = pow(color, vec3(1.0 / 2.2));
    frag_color = vec4(color, base.a);
}
"#;

/// Depth-only pass for shadow map. Shares the instanced model attribs (locs 3-6)
/// but ignores normal, uv, color.
pub const DEPTH_VERT_SRC: &str = r#"#version 300 es
precision highp float;

layout(location = 0) in vec3 a_position;
layout(location = 3) in vec4 a_model_c0;
layout(location = 4) in vec4 a_model_c1;
layout(location = 5) in vec4 a_model_c2;
layout(location = 6) in vec4 a_model_c3;

uniform mat4 u_light_view_proj;

void main() {
    mat4 model = mat4(a_model_c0, a_model_c1, a_model_c2, a_model_c3);
    gl_Position = u_light_view_proj * model * vec4(a_position, 1.0);
}
"#;

pub const DEPTH_FRAG_SRC: &str = r#"#version 300 es
precision highp float;
void main() {}
"#;
