use serde::{Deserialize, Serialize};

use crate::actor::Actor;
use crate::math::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerrainComponent {
    pub resolution: u32,
    pub heights: Vec<f32>,
    pub seed: u32,
    pub hills: f32,
    pub bumps: f32,
    pub flat_middle: f32,
}

impl Default for TerrainComponent {
    fn default() -> Self {
        let mut t = TerrainComponent { resolution: 96, heights: Vec::new(), seed: 1, hills: 6.0, bumps: 0.6, flat_middle: 0.15 };
        t.generate();
        t
    }
}

fn hash(x: i32, z: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (z as u32).wrapping_mul(668_265_263) ^ seed.wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0xffff) as f32 / 65535.0
}

fn noise(x: f32, z: f32, seed: u32) -> f32 {
    let (xi, zi) = (x.floor() as i32, z.floor() as i32);
    let (fx, fz) = (x - xi as f32, z - zi as f32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v) = (s(fx), s(fz));
    let a = hash(xi, zi, seed);
    let b = hash(xi + 1, zi, seed);
    let c = hash(xi, zi + 1, seed);
    let d = hash(xi + 1, zi + 1, seed);
    (a + (b - a) * u) + ((c + (d - c) * u) - (a + (b - a) * u)) * v
}

impl TerrainComponent {
    pub fn side(&self) -> usize {
        self.resolution.clamp(4, 512) as usize + 1
    }

    pub fn fix(&mut self) {
        let n = self.side() * self.side();
        if self.heights.len() != n {
            self.heights = vec![0.0; n];
        }
    }

    pub fn generate(&mut self) {
        let n = self.side();
        self.heights = vec![0.0; n * n];
        for z in 0..n {
            for x in 0..n {
                let (u, v) = (x as f32 / (n - 1) as f32, z as f32 / (n - 1) as f32);
                let mut h = 0.0;
                let mut amp = 1.0;
                let mut freq = 3.0;
                for o in 0..5 {
                    let k = if o < 2 { 1.0 } else { self.bumps };
                    h += (noise(u * freq, v * freq, self.seed.wrapping_add(o)) - 0.5) * amp * k;
                    amp *= 0.5;
                    freq *= 2.0;
                }
                let d = ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt();
                let flat = if self.flat_middle > 0.0 { (d / self.flat_middle.max(0.01)).clamp(0.0, 1.0) } else { 1.0 };
                let flat = flat * flat * (3.0 - 2.0 * flat);
                self.heights[z * n + x] = h * self.hills * flat;
            }
        }
    }

    pub fn flatten(&mut self) {
        self.fix();
        self.heights.iter_mut().for_each(|h| *h = 0.0);
    }

    fn at(&self, x: usize, z: usize) -> f32 {
        let n = self.side();
        self.heights.get(z.min(n - 1) * n + x.min(n - 1)).copied().unwrap_or(0.0)
    }

    pub fn height(&self, lx: f32, lz: f32) -> f32 {
        let n = self.side();
        if self.heights.len() != n * n {
            return 0.0;
        }
        let fx = ((lx + 0.5) * (n - 1) as f32).clamp(0.0, (n - 1) as f32);
        let fz = ((lz + 0.5) * (n - 1) as f32).clamp(0.0, (n - 1) as f32);
        let (x0, z0) = (fx.floor() as usize, fz.floor() as usize);
        let (tx, tz) = (fx - x0 as f32, fz - z0 as f32);
        let a = self.at(x0, z0);
        let b = self.at(x0 + 1, z0);
        let c = self.at(x0, z0 + 1);
        let d = self.at(x0 + 1, z0 + 1);
        let top = a + (b - a) * tx;
        let bot = c + (d - c) * tx;
        top + (bot - top) * tz
    }

    pub fn range(&self) -> (f32, f32) {
        let lo = self.heights.iter().copied().fold(f32::INFINITY, f32::min);
        let hi = self.heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        if lo.is_finite() { (lo, hi) } else { (0.0, 0.0) }
    }

    pub fn bounds(&self) -> (Vec3, Vec3) {
        let (lo, hi) = self.range();
        let mid = (lo + hi) * 0.5;
        (Vec3::new(0.0, mid, 0.0), Vec3::new(0.5, ((hi - lo) * 0.5).max(0.01), 0.5))
    }

