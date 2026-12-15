
use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::actor::Shape;
use crate::math::*;

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

pub const MODEL_DIR: &str = crate::paths::MODEL_DIR;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Face {
    pub v: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uv_offset: Option<Vec2>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uv: Option<Vec<Vec2>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
}

impl Face {
    pub fn new(v: Vec<u32>) -> Self {
        Face { v, texture: None, color: None, uv_offset: None, uv: None, opacity: None }
    }
    fn with(&self, v: Vec<u32>) -> Face {
        Face { v, texture: self.texture.clone(), color: self.color, uv_offset: self.uv_offset, uv: None, opacity: self.opacity }
    }
    fn edges(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        (0..self.v.len()).map(|i| (self.v[i], self.v[(i + 1) % self.v.len()]))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Model {
    pub points: Vec<Vec3>,
    pub faces: Vec<Face>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub smooth: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rig: Option<crate::rig::Rig>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clips: Vec<crate::anim::Clip>,
}

impl Model {
    pub fn posed(&self) -> Option<Model> {
        let rig = self.rig.as_ref().filter(|r| !r.hold && r.is_posed())?;
        Some(Model { points: rig.skin(&self.points), faces: self.faces.clone(), smooth: self.smooth, rig: None, clips: Vec::new() })
    }

    pub fn from_shape(shape: Shape) -> Model {
        Model::primitive(shape, 16)
    }

    pub fn primitive(shape: Shape, sides: u32) -> Model {
        let segs = sides.clamp(3, 64);
        let mut m = match shape {
            Shape::Cube => Model::cuboid(Vec3::splat(0.5)),
            Shape::Plane => Model {
                points: vec![
                    Vec3::new(-0.5, 0.0, -0.5),
                    Vec3::new(-0.5, 0.0, 0.5),
                    Vec3::new(0.5, 0.0, 0.5),
                    Vec3::new(0.5, 0.0, -0.5),
                ],
                faces: vec![Face::new(vec![0, 1, 2, 3])],
                rig: None,
                smooth: 0.0,
                clips: Vec::new(),
            },
            Shape::Cylinder => Model::lathe(&[(0.5, -0.5), (0.5, 0.5)], segs, true, true),
            Shape::Cone => Model::lathe(&[(0.5, -0.5), (0.0, 0.5)], segs, true, false),
            Shape::Sphere | Shape::Capsule => {
                let stretch = if shape == Shape::Capsule { 0.5 } else { 0.0 };
                let rings = (segs / 2).max(2) & !1;
                let mut profile = Vec::new();
                for i in 1..rings {
                    let theta = std::f32::consts::PI * i as f32 / rings as f32;
                    let off = if i < rings / 2 { stretch } else if i > rings / 2 { -stretch } else { 0.0 };
                    profile.push((0.5 * theta.sin(), 0.5 * theta.cos() + off));
                    if i == rings / 2 && stretch > 0.0 {
                        profile.pop();
                        profile.push((0.5, stretch));
                        profile.push((0.5, -stretch));
                    }
                }
                let mut m = Model::lathe(&profile, segs, false, false);
                let top = m.points.len() as u32;
                m.points.push(Vec3::new(0.0, 0.5 + stretch, 0.0));
                let bottom = top + 1;
                m.points.push(Vec3::new(0.0, -0.5 - stretch, 0.0));
                let last_ring = (profile.len() as u32 - 1) * segs;
                for j in 0..segs {
                    let k = (j + 1) % segs;
                    m.faces.push(Face::new(vec![top, k, j]));
                    m.faces.push(Face::new(vec![bottom, last_ring + j, last_ring + k]));
                }
                m
            }
        };
        if !matches!(shape, Shape::Cube | Shape::Plane) {
            m.smooth = 50.0;
        }
        m
    }

    pub fn torus(sides: u32, tube: f32) -> Model {
        let segs = sides.clamp(3, 64);
        let around = (segs / 2).max(3);
        let r = 0.25 * tube.clamp(0.05, 0.95);
        let big = 0.5 - r;
        let mut m = Model { smooth: 50.0, ..Default::default() };
        for i in 0..segs {
            let a = std::f32::consts::TAU * i as f32 / segs as f32;
            for j in 0..around {
                let b = std::f32::consts::TAU * j as f32 / around as f32;
                let d = big + r * b.cos();
                m.points.push(Vec3::new(a.cos() * d, r * b.sin(), a.sin() * d));
            }
        }
        let at = |i: u32, j: u32| (i % segs) * around + (j % around);
        for i in 0..segs {
            for j in 0..around {
                m.faces.push(Face::new(vec![at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)]));
            }
        }
        m
    }

    pub fn cuboid(h: Vec3) -> Model {
        let points = (0..8)
            .map(|k| Vec3::new(if k & 1 == 0 { -h.x } else { h.x }, if k & 2 == 0 { -h.y } else { h.y }, if k & 4 == 0 { -h.z } else { h.z }))
            .collect();
        let quads = [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];
        Model { points, faces: quads.iter().map(|q| Face::new(q.to_vec())).collect(), smooth: 0.0, rig: None, clips: Vec::new() }
    }

    fn lathe(profile: &[(f32, f32)], segs: u32, bottom_cap: bool, top_cap: bool) -> Model {
        let mut m = Model::default();
        let profile: Vec<(f32, f32)> = profile.to_vec();
        let profile: Vec<(f32, f32)> = if profile.first().map(|p| p.1) < profile.last().map(|p| p.1) {
            profile.into_iter().rev().collect()
        } else {
            profile
        };
        let mut apex = None;
        for (ri, &(r, y)) in profile.iter().enumerate() {
            if r <= 1e-5 && ri == 0 {
                apex = Some(m.points.len() as u32);
                m.points.push(Vec3::new(0.0, y, 0.0));
                continue;
            }
            for j in 0..segs {
                let a = std::f32::consts::TAU * j as f32 / segs as f32;
                m.points.push(Vec3::new(a.cos() * r, y, a.sin() * r));
            }
        }
        let ring = |i: u32| if apex.is_some() { 1 + (i - 1) * segs } else { i * segs };
        let rings = profile.len() as u32;
        for i in 0..rings - 1 {
            for j in 0..segs {
                let k = (j + 1) % segs;
                if i == 0 && apex.is_some() {
                    let lo = ring(1);
                    m.faces.push(Face::new(vec![apex.unwrap(), lo + k, lo + j]));
                } else {
                    let (hi, lo) = (ring(i), ring(i + 1));
                    m.faces.push(Face::new(vec![hi + j, hi + k, lo + k, lo + j]));
                }
            }
        }
        if top_cap && apex.is_none() {
            m.faces.push(Face::new((0..segs).rev().map(|j| ring(0) + j).collect()));
        }
        if bottom_cap {
            let lo = ring(rings - 1);
            m.faces.push(Face::new((0..segs).map(|j| lo + j).collect()));
        }
        m
    }


    pub fn bounds(&self) -> (Vec3, Vec3) {
        if self.points.is_empty() {
            return (Vec3::ZERO, Vec3::splat(0.05));
        }
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for p in &self.points {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        ((lo + hi) * 0.5, ((hi - lo) * 0.5).max(Vec3::splat(0.005)))
    }

    pub fn face_center(&self, f: usize) -> Vec3 {
        let v = &self.faces[f].v;
        v.iter().map(|i| self.points[*i as usize]).sum::<Vec3>() / v.len().max(1) as f32
    }

    pub fn face_normal(&self, f: usize) -> Vec3 {
        let v = &self.faces[f].v;
        let mut n = Vec3::ZERO;
        for i in 0..v.len() {
            let a = self.points[v[i] as usize];
            let b = self.points[v[(i + 1) % v.len()] as usize];
            n += Vec3::new((a.y - b.y) * (a.z + b.z), (a.z - b.z) * (a.x + b.x), (a.x - b.x) * (a.y + b.y));
        }
        n.normalize_or_zero()
    }

    pub fn triangles(&self, f: usize) -> impl Iterator<Item = [u32; 3]> + '_ {
        let v = &self.faces[f].v;
        (1..v.len().saturating_sub(1)).map(move |i| [v[0], v[i], v[i + 1]])
    }

    pub fn ray_pick(&self, origin: Vec3, dir: Vec3) -> Option<(usize, f32)> {
        let mut best: Option<(usize, f32)> = None;
        for f in 0..self.faces.len() {
            for [a, b, c] in self.triangles(f) {
                let (a, b, c) = (self.points[a as usize], self.points[b as usize], self.points[c as usize]);
                if let Some(t) = ray_triangle(origin, dir, a, b, c) {
                    if best.is_none_or(|(_, bt)| t < bt) {
                        best = Some((f, t));
                    }
                }
            }
        }
        best
    }

    pub fn edges(&self) -> BTreeSet<(u32, u32)> {
        self.faces.iter().flat_map(|f| f.edges()).map(|(a, b)| (a.min(b), a.max(b))).collect()
    }

    pub fn points_of(&self, faces: &BTreeSet<usize>) -> BTreeSet<u32> {
        faces.iter().filter_map(|f| self.faces.get(*f)).flat_map(|f| f.v.iter().copied()).collect()
    }


    pub fn extrude(&mut self, faces: &BTreeSet<usize>, distance: f32) -> BTreeSet<usize> {
        let faces: BTreeSet<usize> = faces.iter().copied().filter(|f| *f < self.faces.len()).collect();
        if faces.is_empty() {
            return faces;
        }
        let normal = faces.iter().map(|f| self.face_normal(*f)).sum::<Vec3>().normalize_or_zero();
        let mut count: HashMap<(u32, u32), usize> = HashMap::new();
        for f in &faces {
            for (a, b) in self.faces[*f].edges() {
                *count.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        let mut copy: HashMap<u32, u32> = HashMap::new();
        for p in self.points_of(&faces) {
            copy.insert(p, self.points.len() as u32);
            self.points.push(self.points[p as usize] + normal * distance);
        }
        let mut walls = Vec::new();
        for f in &faces {
            let face = &self.faces[*f];
            for (a, b) in face.edges() {
                if count[&(a.min(b), a.max(b))] == 1 {
                    walls.push(face.with(vec![a, b, copy[&b], copy[&a]]));
                }
            }
        }
        for f in &faces {
            let face = &mut self.faces[*f];
            face.v = face.v.iter().map(|p| copy[p]).collect();
        }
        self.faces.extend(walls);
        faces
    }

    pub fn inset(&mut self, faces: &BTreeSet<usize>, amount: f32) -> BTreeSet<usize> {
        let amount = amount.clamp(0.01, 0.95);
        let count = self.faces.len();
        for f in faces.iter().copied().filter(|f| *f < count).collect::<Vec<_>>() {
            let center = self.face_center(f);
            let old = self.faces[f].v.clone();
            let inner: Vec<u32> = old
                .iter()
                .map(|p| {
                    self.points.push(self.points[*p as usize].lerp(center, amount));
                    self.points.len() as u32 - 1
                })
                .collect();
            let n = old.len();
            let ring: Vec<Face> =
                (0..n).map(|i| self.faces[f].with(vec![old[i], old[(i + 1) % n], inner[(i + 1) % n], inner[i]])).collect();
            self.faces[f].v = inner;
            self.faces.extend(ring);
        }
        faces.clone()
    }

    pub fn subdivide(&mut self, faces: &BTreeSet<usize>) -> BTreeSet<usize> {
        let faces: Vec<usize> = faces.iter().copied().filter(|f| *f < self.faces.len()).collect();
        let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
        for &f in &faces {
            for (a, b) in self.faces[f].edges().collect::<Vec<_>>() {
                let key = (a.min(b), a.max(b));
                if !mid.contains_key(&key) {
                    self.points.push((self.points[a as usize] + self.points[b as usize]) * 0.5);
                    mid.insert(key, self.points.len() as u32 - 1);
                }
            }
        }
        let with_mids = |v: &[u32]| -> Vec<u32> {
            let mut out = Vec::new();
            for i in 0..v.len() {
                let (a, b) = (v[i], v[(i + 1) % v.len()]);
                out.push(a);
                if let Some(m) = mid.get(&(a.min(b), a.max(b))) {
                    out.push(*m);
                }
            }
            out
        };
        let selected: BTreeSet<usize> = faces.iter().copied().collect();
        let mut new_faces = Vec::new();
        let mut result = BTreeSet::new();
        for (i, face) in self.faces.iter().enumerate() {
            if selected.contains(&i) {
                let v = &face.v;
                let n = v.len();
                let center: Vec3 = v.iter().map(|p| self.points[*p as usize]).sum::<Vec3>() / n as f32;
                new_faces.push((i, center, v.clone()));
            }
        }
        let mut out: Vec<Face> = Vec::new();
        for (i, face) in self.faces.iter().enumerate() {
            if !selected.contains(&i) {
                out.push(face.with(with_mids(&face.v)));
            }
        }
        for (i, center, v) in new_faces {
            let c = self.points.len() as u32;
            self.points.push(center);
            let n = v.len();
            for k in 0..n {
                let prev = v[(k + n - 1) % n];
                let (a, b) = (v[k], v[(k + 1) % n]);
                let m_next = mid[&(a.min(b), a.max(b))];
                let m_prev = mid[&(prev.min(a), prev.max(a))];
                result.insert(out.len());
                out.push(self.faces[i].with(vec![a, m_next, c, m_prev]));
            }
        }
        self.faces = out;
        result
    }

    pub fn merge(&mut self, points: &BTreeSet<u32>) {
        let pts: Vec<u32> = points.iter().copied().filter(|p| (*p as usize) < self.points.len()).collect();
        if pts.len() < 2 {
            return;
        }
        let center = pts.iter().map(|p| self.points[*p as usize]).sum::<Vec3>() / pts.len() as f32;
        let keep = pts[0];
        self.points[keep as usize] = center;
        for f in &mut self.faces {
            for p in &mut f.v {
                if pts.contains(p) {
                    *p = keep;
                }
            }
            f.v.dedup();
            while f.v.len() > 1 && f.v.first() == f.v.last() {
                f.v.pop();
            }
        }
        self.faces.retain(|f| f.v.len() >= 3);
        self.cleanup();
    }

    pub fn flip(&mut self, faces: &BTreeSet<usize>) {
        for f in faces {
            if let Some(face) = self.faces.get_mut(*f) {
                face.v.reverse();
                if let Some(uv) = face.uv.as_mut() {
                    uv.reverse();
                }
            }
        }
    }

    pub fn delete_faces(&mut self, faces: &BTreeSet<usize>) {
        let mut i = 0;
        self.faces.retain(|_| {
            i += 1;
            !faces.contains(&(i - 1))
        });
        self.cleanup();
    }

    pub fn delete_points(&mut self, points: &BTreeSet<u32>) {
        self.faces.retain(|f| !f.v.iter().any(|p| points.contains(p)));
        self.cleanup();
    }

    pub fn cleanup(&mut self) {
        let used: BTreeSet<u32> = self.faces.iter().flat_map(|f| f.v.iter().copied()).collect();
        let mut map = vec![u32::MAX; self.points.len()];
        let mut points = Vec::with_capacity(used.len());
        for p in used {
            map[p as usize] = points.len() as u32;
            points.push(self.points[p as usize]);
        }
        for f in &mut self.faces {
            for p in &mut f.v {
                *p = map[*p as usize];
            }
        }
        self.points = points;
    }


    pub fn smooth_subdivide(&mut self) {
        if self.faces.is_empty() {
            return;
        }
        let pts = &self.points;
        let face_pt: Vec<Vec3> = (0..self.faces.len()).map(|f| self.face_center(f)).collect();
        let mut edge_faces: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
        for (i, f) in self.faces.iter().enumerate() {
            for (a, b) in f.edges() {
                edge_faces.entry((a.min(b), a.max(b))).or_default().push(i);
            }
        }
        let mut new_points: Vec<Vec3> = Vec::new();
        let mut edge_pt: HashMap<(u32, u32), u32> = HashMap::new();
        let base = pts.len() as u32;
        let mut point_faces: Vec<Vec<usize>> = vec![Vec::new(); pts.len()];
        let mut point_edges: Vec<Vec<(u32, u32)>> = vec![Vec::new(); pts.len()];
        for (&(a, b), fs) in &edge_faces {
            let mid = (pts[a as usize] + pts[b as usize]) * 0.5;
            let p = if fs.len() == 2 { (pts[a as usize] + pts[b as usize] + face_pt[fs[0]] + face_pt[fs[1]]) * 0.25 } else { mid };
            edge_pt.insert((a, b), base + new_points.len() as u32);
            new_points.push(p);
            point_edges[a as usize].push((a, b));
            point_edges[b as usize].push((a, b));
        }
        for (i, f) in self.faces.iter().enumerate() {
            for &p in &f.v {
                point_faces[p as usize].push(i);
            }
        }
        let mut moved = pts.clone();
        for (p, old) in pts.iter().enumerate() {
            let edges = &point_edges[p];
            if edges.is_empty() {
                continue;
            }
            let open: Vec<&(u32, u32)> = edges.iter().filter(|e| edge_faces[e].len() != 2).collect();
            if !open.is_empty() {
                if open.len() == 2 {
                    let other = |e: &(u32, u32)| if e.0 as usize == p { e.1 } else { e.0 };
                    moved[p] = *old * 0.75 + (pts[other(open[0]) as usize] + pts[other(open[1]) as usize]) * 0.125;
                }
                continue;
            }
            let n = edges.len() as f32;
            let f_avg = point_faces[p].iter().map(|f| face_pt[*f]).sum::<Vec3>() / point_faces[p].len() as f32;
            let r_avg = edges.iter().map(|(a, b)| (pts[*a as usize] + pts[*b as usize]) * 0.5).sum::<Vec3>() / n;
            moved[p] = (f_avg + r_avg * 2.0 + *old * (n - 3.0)) / n;
        }
        let mut faces = Vec::new();
        let face_base = base + new_points.len() as u32;
        for (i, f) in self.faces.iter().enumerate() {
            let c = face_base + i as u32;
            let n = f.v.len();
            let e = |a: u32, b: u32| edge_pt[&(a.min(b), a.max(b))];
            for k in 0..n {
                let (prev, a, next) = (f.v[(k + n - 1) % n], f.v[k], f.v[(k + 1) % n]);
                faces.push(f.with(vec![a, e(a, next), c, e(prev, a)]));
            }
        }
        self.points = moved;
        self.points.extend(new_points);
        self.points.extend(face_pt);
        self.faces = faces;
        if self.smooth == 0.0 {
            self.smooth = 50.0;
        }
        self.cleanup();
    }

    pub fn round_edges(&mut self, tightness: f32) {
        let all: BTreeSet<usize> = (0..self.faces.len()).collect();
        let k = (1.0 - tightness.clamp(0.0, 0.98)) * 0.5;
        self.inset(&all, k.max(0.01));
        self.smooth_subdivide();
    }

    pub fn spherize(&mut self, points: &BTreeSet<u32>, amount: f32) {
        let pts: Vec<u32> = points.iter().copied().filter(|p| (*p as usize) < self.points.len()).collect();
        if pts.len() < 2 {
            return;
        }
        let center = pts.iter().map(|p| self.points[*p as usize]).sum::<Vec3>() / pts.len() as f32;
        let radius = pts.iter().map(|p| self.points[*p as usize].distance(center)).sum::<f32>() / pts.len() as f32;
        for p in pts {
            let v = self.points[p as usize];
            let dir = (v - center).normalize_or_zero();
            if dir != Vec3::ZERO {
                self.points[p as usize] = v.lerp(center + dir * radius, amount.clamp(0.0, 1.0));
            }
        }
    }

    pub fn relax(&mut self, points: &BTreeSet<u32>, amount: f32) {
        let mut neighbours: HashMap<u32, Vec<u32>> = HashMap::new();
        for (a, b) in self.edges() {
            neighbours.entry(a).or_default().push(b);
            neighbours.entry(b).or_default().push(a);
        }
        let old = self.points.clone();
        for &p in points {
            let Some(ns) = neighbours.get(&p) else { continue };
            let avg = ns.iter().map(|n| old[*n as usize]).sum::<Vec3>() / ns.len() as f32;
            self.points[p as usize] = old[p as usize].lerp(avg, amount.clamp(0.0, 1.0));
        }
    }

    pub fn append(&mut self, other: &Model, offset: Vec3) -> BTreeSet<usize> {
        let base = self.points.len() as u32;
        let first = self.faces.len();
        self.points.extend(other.points.iter().map(|p| *p + offset));
        self.faces.extend(other.faces.iter().map(|f| f.with(f.v.iter().map(|p| p + base).collect())));
        if self.smooth == 0.0 {
            self.smooth = other.smooth;
        }
        (first..self.faces.len()).collect()
    }

    pub fn corner_normals(&self, f: usize, around: &[Vec<usize>], face_normals: &[Vec3]) -> Vec<Vec3> {
        let n = face_normals[f];
        if self.smooth <= 0.0 {
            return vec![n; self.faces[f].v.len()];
        }
        let limit = self.smooth.to_radians().cos();
        self.faces[f]
            .v
            .iter()
            .map(|p| {
                let sum: Vec3 = around[*p as usize]
                    .iter()
                    .map(|g| face_normals[*g])
                    .filter(|m| m.dot(n) >= limit)
                    .sum();
                let s = sum.normalize_or_zero();
                if s == Vec3::ZERO { n } else { s }
            })
            .collect()
    }

    pub fn faces_around_points(&self) -> Vec<Vec<usize>> {
        let mut out = vec![Vec::new(); self.points.len()];
        for (i, f) in self.faces.iter().enumerate() {
            for p in &f.v {
                if let Some(v) = out.get_mut(*p as usize) {
                    v.push(i);
                }
            }
        }
        out
    }


    pub fn save(&self, path: &str) -> Result<(), String> {
        if let Some(dir) = std::path::Path::new(path).parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default()).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| format!("can't write {path}: {e}"))
    }

    pub fn load(path: &str) -> Result<Model, String> {
        let text = crate::pack::read_to_string(path).map_err(|e| format!("can't read {path}: {e}"))?;
        let mut m: Model = ron::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
        for f in &mut m.faces {
            if let Some(t) = f.texture.as_mut() {
                *t = crate::paths::normalize(t);
            }
        }
        Ok(m)
    }
}

pub fn available() -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(MODEL_DIR)
        .map(|d| {
            d.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "ron"))
                .map(|p| format!("{MODEL_DIR}/{}", p.file_name().unwrap().to_string_lossy()))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

pub fn ray_triangle(o: Vec3, d: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let (e1, e2) = (b - a, c - a);
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-9 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - a;
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t > 0.0).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outward(m: &Model) -> bool {
        let (c, _) = m.bounds();
        (0..m.faces.len()).all(|f| m.face_normal(f).dot(m.face_center(f) - c) > -1e-4)
    }

