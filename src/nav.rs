use std::collections::{BinaryHeap, HashMap};

use crate::actor::{ActorId, Collision};
use crate::math::*;
use crate::physics::{Bounds, bounds_of};
use crate::world::World;

pub const CELL: f32 = 0.5;
const STEP_UP: f32 = 0.6;
const BODY: f32 = 1.6;
const MAX_CELLS: usize = 250_000;

#[derive(Clone, Debug, Default)]
pub struct NavGrid {
    origin: Vec2,
    w: usize,
    h: usize,
    floor: Vec<Option<f32>>,
}

fn statics(world: &World, ignore: &[ActorId]) -> Vec<(ActorId, Bounds)> {
    world
        .actors
        .iter()
        .filter(|a| a.collision == Collision::Block && !a.is_dynamic() && !a.is_template() && !a.rt.pending_destroy && a.terrain.is_none())
        .filter(|a| !ignore.contains(&a.id) && a.ui.is_none())
        .filter_map(|a| bounds_of(a).map(|b| (a.id, b)))
        .collect()
}

fn aabb(b: &Bounds) -> (Vec3, Vec3) {
    match *b {
        Bounds::Box { center, half } => (center - half, center + half),
        Bounds::Sphere { center, radius } => (center - Vec3::splat(radius), center + Vec3::splat(radius)),
    }
}

