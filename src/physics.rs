
use std::collections::HashSet;

use crate::actor::*;
use crate::math::*;
use crate::world::World;

#[derive(Clone, Copy, Debug)]
pub enum Bounds {
    Box { center: Vec3, half: Vec3 },
    Sphere { center: Vec3, radius: f32 },
}

impl Bounds {
    pub fn center(&self) -> Vec3 {
        match *self {
            Bounds::Box { center, .. } | Bounds::Sphere { center, .. } => center,
        }
    }

    fn moved_to(self, c: Vec3) -> Bounds {
        match self {
            Bounds::Box { half, .. } => Bounds::Box { center: c, half },
            Bounds::Sphere { radius, .. } => Bounds::Sphere { center: c, radius },
        }
    }
}

pub fn bounds_of(a: &Actor) -> Option<Bounds> {
    if let Some((center, half)) = crate::ragdoll::hitbox(a) {
        return Some(Bounds::Box { center, half });
    }
    let mesh = a.mesh.as_ref()?;
    let (local_center, local_half) = a.local_bounds();
    let he = local_half * a.transform.scale.abs();
    let center = a.transform.matrix().transform_point3(local_center);
    if mesh.model.is_none()
        && mesh.shape == Shape::Sphere
        && (he.max_element() - he.min_element()) <= 0.02 * he.max_element()
    {
        return Some(Bounds::Sphere { center, radius: he.max_element() });
    }
    let m = Mat3::from_quat(a.transform.quat());
    let half = m.x_axis.abs() * he.x + m.y_axis.abs() * he.y + m.z_axis.abs() * he.z;
    Some(Bounds::Box { center, half })
}

pub fn contact(a: Bounds, b: Bounds) -> Option<(Vec3, f32)> {
    match (a, b) {
        (Bounds::Box { center: ca, half: ha }, Bounds::Box { center: cb, half: hb }) => {
            let d = ca - cb;
            let overlap = (ha + hb) - d.abs();
            if overlap.min_element() <= 0.0 {
                return None;
            }
            let (axis, depth) = if overlap.x < overlap.y && overlap.x < overlap.z {
                (Vec3::X * d.x.signum(), overlap.x)
            } else if overlap.y < overlap.z {
                (Vec3::Y * d.y.signum(), overlap.y)
            } else {
                (Vec3::Z * d.z.signum(), overlap.z)
            };
            Some((axis, depth))
        }
        (Bounds::Sphere { center, radius }, Bounds::Box { center: cb, half }) => {
            sphere_box(center, radius, cb, half)
        }
        (Bounds::Box { center: ca, half }, Bounds::Sphere { center, radius }) => {
            sphere_box(center, radius, ca, half).map(|(n, d)| (-n, d))
        }
        (Bounds::Sphere { center: ca, radius: ra }, Bounds::Sphere { center: cb, radius: rb }) => {
            let d = ca - cb;
            let dist = d.length();
            if dist >= ra + rb {
                return None;
            }
            let n = if dist > 1e-5 { d / dist } else { Vec3::Y };
            Some((n, ra + rb - dist))
        }
    }
}

