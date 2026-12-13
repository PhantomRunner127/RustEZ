
use serde::{Deserialize, Serialize};

use crate::math::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewCamera {
    pub position: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub fov: f32,
}

impl Default for ViewCamera {
    fn default() -> Self {
        Self { position: Vec3::new(0.0, 8.0, 16.0), yaw: 0.0, pitch: -25.0, fov: 60.0 }
    }
}

pub const Z_NEAR: f32 = 0.1;
pub const Z_FAR: f32 = 1000.0;

impl ViewCamera {
    pub fn forward(&self) -> Vec3 {
        forward_from(self.yaw, self.pitch)
    }

    pub fn right(&self) -> Vec3 {
        rotation_quat(Vec3::new(self.pitch, self.yaw, 0.0)) * Vec3::X
    }

    pub fn look_at(&mut self, target: Vec3) {
        let (yaw, pitch) = yaw_pitch_of(target - self.position);
        self.yaw = yaw;
        self.pitch = pitch.clamp(-89.0, 89.0);
    }

    pub fn view_matrix(&self) -> Mat4 {
        Mat4::look_at_rh(self.position, self.position + self.forward(), Vec3::Y)
    }

    pub fn projection(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh_gl(self.fov.to_radians(), aspect.max(0.01), Z_NEAR, Z_FAR)
    }

    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        self.projection(aspect) * self.view_matrix()
    }

    pub fn world_to_ndc(&self, p: Vec3, aspect: f32) -> Option<Vec2> {
        let clip = self.view_projection(aspect) * p.extend(1.0);
        if clip.w <= 0.01 {
            return None;
        }
        Some(Vec2::new(clip.x / clip.w, clip.y / clip.w))
    }

    pub fn ray_from_ndc(&self, ndc: Vec2, aspect: f32) -> (Vec3, Vec3) {
        let inv = self.view_projection(aspect).inverse();
        let near = inv.project_point3(Vec3::new(ndc.x, ndc.y, -1.0));
        let far = inv.project_point3(Vec3::new(ndc.x, ndc.y, 1.0));
        (near, (far - near).normalize_or_zero())
    }

    pub(crate) fn to_three_d(&self, viewport: three_d::Viewport) -> three_d::Camera {
        let p = self.position;
        let t = p + self.forward();
        three_d::Camera::new_perspective(
            viewport,
            three_d::vec3(p.x, p.y, p.z),
            three_d::vec3(t.x, t.y, t.z),
            three_d::vec3(0.0, 1.0, 0.0),
            three_d::degrees(self.fov),
            Z_NEAR,
            Z_FAR,
        )
    }
}
