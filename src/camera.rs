use crate::math::{deg_to_rad, Mat4, Vec3, Vec4};
use crate::picking::Ray;

#[derive(Clone, Copy, Debug)]
pub enum Projection {
    Perspective { fov_deg: f32 },
    /// Orthographic projection sized in world units. `half_height` is half the
    /// visible vertical extent; horizontal extent derives from `aspect`.
    Orthographic { half_height: f32 },
}

impl Projection {
    pub fn perspective(fov_deg: f32) -> Self {
        Projection::Perspective { fov_deg }
    }

    pub fn orthographic(half_height: f32) -> Self {
        Projection::Orthographic { half_height }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub position: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub aspect: f32,
    pub z_near: f32,
    pub z_far: f32,
    pub projection: Projection,
}

/// Back-compat alias. Earlier vapor releases exposed `PerspectiveCamera`.
pub type PerspectiveCamera = Camera;

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: Vec3::new(0.0, 1.5, 4.0),
            target: Vec3::ZERO,
            up: Vec3::Y,
            aspect: 16.0 / 9.0,
            z_near: 0.1,
            z_far: 1000.0,
            projection: Projection::Perspective { fov_deg: 60.0 },
        }
    }
}

impl Camera {
    pub fn perspective(fov_deg: f32) -> Self {
        Self {
            projection: Projection::Perspective { fov_deg },
            ..Self::default()
        }
    }

    /// 2D-friendly preset: looks down -Z at origin with given vertical half-extent.
    pub fn orthographic_2d(half_height: f32) -> Self {
        Self {
            position: Vec3::new(0.0, 0.0, 10.0),
            target: Vec3::ZERO,
            up: Vec3::Y,
            aspect: 16.0 / 9.0,
            z_near: -100.0,
            z_far: 100.0,
            projection: Projection::Orthographic { half_height },
        }
    }

    pub fn view(&self) -> Mat4 {
        Mat4::look_at_rh(self.position, self.target, self.up)
    }

    pub fn projection_matrix(&self) -> Mat4 {
        match self.projection {
            Projection::Perspective { fov_deg } => {
                Mat4::perspective_rh_gl(deg_to_rad(fov_deg), self.aspect, self.z_near, self.z_far)
            }
            Projection::Orthographic { half_height } => {
                let hh = half_height.max(0.0001);
                let hw = hh * self.aspect;
                Mat4::orthographic_rh_gl(-hw, hw, -hh, hh, self.z_near, self.z_far)
            }
        }
    }

    pub fn view_proj(&self) -> Mat4 {
        self.projection_matrix() * self.view()
    }

    pub fn set_aspect(&mut self, w: f32, h: f32) {
        self.aspect = if h > 0.0 { w / h } else { 1.0 };
    }

    pub fn fov_deg(&self) -> Option<f32> {
        match self.projection {
            Projection::Perspective { fov_deg } => Some(fov_deg),
            _ => None,
        }
    }

    pub fn set_fov_deg(&mut self, deg: f32) {
        if let Projection::Perspective { fov_deg } = &mut self.projection {
            *fov_deg = deg;
        }
    }

    /// NDC coords in [-1,1] (y up) → world-space ray.
    pub fn ray_from_ndc(&self, ndc_x: f32, ndc_y: f32) -> Ray {
        let inv = self.view_proj().inverse();
        let near = inv * Vec4::new(ndc_x, ndc_y, -1.0, 1.0);
        let far = inv * Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
        let near = near.truncate() / near.w;
        let far = far.truncate() / far.w;
        Ray {
            origin: near,
            direction: (far - near).normalize(),
        }
    }
}
