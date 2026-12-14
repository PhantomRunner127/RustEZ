use crate::actor::{Actor, Collision};
use crate::math::*;
use crate::physics::{Bounds, bounds_of};
use crate::world::World;

#[derive(Clone, Debug, Default)]
pub struct Topple {
    axis: Vec3,
    angle: f32,
    spin: f32,
    yaw: f32,
    height: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Ragdoll {
    pub pts: Vec<Vec3>,
    prev: Vec<Vec3>,
    links: Vec<(usize, usize, f32)>,
    rad: Vec<f32>,
    pub topple: Option<Topple>,
    pub was_simulating: bool,
}

fn rig_of(a: &Actor) -> Option<&crate::rig::Rig> {
    a.mesh.as_ref()?.model.as_ref()?.rig.as_ref().filter(|r| !r.bones.is_empty())
}

pub fn start(a: &mut Actor, push: Vec3) {
    if let Some(r) = a.rt.ragdoll.as_mut() {
        if push != Vec3::ZERO {
            if let Some(t) = r.topple.as_mut() {
                t.spin += Vec3::new(push.x, 0.0, push.z).length() / t.height;
            } else {
                for p in &mut r.prev {
                    *p -= push / 60.0;
                }
            }
        }
        return;
    }
    let was_simulating = a.physics.as_ref().is_some_and(|p| p.simulate);
    crate::anim::stop(a);
    let mut r = Ragdoll { was_simulating, ..Default::default() };
    if let Some(joints) = rig_of(a).map(|rig| (rig.posed_joints(), rig.bones.iter().map(|b| b.parent).collect::<Vec<_>>())) {
        let (joints, parents) = joints;
        if let Some(p) = a.physics.as_mut() {
            p.simulate = false;
            p.velocity = Vec3::ZERO;
        }
        let m = a.transform.matrix();
        for (i, (h, t)) in joints.iter().enumerate() {
            r.pts.push(m.transform_point3(*h));
            r.pts.push(m.transform_point3(*t));
            let len = r.pts[2 * i].distance(r.pts[2 * i + 1]);
            r.links.push((2 * i, 2 * i + 1, len));
            if let Some(p) = parents[i].filter(|&p| p < i) {
                let d = r.pts[2 * i].distance(r.pts[2 * p + 1]);
                r.links.push((2 * i, 2 * p + 1, d));
                let span = r.pts[2 * i + 1].distance(r.pts[2 * p]);
                r.links.push((2 * i + 1, 2 * p, -span * 0.6));
            }
        }
        let bones = joints.len();
        let names: Vec<String> = rig_of(a).map(|rig| rig.bones.iter().map(|b| b.name.to_lowercase()).collect()).unwrap_or_default();
        let lo = r.pts.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        let hi = r.pts.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
        let body = (hi - lo).max(0.3);
        let has = |i: usize, keys: &[&str]| names.get(i).is_some_and(|n| keys.iter().any(|k| n.contains(k)));
        r.rad = (0..bones)
            .map(|i| {
                let len = r.pts[2 * i].distance(r.pts[2 * i + 1]);
                if has(i, &["spine", "chest", "hip", "pelvis", "torso", "root", "body"]) {
                    body * 0.075
                } else if has(i, &["head"]) {
                    body * 0.06
                } else if has(i, &["thigh", "upleg", "upperleg"]) {
                    body * 0.045
                } else {
                    (len * 0.25).clamp(body * 0.02, body * 0.05)
                }
            })
            .collect();
        let dt = 1.0 / 60.0;
        let flat = Vec3::new(push.x, 0.0, push.z);
        let lean = if flat.length_squared() > 1.0 { flat.normalize() } else { -a.transform.forward() };
        let lo = r.pts.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        let hi = r.pts.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
        let tall = (hi - lo).max(0.1);
        r.prev = r
            .pts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let tip = lean * 3.0 * ((p.y - lo) / tall);
                *p - (push * (0.7 + 0.3 * ((i % 3) as f32 / 2.0)) + tip) * dt
            })
            .collect();
    } else {
        let flat = Vec3::new(push.x, 0.0, push.z);
        let dir = if flat.length_squared() > 1.0 { flat.normalize() } else { -a.transform.forward() };
        let axis = Vec3::Y.cross(dir).normalize_or(Vec3::X);
        if let Some(p) = a.physics.as_mut() {
            p.velocity += push;
        }
        let height = (a.local_half_extents().y * a.transform.scale.y.abs() * 2.0).max(0.2);
        let spin = 0.9 + flat.length() / height;
        r.topple = Some(Topple { axis, angle: 0.0, spin, yaw: a.transform.rotation.y, height });
    }
    a.rt.ragdoll = Some(r);
}

