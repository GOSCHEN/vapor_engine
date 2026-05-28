use crate::math::Vec3;
use crate::mesh::{Aabb, Mesh};
use crate::scene::Scene;

#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}

impl Ray {
    pub fn point_at(&self, t: f32) -> Vec3 {
        self.origin + self.direction * t
    }
}

/// Slab test (Kay/Kajiya). Returns (tmin, tmax) when the ray hits, else None.
pub fn ray_vs_aabb(ray: &Ray, aabb: &Aabb) -> Option<(f32, f32)> {
    let inv = Vec3::new(
        safe_inv(ray.direction.x),
        safe_inv(ray.direction.y),
        safe_inv(ray.direction.z),
    );
    let t1 = (aabb.min - ray.origin) * inv;
    let t2 = (aabb.max - ray.origin) * inv;
    let tmin = t1.min(t2);
    let tmax = t1.max(t2);
    let near = tmin.x.max(tmin.y).max(tmin.z);
    let far = tmax.x.min(tmax.y).min(tmax.z);
    if far >= near.max(0.0) {
        Some((near, far))
    } else {
        None
    }
}

fn safe_inv(x: f32) -> f32 {
    if x.abs() < 1e-8 {
        1e8_f32.copysign(x.max(0.0).signum().max(1.0))
    } else {
        1.0 / x
    }
}

/// First node whose transformed AABB the ray hits. Returns node id and hit distance.
pub fn pick(scene: &Scene, meshes: &[Mesh], ray: &Ray) -> Option<(u32, f32)> {
    let mut best: Option<(u32, f32)> = None;
    for node in &scene.nodes {
        if !node.visible {
            continue;
        }
        let Some(mesh) = meshes.get(node.mesh_index) else {
            continue;
        };
        let world = node.transform.matrix();
        let aabb = transform_aabb(&mesh.aabb, &world);
        if let Some((t, _)) = ray_vs_aabb(ray, &aabb) {
            if t >= 0.0 && best.map_or(true, |(_, prev)| t < prev) {
                best = Some((node.id, t));
            }
        }
    }
    best
}

fn transform_aabb(aabb: &Aabb, m: &crate::math::Mat4) -> Aabb {
    let corners = [
        Vec3::new(aabb.min.x, aabb.min.y, aabb.min.z),
        Vec3::new(aabb.max.x, aabb.min.y, aabb.min.z),
        Vec3::new(aabb.min.x, aabb.max.y, aabb.min.z),
        Vec3::new(aabb.max.x, aabb.max.y, aabb.min.z),
        Vec3::new(aabb.min.x, aabb.min.y, aabb.max.z),
        Vec3::new(aabb.max.x, aabb.min.y, aabb.max.z),
        Vec3::new(aabb.min.x, aabb.max.y, aabb.max.z),
        Vec3::new(aabb.max.x, aabb.max.y, aabb.max.z),
    ];
    let mut out = Aabb {
        min: Vec3::splat(f32::INFINITY),
        max: Vec3::splat(f32::NEG_INFINITY),
    };
    for c in corners {
        let w = m.transform_point3(c);
        out.min = out.min.min(w);
        out.max = out.max.max(w);
    }
    out
}
