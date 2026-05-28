#[derive(Clone, Copy, Debug)]
pub struct Material {
    pub base_color: [f32; 4],
    pub texture: Option<usize>,
    pub metallic: f32,
    pub roughness: f32,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            base_color: [0.8, 0.8, 0.8, 1.0],
            texture: None,
            metallic: 0.0,
            roughness: 0.7,
        }
    }
}

impl Material {
    pub fn solid(r: f32, g: f32, b: f32) -> Self {
        Self {
            base_color: [r, g, b, 1.0],
            ..Self::default()
        }
    }

    pub fn textured(tex: usize) -> Self {
        Self {
            texture: Some(tex),
            base_color: [1.0; 4],
            ..Self::default()
        }
    }
}
