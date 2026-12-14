use serde::{Deserialize, Serialize};

use crate::math::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParticlePreset {
    Smoke,
    Fire,
    Sparks,
    Dust,
    Rain,
    Snow,
    Explosion,
    Magic,
}

impl ParticlePreset {
    pub const ALL: [ParticlePreset; 8] = [
        ParticlePreset::Smoke,
        ParticlePreset::Fire,
        ParticlePreset::Sparks,
        ParticlePreset::Dust,
        ParticlePreset::Rain,
        ParticlePreset::Snow,
        ParticlePreset::Explosion,
        ParticlePreset::Magic,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ParticlePreset::Smoke => "Smoke",
            ParticlePreset::Fire => "Fire",
            ParticlePreset::Sparks => "Sparks",
            ParticlePreset::Dust => "Dust",
            ParticlePreset::Rain => "Rain",
            ParticlePreset::Snow => "Snow",
            ParticlePreset::Explosion => "Explosion",
            ParticlePreset::Magic => "Magic",
        }
    }

    pub fn from_name(name: &str) -> Option<ParticlePreset> {
        Self::ALL.into_iter().find(|p| p.name().eq_ignore_ascii_case(name.trim()))
    }

    pub fn make(self) -> ParticleComponent {
        let d = ParticleComponent::default();
        match self {
            ParticlePreset::Smoke => d,
            ParticlePreset::Fire => ParticleComponent {
                rate: 60.0,
                lifetime: 0.9,
                speed: 1.6,
                spread: 18.0,
                gravity: -2.0,
                size: 0.45,
                end_size: 0.1,
                color: Color::rgb(1.0, 0.75, 0.2),
                end_color: Color::rgb(0.9, 0.15, 0.02),
                glow: true,
                area: Vec3::new(0.25, 0.05, 0.25),
                ..d
            },
            ParticlePreset::Sparks => ParticleComponent {
                rate: 40.0,
                lifetime: 0.7,
                speed: 6.0,
                spread: 50.0,
                gravity: 15.0,
                drag: 0.5,
                size: 0.06,
                end_size: 0.02,
                color: Color::rgb(1.0, 0.9, 0.5),
                end_color: Color::rgb(1.0, 0.4, 0.05),
                glow: true,
                area: Vec3::ZERO,
                ..d
            },
            ParticlePreset::Dust => ParticleComponent {
                rate: 8.0,
                lifetime: 6.0,
                speed: 0.15,
                spread: 180.0,
                gravity: -0.02,
                drag: 0.2,
                size: 0.05,
                end_size: 0.05,
                color: Color::rgb(0.95, 0.9, 0.8),
                end_color: Color::rgb(0.95, 0.9, 0.8),
                opacity: 0.5,
                area: Vec3::new(4.0, 2.0, 4.0),
                ..d
            },
            ParticlePreset::Rain => ParticleComponent {
                rate: 400.0,
                lifetime: 1.2,
                speed: 14.0,
                spread: 2.0,
                direction: Vec3::NEG_Y,
                gravity: 6.0,
                size: 0.03,
                end_size: 0.03,
                stretch: 8.0,
                color: Color::rgb(0.7, 0.78, 0.9),
                end_color: Color::rgb(0.7, 0.78, 0.9),
                opacity: 0.45,
                area: Vec3::new(15.0, 0.5, 15.0),
                max: 2000,
                ..d
            },
            ParticlePreset::Snow => ParticleComponent {
                rate: 120.0,
                lifetime: 8.0,
                speed: 1.2,
                spread: 15.0,
                direction: Vec3::NEG_Y,
                gravity: 0.0,
                size: 0.06,
                end_size: 0.06,
                wobble: 0.6,
                color: Color::WHITE,
                end_color: Color::WHITE,
                opacity: 0.9,
                area: Vec3::new(15.0, 0.5, 15.0),
                max: 2000,
                ..d
            },
            ParticlePreset::Explosion => ParticleComponent {
                rate: 0.0,
                burst: 80,
                looping: false,
                lifetime: 1.1,
                speed: 9.0,
                spread: 180.0,
                gravity: 2.0,
                drag: 3.0,
                size: 0.7,
                end_size: 1.6,
                color: Color::rgb(1.0, 0.8, 0.3),
                end_color: Color::rgb(0.25, 0.22, 0.2),
                glow: true,
                ..d
            },
            ParticlePreset::Magic => ParticleComponent {
                rate: 30.0,
                lifetime: 1.6,
                speed: 0.8,
                spread: 180.0,
                gravity: -0.6,
                drag: 1.0,
                size: 0.1,
                end_size: 0.0,
                wobble: 0.8,
                color: Color::rgb(0.6, 0.8, 1.0),
                end_color: Color::rgb(0.8, 0.3, 1.0),
                glow: true,
                area: Vec3::splat(0.4),
                ..d
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParticleComponent {
    pub enabled: bool,
    pub looping: bool,
    pub rate: f32,
    pub burst: u32,
    pub lifetime: f32,
    pub speed: f32,
    pub spread: f32,
    pub direction: Vec3,
    pub gravity: f32,
    pub drag: f32,
    pub wobble: f32,
    pub size: f32,
    pub end_size: f32,
    pub stretch: f32,
    pub color: Color,
    pub end_color: Color,
    pub opacity: f32,
    pub glow: bool,
    pub area: Vec3,
    pub max: u32,
    pub local: bool,
}

impl Default for ParticleComponent {
    fn default() -> Self {
        ParticleComponent {
            enabled: true,
            looping: true,
            rate: 12.0,
            burst: 0,
            lifetime: 3.0,
            speed: 1.0,
            spread: 20.0,
            direction: Vec3::Y,
            gravity: -0.3,
            drag: 0.4,
            wobble: 0.2,
            size: 0.5,
            end_size: 1.6,
            stretch: 0.0,
            color: Color::rgb(0.55, 0.55, 0.55),
            end_color: Color::rgb(0.35, 0.35, 0.37),
            opacity: 0.6,
            glow: false,
            area: Vec3::splat(0.1),
            max: 500,
            local: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Particle {
    pub pos: Vec3,
    pub vel: Vec3,
    pub age: f32,
    pub life: f32,
    pub seed: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Emitter {
    pub list: Vec<Particle>,
    pub carry: f32,
    pub started: bool,
    pub rng: u64,
    pub queued: u32,
}

impl Emitter {
    fn rand(&mut self) -> f32 {
        if self.rng == 0 {
            self.rng = 0x2545_f491_4f6c_dd1d;
        }
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        (x >> 40) as f32 / (1u64 << 24) as f32
    }

    fn spawn(&mut self, c: &ParticleComponent, t: &Transform) {
        if self.list.len() >= c.max.max(1) as usize {
            return;
        }
        let r = |e: &mut Emitter| e.rand() * 2.0 - 1.0;
        let local = Vec3::new(r(self) * c.area.x, r(self) * c.area.y, r(self) * c.area.z);
        let pos = if c.local { local } else { t.point(local) };
        let base = if c.local { c.direction } else { t.quat() * c.direction };
        let base = base.normalize_or(Vec3::Y);
        let cone = (c.spread.clamp(0.0, 180.0)).to_radians();
        let cos_t = 1.0 - self.rand() * (1.0 - cone.cos());
        let sin_t = (1.0 - cos_t * cos_t).max(0.0).sqrt();
        let phi = self.rand() * std::f32::consts::TAU;
        let (u, v) = base.any_orthonormal_pair();
        let dir = base * cos_t + (u * phi.cos() + v * phi.sin()) * sin_t;
        let speed = c.speed * (0.75 + self.rand() * 0.5);
        let life = c.lifetime.max(0.05) * (0.8 + self.rand() * 0.4);
        let seed = self.rand();
        self.list.push(Particle { pos, vel: dir * speed, age: 0.0, life, seed });
    }

    pub fn burst(&mut self, n: u32) {
        self.queued = self.queued.saturating_add(n);
    }

    pub fn tick(&mut self, c: &ParticleComponent, t: &Transform, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        if !self.started {
            self.started = true;
            if c.enabled {
                self.queued += c.burst;
            }
        }
        for _ in 0..self.queued.min(4000) {
            self.spawn(c, t);
        }
        self.queued = 0;
        if c.enabled && c.looping && c.rate > 0.0 {
            self.carry += c.rate * dt;
            let n = self.carry.floor();
            self.carry -= n;
            for _ in 0..(n as u32).min(2000) {
                self.spawn(c, t);
            }
        }
        let drag = (-c.drag.max(0.0) * dt).exp();
        let g = Vec3::new(0.0, -c.gravity, 0.0);
        for p in &mut self.list {
            p.age += dt;
            p.vel = p.vel * drag + g * dt;
            if c.wobble > 0.0 {
                let w = p.age * 2.3 + p.seed * 40.0;
                p.vel += Vec3::new(w.sin(), 0.0, (w * 1.3).cos()) * c.wobble * dt;
            }
            p.pos += p.vel * dt;
        }
        self.list.retain(|p| p.age < p.life);
    }
}

pub struct Sprite {
    pub pos: Vec3,
    pub size: f32,
    pub stretch: Vec3,
    pub color: [f32; 4],
}

pub fn sprites(c: &ParticleComponent, t: &Transform, e: &Emitter) -> Vec<Sprite> {
    e.list
        .iter()
        .map(|p| {
            let k = (p.age / p.life).clamp(0.0, 1.0);
            let col = c.color.lerp(c.end_color, k);
            let fade = (k * 10.0).min(1.0) * (1.0 - k).powf(0.8);
            let size = (c.size + (c.end_size - c.size) * k).max(0.0) * (0.8 + p.seed * 0.4);
            let pos = if c.local { t.point(p.pos) } else { p.pos };
            let vel = if c.local { t.quat() * p.vel } else { p.vel };
            let stretch = if c.stretch > 0.0 { vel * (c.stretch * 0.02) } else { Vec3::ZERO };
            Sprite { pos, size, stretch, color: [col.r, col.g, col.b, (c.opacity * fade).clamp(0.0, 1.0)] }
        })
        .collect()
}
