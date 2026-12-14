
pub use glam::{EulerRot, Mat3, Mat4, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};

pub fn vec3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transform {
    pub position: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
    pub pivot: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self { position: Vec3::ZERO, rotation: Vec3::ZERO, scale: Vec3::ONE, pivot: Vec3::ZERO }
    }
}

impl Transform {
    pub fn at(position: Vec3) -> Self {
        Self { position, ..Default::default() }
    }

    pub fn quat(&self) -> Quat {
        rotation_quat(self.rotation)
    }

    pub fn matrix(&self) -> Mat4 {
        let m = Mat4::from_scale_rotation_translation(self.scale, self.quat(), self.position);
        if self.pivot == Vec3::ZERO { m } else { m * Mat4::from_translation(-self.pivot) }
    }

    pub fn point(&self, local: Vec3) -> Vec3 {
        self.position + self.quat() * (self.scale * (local - self.pivot))
    }

    pub fn local_point(&self, world: Vec3) -> Vec3 {
        let s = Vec3::new(nonzero(self.scale.x), nonzero(self.scale.y), nonzero(self.scale.z));
        self.pivot + (self.quat().inverse() * (world - self.position)) / s
    }

    pub fn set_pivot(&mut self, pivot: Vec3) {
        self.position = self.point(pivot);
        self.pivot = pivot;
    }

    pub fn forward(&self) -> Vec3 {
        self.quat() * Vec3::NEG_Z
    }

    pub fn right(&self) -> Vec3 {
        self.quat() * Vec3::X
    }

    pub fn up(&self) -> Vec3 {
        self.quat() * Vec3::Y
    }

    pub fn look_at(&mut self, target: Vec3) {
        let dir = target - self.position;
        if dir.length_squared() < 1e-8 {
            return;
        }
        let (yaw, pitch) = yaw_pitch_of(dir);
        self.rotation.x = pitch;
        self.rotation.y = yaw;
    }
}

pub fn rotation_quat(deg: Vec3) -> Quat {
    Quat::from_euler(
        EulerRot::YXZ,
        deg.y.to_radians(),
        deg.x.to_radians(),
        deg.z.to_radians(),
    )
}

pub fn yaw_pitch_of(dir: Vec3) -> (f32, f32) {
    let d = dir.normalize_or_zero();
    let yaw = (-d.x).atan2(-d.z).to_degrees();
    let pitch = d.y.clamp(-1.0, 1.0).asin().to_degrees();
    (yaw, pitch)
}

pub fn lerp_factor(ratio: f32, dt: f32) -> f32 {
    (ratio * dt * 60.0).clamp(0.0, 1.0)
}

pub fn lerp_fps<T>(base: T, target: T, ratio: f32, dt: f32) -> T
where
    T: Copy + std::ops::Add<Output = T> + std::ops::Sub<Output = T> + std::ops::Mul<f32, Output = T>,
{
    base + (target - base) * lerp_factor(ratio, dt)
}

pub fn forward_from(yaw: f32, pitch: f32) -> Vec3 {
    rotation_quat(Vec3::new(pitch, yaw, 0.0)) * Vec3::NEG_Z
}