    pub fn brush(&mut self, lx: f32, lz: f32, radius_x: f32, radius_z: f32, amount: f32, mode: Brush) {
        self.fix();
        let n = self.side();
        let target = self.height(lx, lz);
        let old = self.heights.clone();
        for z in 0..n {
            for x in 0..n {
                let (u, v) = (x as f32 / (n - 1) as f32 - 0.5, z as f32 / (n - 1) as f32 - 0.5);
                let d = (((u - lx) / radius_x.max(1e-4)).powi(2) + ((v - lz) / radius_z.max(1e-4)).powi(2)).sqrt();
                if d >= 1.0 {
                    continue;
                }
                let w = (1.0 - d * d).powi(2);
                let h = &mut self.heights[z * n + x];
                match mode {
                    Brush::Raise => *h += amount * w,
                    Brush::Lower => *h -= amount * w,
                    Brush::Flatten => *h += (target - *h) * (amount * w).min(1.0),
                    Brush::Smooth => {
                        let mut sum = 0.0;
                        let mut cnt = 0.0;
                        for (dx, dz) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (0, 0)] {
                            let (xx, zz) = (x as i32 + dx, z as i32 + dz);
                            if xx >= 0 && zz >= 0 && (xx as usize) < n && (zz as usize) < n {
                                sum += old[zz as usize * n + xx as usize];
                                cnt += 1.0;
                            }
                        }
                        *h += (sum / cnt - *h) * (amount * w).min(1.0);
                    }
                }
            }
        }
    }

    pub fn local_ray(&self, o: Vec3, d: Vec3) -> Option<f32> {
        let (c, he) = self.bounds();
        let he = he + Vec3::new(0.0, 0.05, 0.0);
        let (mut t0, mut t1) = (0.0f32, f32::INFINITY);
        for i in 0..3 {
            if d[i].abs() < 1e-9 {
                if (o[i] - c[i]).abs() > he[i] {
                    return None;
                }
            } else {
                let a = (c[i] - he[i] - o[i]) / d[i];
                let b = (c[i] + he[i] - o[i]) / d[i];
                t0 = t0.max(a.min(b));
                t1 = t1.min(a.max(b));
            }
        }
        if t1 < t0 {
            return None;
        }
        let above = |t: f32| {
            let p = o + d * t;
            p.y - self.height(p.x, p.z)
        };
        let steps = (self.side() * 3).max(32);
        let dt = (t1 - t0) / steps as f32;
        let mut prev = t0;
        if above(prev) < 0.0 {
            return Some(t0);
        }
        for i in 1..=steps {
            let t = t0 + dt * i as f32;
            if above(t) <= 0.0 {
                let (mut a, mut b) = (prev, t);
                for _ in 0..16 {
                    let m = (a + b) * 0.5;
                    if above(m) > 0.0 { a = m } else { b = m }
                }
                return Some(b);
            }
            prev = t;
        }
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brush {
    Raise,
    Lower,
    Smooth,
    Flatten,
}

impl Brush {
    pub const ALL: [Brush; 4] = [Brush::Raise, Brush::Lower, Brush::Smooth, Brush::Flatten];
    pub fn name(self) -> &'static str {
        match self {
            Brush::Raise => "Raise",
            Brush::Lower => "Lower",
            Brush::Smooth => "Smooth",
            Brush::Flatten => "Flatten",
        }
    }
}

pub fn ground(a: &Actor, world: Vec3) -> Option<(f32, Vec3)> {
    let t = a.terrain.as_ref()?;
    let inv = a.transform.matrix().inverse();
    let l = inv.transform_point3(world);
    if l.x.abs() > 0.5 || l.z.abs() > 0.5 {
        return None;
    }
    let h = t.height(l.x, l.z);
    let m = a.transform.matrix();
    let surface = m.transform_point3(Vec3::new(l.x, h, l.z));
    let e = 0.5 / (t.side() - 1) as f32;
    let px = m.transform_point3(Vec3::new(l.x + e, t.height(l.x + e, l.z), l.z));
    let pz = m.transform_point3(Vec3::new(l.x, t.height(l.x, l.z + e), l.z + e));
    let n = (pz - surface).cross(px - surface).normalize_or(Vec3::Y);
    let n = if n.y < 0.0 { -n } else { n };
    Some((surface.y, n))
}

pub fn ray(a: &Actor, origin: Vec3, dir: Vec3) -> Option<(f32, Vec3)> {
    let t = a.terrain.as_ref()?;
    let inv = a.transform.matrix().inverse();
    let hit = t.local_ray(inv.transform_point3(origin), inv.transform_vector3(dir))?;
    let p = origin + dir * hit;
    let n = ground(a, p).map_or(Vec3::Y, |g| g.1);
    Some((hit, n))
}

pub struct Grid {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<Vec2>,
    pub indices: Vec<u32>,
}

pub fn grid(t: &TerrainComponent, scale: Vec3, tile: f32) -> Grid {
    let n = t.side();
    let mut g = Grid { positions: Vec::with_capacity(n * n), normals: Vec::with_capacity(n * n), uvs: Vec::with_capacity(n * n), indices: Vec::new() };
    let step = 1.0 / (n - 1) as f32;
    for z in 0..n {
        for x in 0..n {
            let (lx, lz) = (x as f32 * step - 0.5, z as f32 * step - 0.5);
            g.positions.push(Vec3::new(lx, t.at(x, z), lz));
            let hx = (t.at(x + 1, z) - t.at(x.saturating_sub(1), z)) / (2.0 * step);
            let hz = (t.at(x, z + 1) - t.at(x, z.saturating_sub(1))) / (2.0 * step);
            g.normals.push(Vec3::new(-hx, 1.0, -hz).normalize());
            g.uvs.push(Vec2::new((lx + 0.5) * scale.x / tile.max(0.01), (lz + 0.5) * scale.z / tile.max(0.01)));
        }
    }
    for z in 0..n - 1 {
        for x in 0..n - 1 {
            let i = (z * n + x) as u32;
            let (a, b, c, d) = (i, i + 1, i + n as u32, i + n as u32 + 1);
            g.indices.extend([a, c, b, b, c, d]);
        }
    }
    g
}
