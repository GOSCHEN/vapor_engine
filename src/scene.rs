use crate::math::Vec3;
use crate::transform::Transform;

#[derive(Clone, Copy, Debug)]
pub struct DirectionalLight {
    pub direction: Vec3,
    pub color: Vec3,
    pub intensity: f32,
}

impl Default for DirectionalLight {
    fn default() -> Self {
        Self {
            direction: Vec3::new(-0.4, -1.0, -0.3).normalize(),
            color: Vec3::new(1.0, 0.97, 0.92),
            intensity: 1.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Node {
    pub id: u32,
    pub transform: Transform,
    pub mesh_index: usize,
    pub material_index: usize,
    pub cast_shadow: bool,
    pub receive_shadow: bool,
    pub visible: bool,
}

impl Node {
    pub fn new(id: u32, mesh: usize, material: usize, transform: Transform) -> Self {
        Self {
            id,
            transform,
            mesh_index: mesh,
            material_index: material,
            cast_shadow: true,
            receive_shadow: true,
            visible: true,
        }
    }
}

#[derive(Default, Debug)]
pub struct Scene {
    pub nodes: Vec<Node>,
    pub light: DirectionalLight,
    next_id: u32,
}

impl Scene {
    pub fn add(&mut self, mesh: usize, material: usize, transform: Transform) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.nodes
            .push(Node::new(id, mesh, material, transform));
        id
    }

    pub fn clear(&mut self) {
        self.nodes.clear();
    }

    pub fn find(&self, id: u32) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn find_mut(&mut self, id: u32) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }
}