impl NavGrid {
    pub fn build(world: &World, around: Vec3, radius: f32) -> NavGrid {
        let solid = statics(world, &[]);
        let terrains: Vec<&crate::actor::Actor> = world.actors.iter().filter(|a| a.terrain.is_some() && a.collision == Collision::Block).collect();
        let mut lo = Vec2::new(around.x - radius, around.z - radius);
        let mut hi = Vec2::new(around.x + radius, around.z + radius);
        let mut have = false;
        let (mut blo, mut bhi) = (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY));
        for (_, b) in &solid {
            let (a, c) = aabb(b);
            blo = blo.min(Vec2::new(a.x, a.z));
            bhi = bhi.max(Vec2::new(c.x, c.z));
            have = true;
        }
        for t in &terrains {
            let m = t.transform.matrix();
            for (x, z) in [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)] {
                let p = m.transform_point3(Vec3::new(x, 0.0, z));
                blo = blo.min(Vec2::new(p.x, p.z));
                bhi = bhi.max(Vec2::new(p.x, p.z));
                have = true;
            }
        }
        if have {
            lo = lo.max(blo);
            hi = hi.min(bhi);
        }
        let w = (((hi.x - lo.x) / CELL).ceil().max(1.0) as usize).min(2000);
        let h = (((hi.y - lo.y) / CELL).ceil().max(1.0) as usize).min(MAX_CELLS / w.max(1));
        let mut g = NavGrid { origin: lo, w, h, floor: vec![None; w * h] };
        for z in 0..h {
            for x in 0..w {
                let c = g.center(x, z);
                g.floor[z * w + x] = floor_at(&solid, &terrains, c.x, c.y);
            }
        }
        g
    }

    fn center(&self, x: usize, z: usize) -> Vec2 {
        self.origin + Vec2::new((x as f32 + 0.5) * CELL, (z as f32 + 0.5) * CELL)
    }

    fn cell(&self, p: Vec3) -> Option<(usize, usize)> {
        let x = ((p.x - self.origin.x) / CELL).floor();
        let z = ((p.z - self.origin.y) / CELL).floor();
        (x >= 0.0 && z >= 0.0 && (x as usize) < self.w && (z as usize) < self.h).then_some((x as usize, z as usize))
    }

    pub fn covers(&self, p: Vec3) -> bool {
        self.cell(p).is_some()
    }

    fn nearest_open(&self, p: Vec3) -> Option<(usize, usize)> {
        let (cx, cz) = self.cell(p)?;
        let near = |f: Option<f32>| f.is_some_and(|y| (y - p.y).abs() < 3.0);
        if near(self.floor[cz * self.w + cx]) {
            return Some((cx, cz));
        }
        for r in 1..8i32 {
            for dz in -r..=r {
                for dx in -r..=r {
                    let (x, z) = (cx as i32 + dx, cz as i32 + dz);
                    if x >= 0 && z >= 0 && (x as usize) < self.w && (z as usize) < self.h && near(self.floor[z as usize * self.w + x as usize]) {
                        return Some((x as usize, z as usize));
                    }
                }
            }
        }
        None
    }

    pub fn path(&self, from: Vec3, to: Vec3) -> Option<Vec<Vec3>> {
        let start = self.nearest_open(from)?;
        let goal = self.nearest_open(to)?;
        let idx = |x: usize, z: usize| z * self.w + x;
        let mut open = BinaryHeap::new();
        let mut cost: HashMap<usize, f32> = HashMap::new();
        let mut came: HashMap<usize, usize> = HashMap::new();
        let hcost = |x: usize, z: usize| (Vec2::new(x as f32, z as f32) - Vec2::new(goal.0 as f32, goal.1 as f32)).length();
        cost.insert(idx(start.0, start.1), 0.0);
        open.push(Node(-hcost(start.0, start.1), idx(start.0, start.1)));
        let mut visited = 0;
        while let Some(Node(_, i)) = open.pop() {
            visited += 1;
            if visited > MAX_CELLS {
                return None;
            }
            let (x, z) = (i % self.w, i / self.w);
            if (x, z) == goal {
                let mut cells = vec![i];
                let mut cur = i;
                while let Some(&p) = came.get(&cur) {
                    cells.push(p);
                    cur = p;
                }
                cells.reverse();
                let pts: Vec<Vec3> = cells
                    .iter()
                    .map(|&c| {
                        let p = self.center(c % self.w, c / self.w);
                        Vec3::new(p.x, self.floor[c].unwrap_or(0.0), p.y)
                    })
                    .collect();
                return Some(self.simplify(pts, to));
            }
            let here = self.floor[i].unwrap_or(0.0);
            let g = cost[&i];
            for (dx, dz) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
                let (nx, nz) = (x as i32 + dx, z as i32 + dz);
                if nx < 0 || nz < 0 || nx as usize >= self.w || nz as usize >= self.h {
                    continue;
                }
                let (nx, nz) = (nx as usize, nz as usize);
                let Some(y) = self.floor[idx(nx, nz)] else { continue };
                if (y - here).abs() > STEP_UP {
                    continue;
                }
                if dx != 0 && dz != 0 && (self.floor[idx(nx, z)].is_none() || self.floor[idx(x, nz)].is_none()) {
                    continue;
                }
                let step = if dx != 0 && dz != 0 { 1.414 } else { 1.0 } + (y - here).abs();
                let ng = g + step;
                let j = idx(nx, nz);
                if cost.get(&j).is_none_or(|&c| ng < c) {
                    cost.insert(j, ng);
                    came.insert(j, i);
                    open.push(Node(-(ng + hcost(nx, nz)), j));
                }
            }
        }
        None
    }

    fn clear_line(&self, a: Vec3, b: Vec3) -> bool {
        let d = b - a;
        let n = ((Vec2::new(d.x, d.z).length() / (CELL * 0.5)).ceil() as usize).max(1);
        let mut last = a.y;
        for i in 0..=n {
            let p = a + d * (i as f32 / n as f32);
            let Some((x, z)) = self.cell(p) else { return false };
            let Some(y) = self.floor[z * self.w + x] else { return false };
            if (y - last).abs() > STEP_UP {
                return false;
            }
            last = y;
        }
        true
    }

    fn simplify(&self, pts: Vec<Vec3>, end: Vec3) -> Vec<Vec3> {
        if pts.len() <= 2 {
            return pts;
        }
        let mut out = vec![pts[0]];
        let mut i = 0;
        while i < pts.len() - 1 {
            let mut j = pts.len() - 1;
            while j > i + 1 && !self.clear_line(pts[i], pts[j]) {
                j -= 1;
            }
            out.push(pts[j]);
            i = j;
        }
        if let Some(last) = out.last_mut() {
            if self.cell(end) == self.cell(*last) {
                *last = Vec3::new(end.x, last.y, end.z);
            }
        }
        out
    }
}

#[derive(PartialEq)]
struct Node(f32, usize);
impl Eq for Node {}
impl PartialOrd for Node {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Node {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&o.0).then(self.1.cmp(&o.1))
    }
}

fn floor_at(solid: &[(ActorId, Bounds)], terrains: &[&crate::actor::Actor], x: f32, z: f32) -> Option<f32> {
    let mut tops: Vec<f32> = Vec::new();
    for t in terrains {
        if let Some((y, n)) = crate::terrain::ground(t, Vec3::new(x, 0.0, z)) {
            if n.y > 0.6 {
                tops.push(y);
            }
        }
    }
    let r = CELL * 0.45;
    for (_, b) in solid {
        let (lo, hi) = aabb(b);
        if x >= lo.x && x <= hi.x && z >= lo.z && z <= hi.z {
            tops.push(hi.y);
        }
    }
    tops.sort_by(|a, b| a.total_cmp(b));
    'next: for &y in &tops {
        for (_, b) in solid {
            let (lo, hi) = aabb(b);
            let overlaps = x + r > lo.x && x - r < hi.x && z + r > lo.z && z - r < hi.z;
            if overlaps && lo.y < y + BODY && hi.y > y + 0.05 {
                continue 'next;
            }
        }
        return Some(y);
    }
    None
}