fn sphere_box(c: Vec3, r: f32, bc: Vec3, bh: Vec3) -> Option<(Vec3, f32)> {
    let q = c.clamp(bc - bh, bc + bh);
    let diff = c - q;
    let dist = diff.length();
    if dist >= r {
        return None;
    }
    if dist > 1e-5 {
        return Some((diff / dist, r - dist));
    }
    contact(Bounds::Box { center: c, half: Vec3::splat(r) }, Bounds::Box { center: bc, half: bh })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Touch {
    pub a: ActorId,
    pub b: ActorId,
    pub trigger: bool,
}

fn touch(a: ActorId, b: ActorId, trigger: bool) -> Touch {
    if a < b { Touch { a, b, trigger } } else { Touch { a: b, b: a, trigger } }
}

pub(crate) fn step(world: &mut World, dt: f32) -> HashSet<Touch> {
    let gravity = world.settings.gravity;
    let n = world.actors.len();
    let mut touches = HashSet::new();
    let mut bounds: Vec<Option<Bounds>> = world
        .actors
        .iter()
        .map(|a| {
            if a.collision == Collision::None || a.rt.pending_destroy || a.is_template() || a.terrain.is_some() { None } else { bounds_of(a) }
        })
        .collect();
    let offsets: Vec<Vec3> =
        world.actors.iter().zip(&bounds).map(|(a, b)| b.map_or(Vec3::ZERO, |b| b.center() - a.transform.position)).collect();

    let terrains: Vec<usize> = (0..n).filter(|&j| world.actors[j].terrain.is_some() && world.actors[j].collision == Collision::Block && !world.actors[j].rt.pending_destroy).collect();
    for i in 0..n {
        if !world.actors[i].is_dynamic() || world.actors[i].rt.pending_destroy {
            continue;
        }
        let id = world.actors[i].id;
        let blocks = world.actors[i].collision == Collision::Block;
        let (gscale, bounce, friction) = {
            let p = world.actors[i].physics.as_ref().unwrap();
            (p.gravity_scale, p.bounciness, p.friction)
        };
        let mut pos = world.actors[i].transform.position;
        let mut vel = world.actors[i].physics.as_ref().unwrap().velocity;

        if let Some(g) = world.actors[i].rt.ground {
            if let Some(ga) = world.get(g) {
                if !ga.is_dynamic() {
                    pos += ga.transform.position - ga.rt.frame_start;
                }
            }
        }

        vel.y -= gravity * gscale * dt;
        let mut grounded = false;
        let mut ground = None;
        let steps = ((vel.length() * dt) / 0.15).ceil().clamp(1.0, 8.0) as usize;
        let sdt = dt / steps as f32;
        let shape = bounds[i];
        for _ in 0..steps {
            pos += vel * sdt;
            let (Some(shape), true) = (shape, blocks) else { continue };
            for j in 0..n {
                if j == i || world.actors[j].collision != Collision::Block || world.actors[j].is_dynamic() || world.actors[j].rt.ragdoll.is_some() {
                    continue;
                }
                let Some(other) = bounds[j] else { continue };
                if let Some((normal, depth)) = contact(shape.moved_to(pos + offsets[i]), other) {
                    pos += normal * depth;
                    let vn = vel.dot(normal);
                    if vn < 0.0 {
                        let e = if -vn > 2.0 { bounce } else { 0.0 };
                        vel -= normal * vn * (1.0 + e);
                    }
                    if normal.y > 0.6 {
                        grounded = true;
                        ground = Some(world.actors[j].id);
                        let k = (1.0 - friction * 8.0 * sdt).max(0.0);
                        vel.x *= k;
                        vel.z *= k;
                    }
                    touches.insert(touch(id, world.actors[j].id, false));
                }
            }
            for &j in &terrains {
                let (c, below) = match shape.moved_to(pos + offsets[i]) {
                    Bounds::Box { center, half } => (center, half.y),
                    Bounds::Sphere { center, radius } => (center, radius),
                };
                let foot = c - Vec3::Y * below;
                let Some((gy, gn)) = crate::terrain::ground(&world.actors[j], foot) else { continue };
                if foot.y >= gy {
                    continue;
                }
                pos.y += gy - foot.y;
                if vel.y < 0.0 {
                    let e = if -vel.y > 2.0 { bounce } else { 0.0 };
                    vel.y = -vel.y * e;
                }
                if gn.y > 0.6 {
                    grounded = true;
                    ground = Some(world.actors[j].id);
                    let k = (1.0 - friction * 8.0 * sdt).max(0.0);
                    vel.x *= k;
                    vel.z *= k;
                }
                touches.insert(touch(id, world.actors[j].id, false));
            }
        }
        let a = &mut world.actors[i];
        a.transform.position = pos;
        a.physics.as_mut().unwrap().velocity = vel;
        a.rt.grounded = grounded;
        a.rt.ground = ground;
        bounds[i] = bounds[i].map(|b| b.moved_to(pos + offsets[i]));
    }

    for i in 0..n {
        for j in (i + 1)..n {
            let (ai, aj) = (&world.actors[i], &world.actors[j]);
            if !ai.is_dynamic() || !aj.is_dynamic() {
                continue;
            }
            if ai.collision != Collision::Block || aj.collision != Collision::Block {
                continue;
            }
            let (Some(bi), Some(bj)) = (bounds[i], bounds[j]) else { continue };
            let Some((normal, depth)) = contact(bi, bj) else { continue };
            let pi = ai.physics.as_ref().unwrap();
            let pj = aj.physics.as_ref().unwrap();
            let wi = 1.0 / pi.mass.max(0.01);
            let wj = 1.0 / pj.mass.max(0.01);
            let e = pi.bounciness.max(pj.bounciness);
            let vr = (pi.velocity - pj.velocity).dot(normal);
            let (idi, idj) = (ai.id, aj.id);
            let push = normal * depth / (wi + wj);
            let jimp = if vr < 0.0 { -(1.0 + e) * vr / (wi + wj) } else { 0.0 };
            {
                let a = &mut world.actors[i];
                a.transform.position += push * wi;
                a.physics.as_mut().unwrap().velocity += normal * jimp * wi;
                if normal.y > 0.6 {
                    a.rt.grounded = true;
                    a.rt.ground = Some(idj);
                }
            }
            {
                let b = &mut world.actors[j];
                b.transform.position -= push * wj;
                b.physics.as_mut().unwrap().velocity -= normal * jimp * wj;
                if normal.y < -0.6 {
                    b.rt.grounded = true;
                    b.rt.ground = Some(idi);
                }
            }
            bounds[i] = bounds[i].map(|b| b.moved_to(world.actors[i].transform.position + offsets[i]));
            bounds[j] = bounds[j].map(|b| b.moved_to(world.actors[j].transform.position + offsets[j]));
            touches.insert(touch(idi, idj, false));
        }
    }

    for i in 0..n {
        for j in (i + 1)..n {
            let (ai, aj) = (&world.actors[i], &world.actors[j]);
            let trigger = ai.collision == Collision::Overlap || aj.collision == Collision::Overlap;
            if !trigger {
                continue;
            }
            let (Some(bi), Some(bj)) = (bounds[i], bounds[j]) else { continue };
            if contact(bi, bj).is_some() {
                touches.insert(touch(ai.id, aj.id, true));
            }
        }
    }
    touches
}
