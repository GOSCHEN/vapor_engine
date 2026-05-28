//! Minimal glTF 2.0 binary (`.glb`) loader. Extracts geometry (positions,
//! normals, UVs, indices) and base-color factors. Textures are not decoded
//! — JS is expected to PNG/JPG-decode the image bytes and hand the engine an
//! RGBA buffer via `add_texture_rgba`.

use serde::Deserialize;

use crate::material::Material;
use crate::mesh::{Mesh, Vertex};

const GLB_MAGIC: u32 = 0x46546C67; // "glTF"
const CHUNK_JSON: u32 = 0x4E4F534A; // "JSON"
const CHUNK_BIN: u32 = 0x004E4942; // "BIN\0"

#[derive(Deserialize, Debug)]
struct Gltf {
    #[serde(default)]
    meshes: Vec<GltfMesh>,
    #[serde(default)]
    accessors: Vec<Accessor>,
    #[serde(rename = "bufferViews", default)]
    buffer_views: Vec<BufferView>,
    #[serde(default)]
    materials: Vec<GltfMaterial>,
}

#[derive(Deserialize, Debug)]
struct GltfMesh {
    #[serde(default)]
    primitives: Vec<Primitive>,
}

#[derive(Deserialize, Debug)]
struct Primitive {
    #[serde(default)]
    attributes: std::collections::HashMap<String, u32>,
    indices: Option<u32>,
    material: Option<u32>,
}

#[derive(Deserialize, Debug)]
struct Accessor {
    #[serde(rename = "bufferView")]
    buffer_view: u32,
    #[serde(rename = "byteOffset", default)]
    byte_offset: u32,
    #[serde(rename = "componentType")]
    component_type: u32,
    count: u32,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize, Debug)]
struct BufferView {
    #[serde(rename = "byteOffset", default)]
    byte_offset: u32,
    #[serde(rename = "byteLength")]
    byte_length: u32,
    #[serde(rename = "byteStride")]
    byte_stride: Option<u32>,
}

#[derive(Deserialize, Debug, Default)]
struct GltfMaterial {
    #[serde(rename = "pbrMetallicRoughness", default)]
    pbr: Option<Pbr>,
}

#[derive(Deserialize, Debug, Default)]
struct Pbr {
    #[serde(rename = "baseColorFactor")]
    base_color_factor: Option<[f32; 4]>,
    #[serde(rename = "metallicFactor")]
    metallic_factor: Option<f32>,
    #[serde(rename = "roughnessFactor")]
    roughness_factor: Option<f32>,
}

#[derive(Debug)]
pub struct GltfPrimitive {
    pub mesh: Mesh,
    pub material: Material,
}

#[derive(Debug, Default)]
pub struct GltfData {
    pub primitives: Vec<GltfPrimitive>,
}

pub fn parse_glb(bytes: &[u8]) -> Result<GltfData, String> {
    if bytes.len() < 12 {
        return Err("glb too short".into());
    }
    let magic = read_u32(bytes, 0);
    if magic != GLB_MAGIC {
        return Err(format!("bad glb magic 0x{:x}", magic));
    }
    let version = read_u32(bytes, 4);
    if version != 2 {
        return Err(format!("unsupported glb version {}", version));
    }

    let mut cursor = 12usize;
    let mut json_chunk: Option<&[u8]> = None;
    let mut bin_chunk: Option<&[u8]> = None;
    while cursor + 8 <= bytes.len() {
        let chunk_len = read_u32(bytes, cursor) as usize;
        let chunk_kind = read_u32(bytes, cursor + 4);
        let start = cursor + 8;
        let end = start + chunk_len;
        if end > bytes.len() {
            return Err("chunk overruns file".into());
        }
        let slice = &bytes[start..end];
        match chunk_kind {
            CHUNK_JSON => json_chunk = Some(slice),
            CHUNK_BIN => bin_chunk = Some(slice),
            _ => {} // ignore unknown chunks
        }
        cursor = end;
    }

    let json_bytes = json_chunk.ok_or("missing JSON chunk")?;
    let bin = bin_chunk.unwrap_or(&[]);
    let gltf: Gltf = serde_json::from_slice(json_bytes)
        .map_err(|e| format!("glb json parse: {}", e))?;

    let mut out = GltfData::default();
    for mesh in &gltf.meshes {
        for prim in &mesh.primitives {
            let primitive = build_primitive(prim, &gltf, bin)?;
            out.primitives.push(primitive);
        }
    }
    Ok(out)
}

