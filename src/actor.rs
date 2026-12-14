
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::behavior::Behavior;
use crate::math::*;

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct ActorId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Shape {
    Cube,
    Sphere,
    Cylinder,
    Cone,
    Plane,
    Capsule,
}

impl Shape {
    pub const ALL: [Shape; 6] =
        [Shape::Cube, Shape::Sphere, Shape::Cylinder, Shape::Cone, Shape::Plane, Shape::Capsule];

    pub fn half_extents(self) -> Vec3 {
        match self {
            Shape::Plane => Vec3::new(0.5, 0.005, 0.5),
            Shape::Capsule => Vec3::new(0.5, 1.0, 0.5),
            _ => Vec3::splat(0.5),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Shape::Cube => "Cube",
            Shape::Sphere => "Sphere",
            Shape::Cylinder => "Cylinder",
            Shape::Cone => "Cone",
            Shape::Plane => "Plane",
            Shape::Capsule => "Capsule",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MeshComponent {
    pub shape: Shape,
    pub color: Color,
    pub metallic: f32,
    pub roughness: f32,
    pub glow: f32,
    pub texture: Option<String>,
    pub texture_size: f32,
    pub texture_offset: Vec2,
    #[serde(skip_serializing_if = "is_one")]
    pub texture_strength: f32,
    #[serde(skip_serializing_if = "is_one")]
    pub opacity: f32,
    #[serde(skip_serializing_if = "is_zero")]
    pub glass: f32,
    #[serde(skip_serializing_if = "is_zero")]
    pub inside_tint: f32,
    #[serde(skip_serializing_if = "is_zero")]
    pub liquid: f32,
    #[serde(skip_serializing_if = "is_zero")]
    pub draw_distance: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<crate::model::Model>,
}

fn is_one(v: &f32) -> bool {
    *v == 1.0
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

impl Default for MeshComponent {
    fn default() -> Self {
        Self {
            shape: Shape::Cube,
            color: Color::LIGHT_GRAY,
            metallic: 0.0,
            roughness: 0.7,
            glow: 0.0,
            texture: None,
            texture_size: 1.0,
            texture_offset: Vec2::ZERO,
            texture_strength: 1.0,
            opacity: 1.0,
            glass: 0.0,
            inside_tint: 0.0,
            liquid: 0.0,
            draw_distance: 0.0,
            model: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LightKind {
    Sun,
    Point,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LightComponent {
    pub kind: LightKind,
    pub color: Color,
    pub intensity: f32,
    pub range: f32,
    pub shadows: bool,
}

impl Default for LightComponent {
    fn default() -> Self {
        Self { kind: LightKind::Point, color: Color::WHITE, intensity: 2.0, range: 10.0, shadows: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReflectionProbe {
    pub radius: f32,
    pub resolution: u32,
    pub refresh: f32,
}

impl Default for ReflectionProbe {
    fn default() -> Self {
        Self { radius: 12.0, resolution: 128, refresh: 0.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhysicsComponent {
    pub simulate: bool,
    pub mass: f32,
    pub gravity_scale: f32,
    pub bounciness: f32,
    pub friction: f32,
    pub velocity: Vec3,
}

impl Default for PhysicsComponent {
    fn default() -> Self {
        Self {
            simulate: true,
            mass: 1.0,
            gravity_scale: 1.0,
            bounciness: 0.0,
            friction: 0.5,
            velocity: Vec3::ZERO,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Collision {
    #[default]
    Block,
    Overlap,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CameraMode {
    ThirdPerson,
    Attached,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraComponent {
    pub mode: CameraMode,
    pub fov: f32,
    pub distance: f32,
    pub height: f32,
    pub head_bob: HeadBob,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_crosshair: bool,
}

impl Default for CameraComponent {
    fn default() -> Self {
        Self { mode: CameraMode::Attached, fov: 75.0, distance: 7.0, height: 1.0, head_bob: HeadBob::default(), locked: false, hide_crosshair: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HeadBob {
    pub enabled: bool,
    pub walk: BobStyle,
    pub sprint: BobStyle,
    pub crouch: BobStyle,
    pub landing: f32,
    pub crouch_drop: f32,
}

impl Default for HeadBob {
    fn default() -> Self {
        Self {
            enabled: true,
            walk: BobStyle { height: 0.045, sway: 0.03, steps: 1.9 },
            sprint: BobStyle { height: 0.08, sway: 0.05, steps: 2.7 },
            crouch: BobStyle { height: 0.025, sway: 0.035, steps: 1.3 },
            landing: 1.0,
            crouch_drop: 0.4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BobStyle {
    pub height: f32,
    pub sway: f32,
    pub steps: f32,
}

impl Default for BobStyle {
    fn default() -> Self {
        HeadBob::default().walk
    }
}

impl BobStyle {
    pub fn lerp(self, other: BobStyle, t: f32) -> BobStyle {
        let m = |a: f32, b: f32| a + (b - a) * t;
        BobStyle { height: m(self.height, other.height), sway: m(self.sway, other.sway), steps: m(self.steps, other.steps) }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ActorRuntime {
    pub begun: bool,
    pub origin: Transform,
    pub age: f32,
    pub grounded: bool,
    pub ground: Option<ActorId>,
    pub frame_start: Vec3,
    pub spawn_count: u32,
    pub pending_destroy: bool,
    pub sprint: f32,
    pub crouch: f32,
    pub bob_phase: f32,
    pub bob_weight: f32,
    pub view_bob: Vec2,
    pub land_dip: f32,
    pub land_speed: f32,
    pub was_grounded: bool,
    pub anim: crate::anim::AnimState,
    pub emitter: crate::particles::Emitter,
    pub ragdoll: Option<crate::ragdoll::Ragdoll>,
    pub path: Option<(Vec3, Vec<Vec3>, f32)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Actor {
    pub id: ActorId,
    pub name: String,
    pub tags: Vec<String>,
    pub transform: Transform,
    pub hidden_in_game: bool,
    pub mesh: Option<MeshComponent>,
    pub light: Option<LightComponent>,
    pub physics: Option<PhysicsComponent>,
    pub collision: Collision,
    pub camera: Option<CameraComponent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ui: Option<crate::ui_actor::UiComponent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<crate::audio::AudioComponent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation: Option<crate::anim::AnimationComponent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub particles: Option<crate::particles::ParticleComponent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terrain: Option<crate::terrain::TerrainComponent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probe: Option<ReflectionProbe>,
    pub behaviors: Vec<Behavior>,
    pub scripts: Vec<String>,
    pub vars: BTreeMap<String, f32>,
    #[serde(skip)]
    pub rt: ActorRuntime,
}

impl Default for Actor {
    fn default() -> Self {
        Self {
            id: ActorId(0),
            name: "Actor".into(),
            tags: Vec::new(),
            transform: Transform::default(),
            hidden_in_game: false,
            mesh: None,
            light: None,
            physics: None,
            collision: Collision::Block,
            camera: None,
            ui: None,
            audio: None,
            animation: None,
            particles: None,
            terrain: None,
            probe: None,
            behaviors: Vec::new(),
            scripts: Vec::new(),
            vars: BTreeMap::new(),
            rt: ActorRuntime::default(),
        }
    }
}

impl Actor {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), ..Default::default() }
    }

    pub fn shape(name: impl Into<String>, shape: Shape) -> Self {
        let mut a = Self::new(name);
        a.mesh = Some(MeshComponent { shape, ..Default::default() });
        a
    }

    pub fn cube(name: impl Into<String>) -> Self {
        Self::shape(name, Shape::Cube)
    }
    pub fn sphere(name: impl Into<String>) -> Self {
        Self::shape(name, Shape::Sphere)
    }
    pub fn cylinder(name: impl Into<String>) -> Self {
        Self::shape(name, Shape::Cylinder)
    }
    pub fn cone(name: impl Into<String>) -> Self {
        Self::shape(name, Shape::Cone)
    }
    pub fn plane(name: impl Into<String>) -> Self {
        Self::shape(name, Shape::Plane)
    }
    pub fn capsule(name: impl Into<String>) -> Self {
        Self::shape(name, Shape::Capsule)
    }

    pub fn sun(name: impl Into<String>) -> Self {
        let mut a = Self::new(name);
        a.light = Some(LightComponent {
            kind: LightKind::Sun,
            intensity: 2.5,
            color: Color::rgb(1.0, 0.96, 0.88),
            ..Default::default()
        });
        a.transform.rotation = Vec3::new(-55.0, 35.0, 0.0);
        a
    }

    pub fn point_light(name: impl Into<String>, color: Color, intensity: f32, range: f32) -> Self {
        let mut a = Self::new(name);
        a.light = Some(LightComponent { kind: LightKind::Point, color, intensity, range, shadows: false });
        a
    }

    pub fn at(mut self, x: f32, y: f32, z: f32) -> Self {
        self.transform.position = Vec3::new(x, y, z);
        self
    }
    pub fn rotated(mut self, pitch: f32, yaw: f32, roll: f32) -> Self {
        self.transform.rotation = Vec3::new(pitch, yaw, roll);
        self
    }
    pub fn scaled(mut self, x: f32, y: f32, z: f32) -> Self {
        self.transform.scale = Vec3::new(x, y, z);
        self
    }
    pub fn color(mut self, color: Color) -> Self {
        self.mesh.get_or_insert_with(Default::default).color = color;
        self
    }
    pub fn glow(mut self, glow: f32) -> Self {
        self.mesh.get_or_insert_with(Default::default).glow = glow;
        self
    }
    pub fn metallic(mut self, metallic: f32, roughness: f32) -> Self {
        let m = self.mesh.get_or_insert_with(Default::default);
        m.metallic = metallic;
        m.roughness = roughness;
        self
    }
    pub fn texture(mut self, path: impl Into<String>, size: f32) -> Self {
        let m = self.mesh.get_or_insert_with(Default::default);
        m.texture = Some(path.into());
        m.texture_size = size;
        m.color = Color::WHITE;
        self
    }
    pub fn tag(mut self, tag: impl Into<String>) -> Self {
        self.tags.push(tag.into());
        self
    }
    pub fn with_physics(mut self) -> Self {
        self.physics = Some(PhysicsComponent::default());
        self
    }
    pub fn bouncy(mut self, bounciness: f32) -> Self {
        self.physics.get_or_insert_with(Default::default).bounciness = bounciness;
        self
    }
    pub fn velocity(mut self, v: Vec3) -> Self {
        self.physics.get_or_insert_with(Default::default).velocity = v;
        self
    }
    pub fn collision(mut self, c: Collision) -> Self {
        self.collision = c;
        self
    }
    pub fn trigger(self) -> Self {
        self.collision(Collision::Overlap)
    }
    pub fn hidden(mut self) -> Self {
        self.hidden_in_game = true;
        self
    }
    pub fn with_camera(mut self, camera: CameraComponent) -> Self {
        self.camera = Some(camera);
        self
    }
    pub fn with_ui(mut self, ui: crate::ui_actor::UiComponent) -> Self {
        self.ui = Some(ui);
        self.collision = Collision::None;
        self
    }
    pub fn with_audio(mut self, audio: crate::audio::AudioComponent) -> Self {
        self.audio = Some(audio);
        self.collision = Collision::None;
        self
    }
    pub fn behavior(mut self, b: Behavior) -> Self {
        self.behaviors.push(b);
        self
    }
    pub fn script(mut self, name: impl Into<String>) -> Self {
        self.scripts.push(name.into());
        self
    }
    pub fn var(mut self, name: impl Into<String>, value: f32) -> Self {
        self.vars.insert(name.into(), value);
        self
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
    }

    pub fn is_player(&self) -> bool {
        self.has_tag("Player")
            || self.behaviors.iter().any(|b| matches!(b, Behavior::PlayerMovement { .. }))
    }

    pub fn is_template(&self) -> bool {
        self.has_tag("Template")
    }

    pub fn is_dynamic(&self) -> bool {
        if self.is_template() {
            return false;
        }
        self.physics.as_ref().is_some_and(|p| p.simulate)
    }

    pub fn velocity_mut(&mut self) -> Option<&mut Vec3> {
        self.physics.as_mut().map(|p| &mut p.velocity)
    }

    pub fn local_half_extents(&self) -> Vec3 {
        self.local_bounds().1
    }

    pub fn local_bounds(&self) -> (Vec3, Vec3) {
        if let Some(t) = &self.terrain {
            return t.bounds();
        }
        match &self.mesh {
            Some(m) => match &m.model {
                Some(model) => model.bounds(),
                None => (Vec3::ZERO, m.shape.half_extents()),
            },
            None => (Vec3::ZERO, Vec3::splat(0.25)),
        }
    }

    pub fn kind_label(&self) -> &'static str {
        if self.audio.is_some() && self.mesh.is_none() && self.light.is_none() && self.ui.is_none() {
            return "Sound";
        }
        if let Some(u) = &self.ui {
            return u.kind.name();
        }
        if self.terrain.is_some() {
            return "Terrain";
        }
        if self.particles.is_some() && self.mesh.is_none() {
            return "Particles";
        }
        if self.probe.is_some() && self.mesh.is_none() {
            return "Reflection Probe";
        }
        if let Some(l) = &self.light {
            return match l.kind {
                LightKind::Sun => "Sun",
                LightKind::Point => "Light",
            };
        }
        if self.camera.is_some() && self.mesh.is_none() {
            return "Camera";
        }
        if self.is_player() {
            return "Player";
        }
        match &self.mesh {
            Some(m) => m.shape.name(),
            None => "Empty",
        }
    }

    pub fn fresh_copy(&self) -> Actor {
        let mut a = self.clone();
        a.rt = ActorRuntime::default();
        a.id = ActorId(0);
        a
    }
}

fn box_hit(o: Vec3, d: Vec3, he: Vec3) -> Option<f32> {
    let (mut tmin, mut tmax) = (f32::NEG_INFINITY, f32::INFINITY);
    for i in 0..3 {
        if d[i].abs() < 1e-8 {
            if o[i].abs() > he[i] {
                return None;
            }
        } else {
            let t1 = (-he[i] - o[i]) / d[i];
            let t2 = (he[i] - o[i]) / d[i];
            tmin = tmin.max(t1.min(t2));
            tmax = tmax.min(t1.max(t2));
        }
    }
    (tmax >= tmin.max(0.0)).then_some(tmin.max(0.0))
}

fn box_hit_normal(o: Vec3, d: Vec3, he: Vec3) -> Option<(f32, Vec3)> {
    let t = box_hit(o, d, he)?;
    let p = o + d * t;
    let r = p / he.max(Vec3::splat(1e-5));
    let a = r.abs();
    let n = if a.x >= a.y && a.x >= a.z {
        Vec3::X * r.x.signum()
    } else if a.y >= a.z {
        Vec3::Y * r.y.signum()
    } else {
        Vec3::Z * r.z.signum()
    };
    Some((t, n))
}

fn sphere_hit(o: Vec3, d: Vec3, r: f32) -> Option<(f32, Vec3)> {
    let a = d.length_squared().max(1e-12);
    let b = o.dot(d);
    let c = o.length_squared() - r * r;
    let disc = b * b - a * c;
    if disc < 0.0 {
        return None;
    }
    let s = disc.sqrt();
    let t = if (-b - s) / a >= 0.0 { (-b - s) / a } else { (-b + s) / a };
    (t >= 0.0).then(|| (t, (o + d * t).normalize_or(Vec3::Y)))
}

pub fn ray_hit_normal(a: &Actor, origin: Vec3, dir: Vec3) -> Option<(f32, Vec3)> {
    if let Some(hit) = crate::ragdoll::ray(a, origin, dir) {
        return hit;
    }
    if a.terrain.is_some() {
        return crate::terrain::ray(a, origin, dir);
    }
    let mesh = a.mesh.as_ref()?;
    let m = a.transform.matrix();
    let inv = m.inverse();
    let o = inv.transform_point3(origin);
    let d = inv.transform_vector3(dir);
    let (t, n) = if let Some(model) = &mesh.model {
        let (c, h) = model.bounds();
        box_hit(o - c, d, h + Vec3::splat(1e-3))?;
        let (f, t) = model.ray_pick(o, d)?;
        (t, model.face_normal(f))
    } else {
        match mesh.shape {
            Shape::Sphere => sphere_hit(o, d, 0.5)?,
            _ => box_hit_normal(o, d, mesh.shape.half_extents().max(Vec3::splat(0.05)))?,
        }
    };
    let mut wn = inv.transpose().transform_vector3(n).normalize_or(Vec3::Y);
    if wn.dot(dir) > 0.0 && mesh.model.is_some() {
        wn = -wn;
    }
    Some((t, wn))
}

pub fn ray_hit(a: &Actor, origin: Vec3, dir: Vec3) -> Option<f32> {
    if let Some(hit) = crate::ragdoll::ray(a, origin, dir) {
        return hit.map(|h| h.0);
    }
    if a.terrain.is_some() {
        return crate::terrain::ray(a, origin, dir).map(|h| h.0);
    }
    match &a.mesh {
        Some(mesh) => {
            let inv = a.transform.matrix().inverse();
            let o = inv.transform_point3(origin);
            let d = inv.transform_vector3(dir);
            if let Some(model) = &mesh.model {
                let (c, h) = model.bounds();
                if box_hit(o - c, d, h + Vec3::splat(1e-3)).is_none() {
                    return None;
                }
                return model.ray_pick(o, d).map(|(_, t)| t);
            }
            box_hit(o, d, mesh.shape.half_extents().max(Vec3::splat(0.05)))
        }
        None => {
            let oc = origin - a.transform.position;
            let b = oc.dot(dir);
            let c = oc.length_squared() - 0.5 * 0.5;
            let disc = b * b - c;
            (disc >= 0.0 && -b - disc.sqrt() > 0.0).then(|| -b - disc.sqrt())
        }
    }
}
