use serde::{Deserialize, Serialize};

use crate::math::*;

fn is_zero_vec(v: &Vec3) -> bool {
    *v == Vec3::ZERO
}

fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub head: Vec3,
    pub tail: Vec3,
    #[serde(skip_serializing_if = "is_zero_vec")]
    pub pose: Vec3,
    #[serde(skip_serializing_if = "is_zero_vec")]
    pub offset: Vec3,
    #[serde(skip_serializing_if = "is_zero_f32")]
    pub reach: f32,
}

impl Default for Bone {
    fn default() -> Self {
        Bone { name: "Bone".into(), parent: None, head: Vec3::ZERO, tail: Vec3::new(0.0, 0.5, 0.0), pose: Vec3::ZERO, offset: Vec3::ZERO, reach: 0.0 }
    }
}

impl Bone {
    pub fn length(&self) -> f32 {
        self.head.distance(self.tail)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rig {
    pub bones: Vec<Bone>,
    pub falloff: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skin: Vec<Vec<(u16, f32)>>,
    #[serde(skip)]
    pub hold: bool,
}

impl Default for Rig {
    fn default() -> Self {
        Rig { bones: Vec::new(), falloff: 4.0, skin: Vec::new(), hold: false }
    }
}

pub const MAX_INFLUENCES: usize = 3;

impl Rig {
    pub fn find(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|b| b.name == name)
    }

    pub fn is_posed(&self) -> bool {
        self.bones.iter().any(|b| b.pose != Vec3::ZERO || b.offset != Vec3::ZERO)
    }

    pub fn reset_pose(&mut self) {
        for b in &mut self.bones {
            b.pose = Vec3::ZERO;
            b.offset = Vec3::ZERO;
        }
    }

    pub fn unique_name(&self, base: &str) -> String {
        if self.find(base).is_none() {
            return base.to_string();
        }
        (2..).map(|n| format!("{base}{n}")).find(|n| self.find(n).is_none()).unwrap()
    }

    pub fn add_bone(&mut self, parent: Option<usize>) -> usize {
        let parent = parent.filter(|p| *p < self.bones.len());
        let (head, dir) = match parent {
            Some(p) => {
                let b = &self.bones[p];
                (b.tail, (b.tail - b.head).normalize_or(Vec3::Y) * b.length().max(0.1))
            }
            None => (Vec3::ZERO, Vec3::new(0.0, 0.5, 0.0)),
        };
        let name = self.unique_name("Bone");
        self.bones.push(Bone { name, parent, head, tail: head + dir, pose: Vec3::ZERO, offset: Vec3::ZERO, reach: 0.0 });
        self.bones.len() - 1
    }

    pub fn remove_bone(&mut self, i: usize) {
        if i >= self.bones.len() {
            return;
        }
        let up = self.bones[i].parent;
        self.bones.remove(i);
        for b in &mut self.bones {
            b.parent = match b.parent {
                Some(p) if p == i => up,
                Some(p) if p > i => Some(p - 1),
                other => other,
            };
        }
    }

    pub fn children(&self, i: usize) -> Vec<usize> {
        (0..self.bones.len()).filter(|&c| self.bones[c].parent == Some(i)).collect()
    }

    pub fn move_tail(&mut self, i: usize, tail: Vec3) {
        let Some(b) = self.bones.get(i) else { return };
        let old = b.tail;
        self.bones[i].tail = tail;
        for c in self.children(i) {
            if self.bones[c].head.distance(old) < 1e-4 {
                let d = self.bones[c].tail - self.bones[c].head;
                self.bones[c].head = tail;
                self.bones[c].tail = tail + d;
            }
        }
    }

    fn parent_of(&self, i: usize) -> Option<usize> {
        self.bones[i].parent.filter(|&p| p < i)
    }

    pub fn matrices(&self) -> Vec<Mat4> {
        let mut out: Vec<Mat4> = Vec::with_capacity(self.bones.len());
        for (i, b) in self.bones.iter().enumerate() {
            let local = Mat4::from_translation(b.head + b.offset) * Mat4::from_quat(rotation_quat(b.pose)) * Mat4::from_translation(-b.head);
            let m = match self.parent_of(i) {
                Some(p) => out[p] * local,
                None => local,
            };
            out.push(m);
        }
        out
    }

    pub fn rotations(&self) -> Vec<Quat> {
        let mut out: Vec<Quat> = Vec::with_capacity(self.bones.len());
        for (i, b) in self.bones.iter().enumerate() {
            let q = rotation_quat(b.pose);
            out.push(match self.parent_of(i) {
                Some(p) => out[p] * q,
                None => q,
            });
        }
        out
    }

    pub fn posed_joints(&self) -> Vec<(Vec3, Vec3)> {
        let m = self.matrices();
        self.bones.iter().zip(m).map(|(b, m)| (m.transform_point3(b.head), m.transform_point3(b.tail))).collect()
    }

    pub fn parent_rotation(&self, i: usize) -> Quat {
        match self.bones.get(i).and_then(|_| self.parent_of(i)) {
            Some(p) => self.rotations()[p],
            None => Quat::IDENTITY,
        }
    }

    pub fn weights(&self, points: &[Vec3]) -> Vec<Vec<(usize, f32)>> {
        if !self.skin.is_empty() && self.skin.len() == points.len() {
            let n = self.bones.len();
            return self.skin.iter().map(|ws| ws.iter().filter(|(b, _)| (*b as usize) < n).map(|&(b, w)| (b as usize, w)).collect()).collect();
        }
        let k = self.falloff.max(0.5);
        points
            .iter()
            .map(|&p| {
                let all: Vec<(usize, f32)> =
                    self.bones.iter().enumerate().map(|(i, b)| (i, segment_distance(p, b.head, b.tail))).collect();
                let grab = all
                    .iter()
                    .filter(|(i, d)| self.bones[*i].reach > 0.0 && *d <= self.bones[*i].reach)
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some(&(i, _)) = grab {
                    return vec![(i, 1.0)];
                }
                let soft = all.iter().any(|(i, _)| self.bones[*i].reach <= 0.0);
                let mut ds: Vec<(usize, f32)> = all.into_iter().filter(|(i, _)| !soft || self.bones[*i].reach <= 0.0).collect();
                ds.sort_by(|a, b| a.1.total_cmp(&b.1));
                ds.truncate(MAX_INFLUENCES);
                let near = ds.first().map_or(0.0, |d| d.1);
                let mut ws: Vec<(usize, f32)> =
                    ds.iter().map(|&(i, d)| (i, 1.0 / (1.0 + (d - near) / (near + 0.05)).powf(k * 2.0))).collect();
                ws.retain(|w| w.1 > 1e-3);
                let sum: f32 = ws.iter().map(|w| w.1).sum();
                for w in &mut ws {
                    w.1 /= sum.max(1e-6);
                }
                ws
            })
            .collect()
    }

    pub fn skin(&self, points: &[Vec3]) -> Vec<Vec3> {
        if self.bones.is_empty() {
            return points.to_vec();
        }
        let mats = self.matrices();
        self.weights(points)
            .iter()
            .zip(points)
            .map(|(ws, &p)| {
                if ws.is_empty() {
                    return p;
                }
                ws.iter().map(|&(i, w)| mats[i].transform_point3(p) * w).sum()
            })
            .collect()
    }
}

pub fn segment_distance(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-8)).clamp(0.0, 1.0);
    (a + ab * t).distance(p)
}