fn build_primitive(
    prim: &Primitive,
    gltf: &Gltf,
    bin: &[u8],
) -> Result<GltfPrimitive, String> {
    let pos_idx = prim
        .attributes
        .get("POSITION")
        .copied()
        .ok_or("primitive missing POSITION")?;
    let positions = read_vec3(pos_idx, gltf, bin)?;
    let n = positions.len();

    let normals = if let Some(&i) = prim.attributes.get("NORMAL") {
        read_vec3(i, gltf, bin)?
    } else {
        vec![[0.0_f32, 1.0, 0.0]; n]
    };
    let uvs = if let Some(&i) = prim.attributes.get("TEXCOORD_0") {
        read_vec2(i, gltf, bin)?
    } else {
        vec![[0.0_f32, 0.0]; n]
    };
    if normals.len() != n || uvs.len() != n {
        return Err("attribute length mismatch".into());
    }

    let mut vertices = Vec::with_capacity(n);
    for i in 0..n {
        vertices.push(Vertex {
            position: positions[i],
            normal: normals[i],
            uv: uvs[i],
        });
    }

    let indices = if let Some(idx) = prim.indices {
        read_indices(idx, gltf, bin)?
    } else {
        (0..n as u32).collect()
    };

    let mut material = Material::default();
    if let Some(midx) = prim.material {
        if let Some(m) = gltf.materials.get(midx as usize) {
            if let Some(pbr) = &m.pbr {
                if let Some(bc) = pbr.base_color_factor {
                    material.base_color = bc;
                }
                if let Some(mf) = pbr.metallic_factor {
                    material.metallic = mf;
                }
                if let Some(rf) = pbr.roughness_factor {
                    material.roughness = rf;
                }
            }
        }
    }

    Ok(GltfPrimitive {
        mesh: Mesh::new(vertices, indices),
        material,
    })
}

fn accessor_byte_range(acc: &Accessor, gltf: &Gltf) -> Result<(usize, usize, usize), String> {
    let bv = gltf
        .buffer_views
        .get(acc.buffer_view as usize)
        .ok_or("accessor bufferView OOB")?;
    let start = (bv.byte_offset + acc.byte_offset) as usize;
    let length = bv.byte_length as usize;
    let stride = bv.byte_stride.map(|s| s as usize).unwrap_or(0);
    Ok((start, length, stride))
}

fn component_size(component_type: u32) -> Result<usize, String> {
    Ok(match component_type {
        5120 | 5121 => 1,
        5122 | 5123 => 2,
        5125 | 5126 => 4,
        other => return Err(format!("unsupported componentType {}", other)),
    })
}

fn type_components(kind: &str) -> Result<usize, String> {
    Ok(match kind {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        other => return Err(format!("unsupported accessor type {}", other)),
    })
}

fn read_vec3(idx: u32, gltf: &Gltf, bin: &[u8]) -> Result<Vec<[f32; 3]>, String> {
    let acc = gltf
        .accessors
        .get(idx as usize)
        .ok_or("accessor OOB")?;
    if acc.kind != "VEC3" || acc.component_type != 5126 {
        return Err(format!(
            "expected VEC3 float, got {} {}",
            acc.kind, acc.component_type
        ));
    }
    let (start, _len, stride_opt) = accessor_byte_range(acc, gltf)?;
    let elem_size = component_size(acc.component_type)? * type_components(&acc.kind)?;
    let stride = if stride_opt == 0 { elem_size } else { stride_opt };
    let mut out = Vec::with_capacity(acc.count as usize);
    for i in 0..acc.count as usize {
        let p = start + i * stride;
        if p + elem_size > bin.len() {
            return Err("vec3 read past BIN".into());
        }
        out.push([
            read_f32(bin, p),
            read_f32(bin, p + 4),
            read_f32(bin, p + 8),
        ]);
    }
    Ok(out)
}

fn read_vec2(idx: u32, gltf: &Gltf, bin: &[u8]) -> Result<Vec<[f32; 2]>, String> {
    let acc = gltf
        .accessors
        .get(idx as usize)
        .ok_or("accessor OOB")?;
    if acc.kind != "VEC2" || acc.component_type != 5126 {
        return Err(format!(
            "expected VEC2 float, got {} {}",
            acc.kind, acc.component_type
        ));
    }
    let (start, _len, stride_opt) = accessor_byte_range(acc, gltf)?;
    let elem_size = component_size(acc.component_type)? * type_components(&acc.kind)?;
    let stride = if stride_opt == 0 { elem_size } else { stride_opt };
    let mut out = Vec::with_capacity(acc.count as usize);
    for i in 0..acc.count as usize {
        let p = start + i * stride;
        if p + elem_size > bin.len() {
            return Err("vec2 read past BIN".into());
        }
        out.push([read_f32(bin, p), read_f32(bin, p + 4)]);
    }
    Ok(out)
}

fn read_indices(idx: u32, gltf: &Gltf, bin: &[u8]) -> Result<Vec<u32>, String> {
    let acc = gltf
        .accessors
        .get(idx as usize)
        .ok_or("index accessor OOB")?;
    if acc.kind != "SCALAR" {
        return Err("indices must be SCALAR".into());
    }
    let (start, _len, stride_opt) = accessor_byte_range(acc, gltf)?;
    let comp = component_size(acc.component_type)?;
    let stride = if stride_opt == 0 { comp } else { stride_opt };
    let mut out = Vec::with_capacity(acc.count as usize);
    for i in 0..acc.count as usize {
        let p = start + i * stride;
        if p + comp > bin.len() {
            return Err("index read past BIN".into());
        }
        let v = match acc.component_type {
            5121 => bin[p] as u32,
            5123 => u16::from_le_bytes([bin[p], bin[p + 1]]) as u32,
            5125 => read_u32(bin, p),
            other => return Err(format!("unsupported index componentType {}", other)),
        };
        out.push(v);
    }
    Ok(out)
}

fn read_u32(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([
        bytes[off],
        bytes[off + 1],
        bytes[off + 2],
        bytes[off + 3],
    ])
}

fn read_f32(bytes: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([
        bytes[off],
        bytes[off + 1],
        bytes[off + 2],
        bytes[off + 3],
    ])
}