pub fn stop(a: &mut Actor) {
    let Some(r) = a.rt.ragdoll.take() else { return };
    if r.was_simulating {
        if let Some(p) = a.physics.as_mut() {
            p.simulate = true;
        }
    }
    if let Some(rig) = a.mesh.as_mut().and_then(|m| m.model.as_mut()).and_then(|m| m.rig.as_mut()) {
        rig.reset_pose();
    }
    if r.topple.is_some() {
        a.transform.rotation.x = 0.0;
        a.transform.rotation.z = 0.0;
    }
}

fn push_out(p: Vec3, b: &Bounds) -> Option<Vec3> {
    match *b {
        Bounds::Box { center, half } => {
            let d = p - center;
            let over = half - d.abs();
            if over.min_element() <= 0.0 {
                return None;
            }
            Some(if over.x < over.y && over.x < over.z {
                Vec3::X * d.x.signum() * over.x
            } else if over.y < over.z {
                Vec3::Y * d.y.signum() * over.y
            } else {
                Vec3::Z * d.z.signum() * over.z
            })
        }
        Bounds::Sphere { center, radius } => {
            let d = p - center;
            let l = d.length();
            (l < radius).then(|| d.normalize_or(Vec3::Y) * (radius - l))
        }
    }
}

pub fn tick(world: &mut World, dt: f32) {
    if !world.actors.iter().any(|a| a.rt.ragdoll.is_some()) || dt <= 0.0 {
        return;
    }
    let gravity = world.settings.gravity;
    let solid: Vec<(crate::actor::ActorId, Bounds)> = world
        .actors
        .iter()
        .filter(|a| a.collision == Collision::Block && a.rt.ragdoll.is_none() && !a.is_dynamic() && !a.is_template() && a.terrain.is_none() && a.ui.is_none())
        .filter_map(|a| bounds_of(a).map(|b| (a.id, b)))
        .collect();
    let terrains: Vec<Actor> = world.actors.iter().filter(|a| a.terrain.is_some()).cloned().collect();
    for a in world.actors.iter_mut().filter(|a| a.rt.ragdoll.is_some()) {
        let mut r = a.rt.ragdoll.take().unwrap();
        if let Some(t) = r.topple.as_mut() {
            let limit = 88f32.to_radians();
            if t.angle < limit {
                let accel = 1.5 * gravity / t.height * t.angle.sin().max(0.05);
                let yaw = rotation_quat(Vec3::new(0.0, t.yaw, 0.0));
                let old = Quat::from_axis_angle(t.axis, t.angle) * yaw;
                t.spin += accel * dt;
                t.angle = (t.angle + t.spin * dt).min(limit);
                let q = Quat::from_axis_angle(t.axis, t.angle) * yaw;
                let half = Vec3::Y * t.height * 0.5;
                a.transform.position += q * half - old * half;
                let (y, x, z) = q.to_euler(EulerRot::YXZ);
                a.transform.rotation = Vec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees());
            }
            a.rt.ragdoll = Some(r);
            continue;
        }
        let steps = 3;
        let sdt = dt / steps as f32;
        let n = r.pts.len();
        let rad: Vec<f32> = (0..n).map(|i| r.rad.get(i / 2).copied().unwrap_or(0.05) * 0.8).collect();
        for _ in 0..steps {
            for i in 0..n {
                let p = r.pts[i];
                let v = (p - r.prev[i]) * 0.998;
                r.prev[i] = p;
                r.pts[i] = p + v + Vec3::new(0.0, -gravity * sdt * sdt, 0.0);
            }
            let mut touch = vec![Vec3::ZERO; n];
            for _ in 0..6 {
                for &(i, j, len) in &r.links {
                    let d = r.pts[j] - r.pts[i];
                    let l = d.length().max(1e-5);
                    if len < 0.0 && l >= -len {
                        continue;
                    }
                    let target = len.abs();
                    let fix = d * ((l - target) / l * 0.5);
                    r.pts[i] += fix;
                    r.pts[j] -= fix;
                }
                for i in 0..n {
                    for (_, b) in &solid {
                        let grown = match *b {
                            Bounds::Box { center, half } => Bounds::Box { center, half: half + Vec3::splat(rad[i]) },
                            Bounds::Sphere { center, radius } => Bounds::Sphere { center, radius: radius + rad[i] },
                        };
                        if let Some(out) = push_out(r.pts[i], &grown) {
                            r.pts[i] += out;
                            touch[i] = out.normalize_or(Vec3::Y);
                        }
                    }
                    for t in &terrains {
                        if let Some((y, gn)) = crate::terrain::ground(t, r.pts[i]) {
                            if r.pts[i].y < y + rad[i] {
                                r.pts[i].y = y + rad[i];
                                touch[i] = gn;
                            }
                        }
                    }
                }
            }
            let cap = 25.0 * sdt;
            for i in 0..n {
                let v = r.pts[i] - r.prev[i];
                if v.length() > cap {
                    r.prev[i] = r.pts[i] - v.normalize() * cap;
                }
            }
            let keep = (1.0 - 6.0 * sdt).max(0.0);
            for i in 0..n {
                let nrm = touch[i];
                if nrm == Vec3::ZERO {
                    continue;
                }
                let v = r.pts[i] - r.prev[i];
                let vn = v.dot(nrm);
                let tangent = v - nrm * vn;
                let normal = nrm * vn.clamp(0.0, 2.0 * sdt);
                r.prev[i] = r.pts[i] - tangent * keep - normal;
            }
        }
        pose_from(a, &r);
        a.rt.ragdoll = Some(r);
    }
}

