/// CPU-side texture data (RGBA8) waiting for backend upload.
#[derive(Clone, Debug)]
pub struct TextureData {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub srgb: bool,
    pub mipmaps: bool,
}

impl TextureData {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, String> {
        let expect = (width as usize) * (height as usize) * 4;
        if rgba.len() != expect {
            return Err(format!(
                "rgba length {} != expected {} ({}x{}*4)",
                rgba.len(),
                expect,
                width,
                height
            ));
        }
        Ok(Self {
            width,
            height,
            rgba,
            srgb: true,
            mipmaps: true,
        })
    }

    /// Procedural 8x8 checkerboard — useful default while real textures load.
    pub fn checkerboard(color_a: [u8; 4], color_b: [u8; 4], tiles: u32) -> Self {
        let tiles = tiles.max(2);
        let mut rgba = Vec::with_capacity((tiles * tiles * 4) as usize);
        for y in 0..tiles {
            for x in 0..tiles {
                let c = if (x + y) % 2 == 0 { color_a } else { color_b };
                rgba.extend_from_slice(&c);
            }
        }
        Self {
            width: tiles,
            height: tiles,
            rgba,
            srgb: true,
            mipmaps: false,
        }
    }
}