pub fn approach_angle(current: f32, target: f32, max_step: f32) -> f32 {
    let mut diff = (target - current) % 360.0;
    if diff > 180.0 {
        diff -= 360.0;
    }
    if diff < -180.0 {
        diff += 360.0;
    }
    current + diff.clamp(-max_step, max_step)
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl Default for Color {
    fn default() -> Self {
        Color::WHITE
    }
}

impl Color {
    pub const WHITE: Color = Color::rgb(1.0, 1.0, 1.0);
    pub const BLACK: Color = Color::rgb(0.0, 0.0, 0.0);
    pub const GRAY: Color = Color::rgb(0.5, 0.5, 0.5);
    pub const LIGHT_GRAY: Color = Color::rgb(0.75, 0.75, 0.75);
    pub const DARK_GRAY: Color = Color::rgb(0.25, 0.25, 0.25);
    pub const RED: Color = Color::rgb(0.9, 0.15, 0.15);
    pub const GREEN: Color = Color::rgb(0.2, 0.8, 0.25);
    pub const BLUE: Color = Color::rgb(0.2, 0.4, 0.95);
    pub const YELLOW: Color = Color::rgb(1.0, 0.85, 0.1);
    pub const ORANGE: Color = Color::rgb(1.0, 0.5, 0.05);
    pub const PURPLE: Color = Color::rgb(0.6, 0.25, 0.85);
    pub const CYAN: Color = Color::rgb(0.1, 0.85, 0.9);
    pub const PINK: Color = Color::rgb(1.0, 0.45, 0.7);
    pub const BROWN: Color = Color::rgb(0.45, 0.3, 0.15);

    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b }
    }

    pub fn hex(hex: u32) -> Self {
        Self::rgb(
            ((hex >> 16) & 0xFF) as f32 / 255.0,
            ((hex >> 8) & 0xFF) as f32 / 255.0,
            (hex & 0xFF) as f32 / 255.0,
        )
    }

    pub fn to_array(self) -> [f32; 3] {
        [self.r, self.g, self.b]
    }

    pub fn from_array(a: [f32; 3]) -> Self {
        Self::rgb(a[0], a[1], a[2])
    }

    pub fn to_u8(self) -> [u8; 3] {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        [c(self.r), c(self.g), c(self.b)]
    }

    pub fn scaled(self, k: f32) -> Self {
        Self::rgb(self.r * k, self.g * k, self.b * k)
    }

    pub fn lerp(self, other: Color, t: f32) -> Self {
        Self::rgb(self.r + (other.r - self.r) * t, self.g + (other.g - self.g) * t, self.b + (other.b - self.b) * t)
    }
}

#[cfg(test)]
mod pivot_tests {
    use super::*;

    #[test]
    fn pivot_moves_without_moving_the_mesh_and_rotation_turns_around_it() {
        let mut t = Transform { position: Vec3::new(5.0, 1.0, 2.0), rotation: Vec3::new(0.0, 30.0, 0.0), scale: Vec3::new(1.0, 2.0, 0.1), ..Default::default() };
        let corner = Vec3::new(-0.5, 0.5, 0.5);
        let before = t.matrix().transform_point3(corner);
        let hinge = Vec3::new(-0.5, 0.0, 0.0);
        t.set_pivot(hinge);
        assert!((t.matrix().transform_point3(corner) - before).length() < 1e-5, "the mesh stays put");
        assert!((t.position - t.matrix().transform_point3(hinge)).length() < 1e-5, "position is the pivot");
        let hinge_world = t.position;
        let far = Vec3::new(0.5, 0.0, 0.0);
        let far_before = t.matrix().transform_point3(far);
        t.rotation.y += 90.0;
        assert!((t.matrix().transform_point3(hinge) - hinge_world).length() < 1e-5);
        assert!((t.matrix().transform_point3(far) - far_before).length() > 1.0);
        assert!((t.point(far) - t.matrix().transform_point3(far)).length() < 1e-5);
    }
}

fn nonzero(v: f32) -> f32 {
    if v.abs() < 1e-6 { 1e-6 } else { v }
}

#[cfg(test)]
mod local_point_tests {
    use super::*;

    #[test]
    fn local_point_undoes_point() {
        let t = Transform { position: Vec3::new(1.0, 2.0, 3.0), rotation: Vec3::new(10.0, 40.0, -20.0), scale: Vec3::new(2.0, 0.5, 3.0), pivot: Vec3::new(0.3, -0.5, 0.1) };
        let p = Vec3::new(-0.5, 0.25, 0.5);
        assert!((t.local_point(t.point(p)) - p).length() < 1e-4);
    }
}