    fn closed(m: &Model) -> bool {
        let mut count: HashMap<(u32, u32), i32> = HashMap::new();
        for f in &m.faces {
            for (a, b) in f.edges() {
                *count.entry((a, b)).or_default() += 1;
                *count.entry((b, a)).or_default() -= 1;
            }
        }
        count.values().all(|v| *v == 0)
    }

    #[test]
    fn shapes_face_outward_and_are_closed() {
        for s in [Shape::Cube, Shape::Cylinder, Shape::Cone, Shape::Sphere, Shape::Capsule] {
            let m = Model::from_shape(s);
            assert!(outward(&m), "{s:?} has inward faces");
            assert!(closed(&m), "{s:?} has holes");
            let (_, h) = m.bounds();
            assert!((h - s.half_extents()).abs().max_element() < 0.02, "{s:?} size {h:?}");
        }
    }

    #[test]
    fn extrude_inset_subdivide_keep_the_mesh_closed() {
        let mut m = Model::from_shape(Shape::Cube);
        let top = (0..6).find(|f| m.face_normal(*f).y > 0.9).unwrap();
        let sel = m.extrude(&BTreeSet::from([top]), 1.0);
        assert!(closed(&m) && outward(&m));
        assert_eq!(m.faces.len(), 10);
        assert!((m.bounds().1.y - 1.0).abs() < 1e-4);
        m.inset(&sel, 0.3);
        assert!(closed(&m));
        m.subdivide(&sel);
        assert!(closed(&m));
        let all: BTreeSet<usize> = (0..m.faces.len()).collect();
        m.subdivide(&all);
        assert!(closed(&m));
    }

    #[test]
    fn merge_and_delete_clean_up_points() {
        let mut m = Model::from_shape(Shape::Cube);
        m.merge(&BTreeSet::from([0, 1]));
        assert_eq!(m.points.len(), 7);
        assert!(m.faces.iter().all(|f| f.v.len() >= 3));
        m.delete_faces(&BTreeSet::from([0]));
        assert!(m.points.len() <= 7);
    }

    #[test]
    fn ray_pick_finds_the_front_face() {
        let m = Model::from_shape(Shape::Cube);
        let (f, t) = m.ray_pick(Vec3::new(0.0, 0.0, 5.0), Vec3::NEG_Z).unwrap();
        assert!((t - 4.5).abs() < 1e-4);
        assert!(m.face_normal(f).z > 0.9);
    }
}