fn pose_from(a: &mut Actor, r: &Ragdoll) {
    let inv = a.transform.matrix().inverse();
    let Some(rig) = a.mesh.as_mut().and_then(|m| m.model.as_mut()).and_then(|m| m.rig.as_mut()) else { return };
    let mut world_rot: Vec<Quat> = Vec::with_capacity(rig.bones.len());
    for i in 0..rig.bones.len() {
        if 2 * i + 1 >= r.pts.len() {
            break;
        }
        let parent = rig.bones[i].parent.filter(|&p| p < i);
        let qp = parent.map_or(Quat::IDENTITY, |p| world_rot[p]);
        let b = &rig.bones[i];
        let rest = (b.tail - b.head).normalize_or(Vec3::Y);
        let head = inv.transform_point3(r.pts[2 * i]);
        let tail = inv.transform_point3(r.pts[2 * i + 1]);
        let want = (tail - head).normalize_or(rest);
        let q = Quat::from_rotation_arc(rest, (qp.inverse() * want).normalize_or(rest));
        let (y, x, z) = q.to_euler(EulerRot::YXZ);
        let bone = &mut rig.bones[i];
        bone.pose = Vec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees());
        bone.offset = if parent.is_none() { head - bone.head } else { Vec3::ZERO };
        world_rot.push(qp * q);
    }
}

pub fn hitbox(a: &Actor) -> Option<(Vec3, Vec3)> {
    let r = a.rt.ragdoll.as_ref().filter(|r| !r.pts.is_empty())?;
    let lo = r.pts.iter().copied().fold(Vec3::splat(f32::INFINITY), Vec3::min);
    let hi = r.pts.iter().copied().fold(Vec3::splat(f32::NEG_INFINITY), Vec3::max);
    let pad = Vec3::splat(0.12);
    Some(((lo + hi) * 0.5, (hi - lo) * 0.5 + pad))
}

pub fn ray(a: &Actor, o: Vec3, d: Vec3) -> Option<Option<(f32, Vec3)>> {
    let r = a.rt.ragdoll.as_ref().filter(|r| r.topple.is_none() && !r.pts.is_empty())?;
    let dl = d.length().max(1e-6);
    let dn = d / dl;
    let mut best: Option<(f32, Vec3)> = None;
    for i in 0..r.pts.len() / 2 {
        let (p, q) = (r.pts[2 * i], r.pts[2 * i + 1]);
        let seg = q - p;
        let rad = (seg.length() * 0.3).clamp(0.07, 0.3);
        let w = o - p;
        let (aa, bb, cc, dd, ee) = (1.0, dn.dot(seg), seg.length_squared().max(1e-8), dn.dot(w), seg.dot(w));
        let den = aa * cc - bb * bb;
        let mut s = if den.abs() > 1e-8 { ((bb * ee - cc * dd) / den).max(0.0) } else { 0.0 };
        let mut u = ((bb * s + ee) / cc).clamp(0.0, 1.0);
        s = (u * bb - dd).max(0.0);
        u = ((bb * s + ee) / cc).clamp(0.0, 1.0);
        let on_seg = p + seg * u;
        let near = o + dn * s;
        let gap = near.distance(on_seg);
        if gap >= rad {
            continue;
        }
        let back = (rad * rad - gap * gap).sqrt();
        let t = (s - back).max(0.0);
        if best.is_none_or(|b| t / dl < b.0) {
            let hit = o + dn * t;
            best = Some((t / dl, (hit - on_seg).normalize_or(-dn)));
        }
    }
    Some(best)
}
