use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::anim::{Channel, Clip, Interp, Key, Track};
use crate::math::*;
use crate::model::{Face, Model};
use crate::rig::{Bone, Rig};

#[derive(Clone, Debug)]
enum Prop {
    Int(i64),
    Float(f64),
    Str(String),
    Bytes(Vec<u8>),
    Ints(Vec<i64>),
    Floats(Vec<f64>),
}

impl Prop {
    fn num(&self) -> f64 {
        match self {
            Prop::Int(i) => *i as f64,
            Prop::Float(f) => *f,
            _ => 0.0,
        }
    }
    fn id(&self) -> i64 {
        match self {
            Prop::Int(i) => *i,
            Prop::Float(f) => *f as i64,
            _ => 0,
        }
    }
    fn text(&self) -> &str {
        match self {
            Prop::Str(s) => s,
            _ => "",
        }
    }
    fn floats(&self) -> Vec<f64> {
        match self {
            Prop::Floats(v) => v.clone(),
            Prop::Ints(v) => v.iter().map(|&i| i as f64).collect(),
            Prop::Int(i) => vec![*i as f64],
            Prop::Float(f) => vec![*f],
            _ => Vec::new(),
        }
    }
    fn ints(&self) -> Vec<i64> {
        match self {
            Prop::Ints(v) => v.clone(),
            Prop::Floats(v) => v.iter().map(|&f| f as i64).collect(),
            Prop::Int(i) => vec![*i],
            _ => Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Node {
    name: String,
    props: Vec<Prop>,
    kids: Vec<Node>,
}

impl Node {
    fn child(&self, name: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.name == name)
    }
    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.kids.iter().filter(move |k| k.name == name)
    }
    fn prop(&self, i: usize) -> Option<&Prop> {
        self.props.get(i)
    }
    fn data(&self, name: &str) -> Option<&Prop> {
        self.child(name)?.props.first()
    }
    fn p70(&self, key: &str) -> Option<Vec<f64>> {
        let p = self.child("Properties70").or_else(|| self.child("Properties60"))?;
        let n = p.kids.iter().find(|k| k.props.first().is_some_and(|x| x.text() == key))?;
        Some(n.props.iter().skip(4).filter(|x| matches!(x, Prop::Int(_) | Prop::Float(_))).map(|x| x.num()).collect())
    }
    fn obj_name(&self) -> String {
        let raw = self.prop(1).map(|p| p.text().to_string()).unwrap_or_default();
        if let Some((a, _)) = raw.split_once("\u{0}\u{1}") {
            return a.to_string();
        }
        raw.rsplit_once("::").map(|(_, b)| b.to_string()).unwrap_or(raw)
    }
    fn class(&self) -> String {
        self.prop(2).map(|p| p.text().to_string()).unwrap_or_default()
    }
}

struct Bin<'a> {
    b: &'a [u8],
    i: usize,
    wide: bool,
}

impl Bin<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let s = self.b.get(self.i..self.i + n).ok_or("the FBX file is cut short")?;
        self.i += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn word(&mut self) -> Result<u64, String> {
        if self.wide { Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap())) } else { Ok(self.u32()? as u64) }
    }
    fn array(&mut self, size: usize) -> Result<Vec<u8>, String> {
        let len = self.u32()? as usize;
        let enc = self.u32()?;
        let clen = self.u32()? as usize;
        let raw = self.take(clen)?;
        let out = if enc == 1 {
            miniz_oxide::inflate::decompress_to_vec_zlib(raw).map_err(|_| "a compressed FBX array couldn't be read".to_string())?
        } else {
            raw.to_vec()
        };
        if out.len() < len * size {
            return Err("an FBX array is shorter than it says".into());
        }
        Ok(out)
    }
    fn prop(&mut self) -> Result<Prop, String> {
        let t = self.u8()?;
        Ok(match t {
            b'Y' => Prop::Int(i16::from_le_bytes(self.take(2)?.try_into().unwrap()) as i64),
            b'C' => Prop::Int(self.u8()? as i64),
            b'I' => Prop::Int(i32::from_le_bytes(self.take(4)?.try_into().unwrap()) as i64),
            b'L' => Prop::Int(i64::from_le_bytes(self.take(8)?.try_into().unwrap())),
            b'F' => Prop::Float(f32::from_le_bytes(self.take(4)?.try_into().unwrap()) as f64),
            b'D' => Prop::Float(f64::from_le_bytes(self.take(8)?.try_into().unwrap())),
            b'S' => {
                let n = self.u32()? as usize;
                Prop::Str(String::from_utf8_lossy(self.take(n)?).to_string())
            }
            b'R' => {
                let n = self.u32()? as usize;
                Prop::Bytes(self.take(n)?.to_vec())
            }
            b'f' => Prop::Floats(self.array(4)?.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap()) as f64).collect()),
            b'd' => Prop::Floats(self.array(8)?.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect()),
            b'i' => Prop::Ints(self.array(4)?.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap()) as i64).collect()),
            b'l' => Prop::Ints(self.array(8)?.chunks_exact(8).map(|c| i64::from_le_bytes(c.try_into().unwrap())).collect()),
            b'b' => Prop::Ints(self.array(1)?.iter().map(|&c| c as i64).collect()),
            _ => return Err(format!("unknown FBX value type '{}'", t as char)),
        })
    }
    fn node(&mut self) -> Result<Option<Node>, String> {
        let end = self.word()? as usize;
        let count = self.word()?;
        let _len = self.word()?;
        let nlen = self.u8()? as usize;
        if end == 0 {
            return Ok(None);
        }
        let name = String::from_utf8_lossy(self.take(nlen)?).to_string();
        let mut props = Vec::new();
        for _ in 0..count {
            props.push(self.prop()?);
        }
        let mut kids = Vec::new();
        while self.i < end {
            match self.node()? {
                Some(n) => kids.push(n),
                None => break,
            }
        }
        self.i = end;
        Ok(Some(Node { name, props, kids }))
    }
}

fn parse_binary(b: &[u8]) -> Result<Node, String> {
    let version = u32::from_le_bytes(b.get(23..27).ok_or("not an FBX file")?.try_into().unwrap());
    let mut r = Bin { b, i: 27, wide: version >= 7500 };
    let mut root = Node::default();
    while r.i < b.len() {
        match r.node() {
            Ok(Some(n)) => root.kids.push(n),
            _ => break,
        }
    }
    Ok(root)
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Name(String),
    Str(String),
    Num(String),
    Star(usize),
    Open,
    Close,
    Comma,
}

fn tokens(text: &str) -> Vec<Tok> {
    let c: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch == ';' {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if ch.is_whitespace() {
            i += 1;
        } else if ch == '{' {
            out.push(Tok::Open);
            i += 1;
        } else if ch == '}' {
            out.push(Tok::Close);
            i += 1;
        } else if ch == ',' {
            out.push(Tok::Comma);
            i += 1;
        } else if ch == '"' {
            let s = i + 1;
            i += 1;
            while i < c.len() && c[i] != '"' {
                i += 1;
            }
            out.push(Tok::Str(c[s..i.min(c.len())].iter().collect()));
            i += 1;
        } else if ch == '*' {
            let s = i + 1;
            i += 1;
            while i < c.len() && c[i].is_ascii_digit() {
                i += 1;
            }
            out.push(Tok::Star(c[s..i].iter().collect::<String>().parse().unwrap_or(0)));
        } else {
            let s = i;
            while i < c.len() && !c[i].is_whitespace() && !matches!(c[i], ',' | '{' | '}' | ':' | '"') {
                i += 1;
            }
            let word: String = c[s..i].iter().collect();
            if i < c.len() && c[i] == ':' {
                i += 1;
                out.push(Tok::Name(word));
            } else if !word.is_empty() {
                out.push(Tok::Num(word));
            } else {
                i += 1;
            }
        }
    }
    out
}

fn parse_text(text: &str) -> Node {
    let t = tokens(text);
    let mut i = 0;
    let mut root = Node::default();
    while i < t.len() {
        match text_node(&t, &mut i) {
            Some(n) => root.kids.push(n),
            None => i += 1,
        }
    }
    root
}

fn text_node(t: &[Tok], i: &mut usize) -> Option<Node> {
    let Tok::Name(name) = t.get(*i)?.clone() else { return None };
    *i += 1;
    let mut node = Node { name, ..Default::default() };
    let mut star = false;
    loop {
        match t.get(*i) {
            Some(Tok::Str(s)) => node.props.push(Prop::Str(s.clone())),
            Some(Tok::Num(n)) => node.props.push(if n.contains(['.', 'e', 'E']) {
                Prop::Float(n.parse().unwrap_or(0.0))
            } else {
                n.parse::<i64>().map(Prop::Int).unwrap_or_else(|_| Prop::Str(n.clone()))
            }),
            Some(Tok::Star(_)) => star = true,
            _ => break,
        }
        *i += 1;
        if t.get(*i) == Some(&Tok::Comma) {
            *i += 1;
            continue;
        }
        if star {
            continue;
        }
        break;
    }
    if t.get(*i) == Some(&Tok::Open) {
        *i += 1;
        while *i < t.len() && t[*i] != Tok::Close {
            match text_node(t, i) {
                Some(k) => node.kids.push(k),
                None => *i += 1,
            }
        }
        *i += 1;
    }
    if star {
        if let Some(a) = node.kids.iter().find(|k| k.name == "a") {
            let floats = a.props.iter().any(|p| matches!(p, Prop::Float(_)));
            node.props = vec![if floats { Prop::Floats(a.props.iter().map(|p| p.num()).collect()) } else { Prop::Ints(a.props.iter().map(|p| p.id()).collect()) }];
            node.kids.clear();
        }
    }
    Some(node)
}

fn mat_from(v: &[f64]) -> Option<Mat4> {
    (v.len() >= 16).then(|| Mat4::from_cols_array(&std::array::from_fn(|k| v[k] as f32)))
}

fn v3(v: Option<Vec<f64>>, d: Vec3) -> Vec3 {
    match v {
        Some(v) if v.len() >= 3 => Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32),
        _ => d,
    }
}

fn euler(deg: Vec3, order: i64) -> Mat4 {
    let (x, y, z) = (deg.x.to_radians(), deg.y.to_radians(), deg.z.to_radians());
    let (rx, ry, rz) = (Mat4::from_rotation_x(x), Mat4::from_rotation_y(y), Mat4::from_rotation_z(z));
    match order {
        1 => ry * rz * rx,
        2 => rz * rx * ry,
        3 => rx * rz * ry,
        4 => ry * rx * rz,
        5 => rx * ry * rz,
        _ => rz * ry * rx,
    }
}

#[derive(Clone)]
struct Xform {
    t: Vec3,
    r: Vec3,
    s: Vec3,
    pre: Vec3,
    post: Vec3,
    rpivot: Vec3,
    roff: Vec3,
    spivot: Vec3,
    soff: Vec3,
    order: i64,
}

impl Xform {
    fn of(n: &Node) -> Xform {
        Xform {
            t: v3(n.p70("Lcl Translation"), Vec3::ZERO),
            r: v3(n.p70("Lcl Rotation"), Vec3::ZERO),
            s: v3(n.p70("Lcl Scaling"), Vec3::ONE),
            pre: v3(n.p70("PreRotation"), Vec3::ZERO),
            post: v3(n.p70("PostRotation"), Vec3::ZERO),
            rpivot: v3(n.p70("RotationPivot"), Vec3::ZERO),
            roff: v3(n.p70("RotationOffset"), Vec3::ZERO),
            spivot: v3(n.p70("ScalingPivot"), Vec3::ZERO),
            soff: v3(n.p70("ScalingOffset"), Vec3::ZERO),
            order: n.p70("RotationOrder").and_then(|v| v.first().copied()).unwrap_or(0.0) as i64,
        }
    }
    fn matrix(&self) -> Mat4 {
        Mat4::from_translation(self.t)
            * Mat4::from_translation(self.roff)
            * Mat4::from_translation(self.rpivot)
            * euler(self.pre, 0)
            * euler(self.r, self.order)
            * euler(self.post, 0).inverse()
            * Mat4::from_translation(-self.rpivot)
            * Mat4::from_translation(self.soff)
            * Mat4::from_translation(self.spivot)
            * Mat4::from_scale(self.s)
            * Mat4::from_translation(-self.spivot)
    }
}

struct Curve {
    times: Vec<f32>,
    vals: Vec<f32>,
}

impl Curve {
    fn at(&self, t: f32) -> f32 {
        let n = self.times.len().min(self.vals.len());
        if n == 0 {
            return 0.0;
        }
        if n == 1 || t <= self.times[0] {
            return self.vals[0];
        }
        if t >= self.times[n - 1] {
            return self.vals[n - 1];
        }
        let i = self.times[..n].partition_point(|&x| x <= t).max(1) - 1;
        let (t0, t1) = (self.times[i], self.times[i + 1]);
        let k = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
        self.vals[i] + (self.vals[i + 1] - self.vals[i]) * k
    }
}

const TICKS: f64 = 46_186_158_000.0;

pub(crate) fn load(src: &Path, name: &str, root: &Path, notes: &mut Vec<String>) -> Result<Model, String> {
    let bytes = std::fs::read(src).map_err(|e| format!("can't read {}: {e}", file_name(src)))?;
    let doc = if bytes.starts_with(b"Kaydara FBX Binary") { parse_binary(&bytes)? } else { parse_text(&String::from_utf8_lossy(&bytes)) };
    let objects = doc.child("Objects").ok_or("this FBX file has no objects in it")?;
    let dir = src.parent().unwrap_or(Path::new("."));

    let settings = doc.child("GlobalSettings");
    let gs = |k: &str, d: f64| settings.and_then(|s| s.p70(k)).and_then(|v| v.first().copied()).unwrap_or(d);
    let unit = (gs("UnitScaleFactor", 1.0) / 100.0) as f32;
    let up = (gs("UpAxis", 1.0) as i64, gs("UpAxisSign", 1.0).signum() as f32);
    let front = (gs("FrontAxis", 2.0) as i64, gs("FrontAxisSign", 1.0).signum() as f32);
    let coord = (gs("CoordAxis", 0.0) as i64, gs("CoordAxisSign", 1.0).signum() as f32);
    let axis = |i: i64| match i {
        0 => Vec3::X,
        1 => Vec3::Y,
        _ => Vec3::Z,
    };
    let basis = Mat3::from_cols(axis(coord.0) * coord.1, axis(up.0) * up.1, axis(front.0) * front.1);
    let to_yup = if basis.determinant().abs() > 0.5 { basis.transpose() } else { Mat3::IDENTITY };
    let conv = Mat4::from_mat3(Mat3::from_diagonal(Vec3::new(-1.0, 1.0, -1.0)) * to_yup) * Mat4::from_scale(Vec3::splat(unit.max(1e-6)));
    let conv_inv = conv.inverse();

    let mut by_id: HashMap<i64, &Node> = HashMap::new();
    for o in &objects.kids {
        if let Some(id) = o.prop(0) {
            by_id.insert(id.id(), o);
        }
    }
    let mut kids_of: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
    let mut parents_of: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
    if let Some(c) = doc.child("Connections") {
        for k in &c.kids {
            let (Some(a), Some(b)) = (k.prop(1), k.prop(2)) else { continue };
            let what = k.prop(3).map(|p| p.text().to_string()).unwrap_or_default();
            kids_of.entry(b.id()).or_default().push((a.id(), what.clone()));
            parents_of.entry(a.id()).or_default().push((b.id(), what));
        }
    }
    let kind = |id: i64| by_id.get(&id).map(|n| n.name.as_str()).unwrap_or("");
    let models: Vec<i64> = objects.all("Model").filter_map(|n| n.prop(0)).map(|p| p.id()).collect();
    let model_parent: HashMap<i64, i64> = models
        .iter()
        .filter_map(|&m| parents_of.get(&m).and_then(|ps| ps.iter().find(|(p, _)| kind(*p) == "Model")).map(|(p, _)| (m, *p)))
        .collect();
    let mut order: Vec<i64> = Vec::new();
    {
        let mut stack: Vec<i64> = models.iter().copied().filter(|m| !model_parent.contains_key(m)).collect();
        stack.reverse();
        while let Some(m) = stack.pop() {
            order.push(m);
            let mut ks: Vec<i64> = kids_of.get(&m).map(|v| v.iter().filter(|(k, _)| kind(*k) == "Model").map(|(k, _)| *k).collect()).unwrap_or_default();
            ks.reverse();
            stack.extend(ks);
        }
    }
    let rest: HashMap<i64, Xform> = models.iter().map(|&m| (m, Xform::of(by_id[&m]))).collect();
    let globals = |xf: &HashMap<i64, Xform>| -> HashMap<i64, Mat4> {
        let mut g: HashMap<i64, Mat4> = HashMap::new();
        for &m in &order {
            let local = xf[&m].matrix();
            let w = match model_parent.get(&m).and_then(|p| g.get(p)) {
                Some(pm) => *pm * local,
                None => local,
            };
            g.insert(m, w);
        }
        g
    };
    let rest_global = globals(&rest);

    let mut bind_pose: HashMap<i64, Mat4> = HashMap::new();
    for pose in objects.all("Pose") {
        for pn in pose.all("PoseNode") {
            if let (Some(node), Some(m)) = (pn.data("Node"), pn.data("Matrix").map(|p| p.floats()).and_then(|v| mat_from(&v))) {
                bind_pose.insert(node.id(), m);
            }
        }
    }

    let mut link_of: HashMap<i64, Mat4> = HashMap::new();
    let mut clusters: Vec<(i64, i64, Vec<i64>, Vec<f64>, Mat4)> = Vec::new();
    for d in objects.all("Deformer").filter(|d| d.class() == "Cluster") {
        let id = d.prop(0).map(|p| p.id()).unwrap_or(0);
        let Some(bone) = kids_of.get(&id).and_then(|v| v.iter().find(|(k, _)| kind(*k) == "Model")).map(|(k, _)| *k) else { continue };
        let skin = parents_of.get(&id).and_then(|v| v.iter().find(|(p, _)| kind(*p) == "Deformer")).map(|(p, _)| *p).unwrap_or(0);
        let geo = parents_of.get(&skin).and_then(|v| v.iter().find(|(p, _)| kind(*p) == "Geometry")).map(|(p, _)| *p).unwrap_or(0);
        let idx = d.data("Indexes").map(|p| p.ints()).unwrap_or_default();
        let w = d.data("Weights").map(|p| p.floats()).unwrap_or_default();
        let transform = d.data("Transform").map(|p| p.floats()).and_then(|v| mat_from(&v)).unwrap_or(Mat4::IDENTITY);
        if let Some(link) = d.data("TransformLink").map(|p| p.floats()).and_then(|v| mat_from(&v)) {
            link_of.insert(bone, link);
        }
        clusters.push((geo, bone, idx, w, transform));
    }

    let is_bone = |m: i64| {
        let n = by_id[&m];
        let c = n.class();
        c == "LimbNode" || c == "Root" || link_of.contains_key(&m)
    };
    let mut bones: Vec<Bone> = Vec::new();
    let mut bone_model: Vec<i64> = Vec::new();
    let mut bind: Vec<Mat4> = Vec::new();
    let mut bone_of: HashMap<i64, usize> = HashMap::new();
    let mut names: Vec<String> = Vec::new();
    for &m in order.iter().filter(|&&m| is_bone(m)) {
        let b = link_of.get(&m).or_else(|| bind_pose.get(&m)).copied().unwrap_or(rest_global[&m]);
        let mut p = model_parent.get(&m).copied();
        while let Some(q) = p {
            if bone_of.contains_key(&q) {
                break;
            }
            p = model_parent.get(&q).copied();
        }
        let raw = by_id[&m].obj_name();
        let nm = raw.rsplit_once(':').map(|(_, b)| b.to_string()).unwrap_or(raw);
        let mut unique = if nm.is_empty() { format!("Bone{}", bones.len()) } else { nm.clone() };
        let mut d = 2;
        while names.contains(&unique) {
            unique = format!("{nm}{d}");
            d += 1;
        }
        names.push(unique.clone());
        let head = (conv * b).w_axis.truncate();
        bone_of.insert(m, bones.len());
        bone_model.push(m);
        bind.push(b);
        bones.push(Bone { name: unique, parent: p.and_then(|q| bone_of.get(&q).copied()), head, tail: head, pose: Vec3::ZERO, offset: Vec3::ZERO, reach: 0.0 });
    }
    for i in 0..bones.len() {
        let kids: Vec<Vec3> = (0..bones.len()).filter(|&c| bones[c].parent == Some(i)).map(|c| bones[c].head).collect();
        let head = bones[i].head;
        let tail = match kids.len() {
            1 => kids[0],
            n if n > 1 => {
                let avg = kids.iter().copied().sum::<Vec3>() / n as f32;
                if avg.distance(head) > 1e-4 { avg } else { kids[0] }
            }
            _ => match bones[i].parent {
                Some(p) => {
                    let d = head - bones[p].head;
                    head + d.normalize_or(Vec3::Y) * (d.length() * 0.6).max(0.02)
                }
                None => head + Vec3::Y * 0.1,
            },
        };
        bones[i].tail = if tail.distance(head) < 1e-5 { head + Vec3::Y * 0.05 } else { tail };
    }

    let opacity_of = |mid: i64| -> Option<f32> {
        let mat = by_id.get(&mid)?;
        let first = |k: &str| mat.p70(k).and_then(|v| v.first().copied());
        let op = match first("Opacity") {
            Some(o) => o,
            None => 1.0 - first("TransparencyFactor").filter(|t| *t > 0.0 && *t < 1.0)?,
        } as f32;
        (op < 0.99).then_some(op.clamp(0.05, 1.0))
    };
    let mut tex_cache: HashMap<i64, Option<String>> = HashMap::new();
    let mut material = |mid: i64, folder: &str| -> (Option<String>, Option<Color>) {
        let Some(mat) = by_id.get(&mid) else { return (None, None) };
        let col = mat.p70("DiffuseColor").or_else(|| mat.p70("Maya|baseColor")).filter(|v| v.len() >= 3);
        let tint = col.map(|v| Color::rgb(v[0] as f32, v[1] as f32, v[2] as f32)).filter(|c| !(c.r > 0.98 && c.g > 0.98 && c.b > 0.98));
        if let Some(t) = tex_cache.get(&mid) {
            return (t.clone(), if t.is_some() { None } else { tint });
        }
        let mut maps: Vec<(&'static str, PathBuf)> = Vec::new();
        for (tid, slot) in kids_of.get(&mid).cloned().unwrap_or_default() {
            if kind(tid) != "Texture" {
                continue;
            }
            let s = slot.to_ascii_lowercase();
            let role = if s.contains("normal") || s.contains("bump") {
                "Normal"
            } else if s.contains("rough") {
                "Roughness"
            } else if s.contains("metal") {
                "Metallic"
            } else if s.contains("emissive") || s.contains("emission") {
                "Emissive"
            } else if s.contains("diffuse") || s.contains("base") || s.contains("albedo") || s.is_empty() {
                "Color"
            } else {
                continue;
            };
            if let Some(f) = texture_file(tid, &by_id, &kids_of, dir, root) {
                maps.push((role, f));
            }
        }
        let set = crate::convert::write_set(folder, &maps);
        tex_cache.insert(mid, set.clone());
        (set.clone(), if set.is_some() { None } else { tint })
    };

    let mut points: Vec<Vec3> = Vec::new();
    let mut weights: Vec<Vec<(u16, f32)>> = Vec::new();
    let mut faces: Vec<Face> = Vec::new();
    let mesh_models: Vec<i64> = order.iter().copied().filter(|&m| kids_of.get(&m).is_some_and(|v| v.iter().any(|(k, _)| kind(*k) == "Geometry"))).collect();
    let mat_total: usize = mesh_models.iter().map(|m| kids_of[m].iter().filter(|(k, _)| kind(*k) == "Material").count()).sum();
    for &m in &mesh_models {
        let model = by_id[&m];
        let geo_id = kids_of[&m].iter().find(|(k, _)| kind(*k) == "Geometry").map(|(k, _)| *k).unwrap();
        let geo = by_id[&geo_id];
        let verts = geo.data("Vertices").map(|p| p.floats()).unwrap_or_default();
        let poly = geo.data("PolygonVertexIndex").map(|p| p.ints()).unwrap_or_default();
        if verts.len() < 9 || poly.len() < 3 {
            continue;
        }
        let gt = v3(model.p70("GeometricTranslation"), Vec3::ZERO);
        let gr = v3(model.p70("GeometricRotation"), Vec3::ZERO);
        let gsc = v3(model.p70("GeometricScaling"), Vec3::ONE);
        let geometric = Mat4::from_translation(gt) * euler(gr, 0) * Mat4::from_scale(gsc);
        let mine: Vec<&(i64, i64, Vec<i64>, Vec<f64>, Mat4)> = clusters.iter().filter(|c| c.0 == geo_id).collect();
        let place = match mine.first() {
            Some(_) => {
                let same = |a: &Mat4, b: &Mat4| a.abs_diff_eq(*b, 1e-3 * a.to_cols_array().iter().fold(1.0f32, |m, v| m.max(v.abs())));
                let plain: Vec<Mat4> = mine.iter().map(|c| c.4).collect();
                let linked: Vec<Mat4> = mine.iter().map(|c| link_of.get(&c.1).copied().unwrap_or(Mat4::IDENTITY) * c.4).collect();
                let agree = |v: &[Mat4]| v.iter().all(|m| same(m, &v[0]));
                let near = |a: &Mat4| (*a - rest_global[&m]).to_cols_array().iter().map(|x| x.abs()).sum::<f32>();
                let mesh_bind = match (agree(&plain), agree(&linked)) {
                    (true, false) => plain[0],
                    (false, true) => linked[0],
                    _ => if near(&linked[0]) < near(&plain[0]) { linked[0] } else { plain[0] },
                };
                conv * mesh_bind * geometric
            }
            None => conv * rest_global[&m] * geometric,
        };
        let base = points.len() as u32;
        let count = verts.len() / 3;
        for v in verts.chunks_exact(3) {
            points.push(place.transform_point3(Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32)));
        }
        if !bones.is_empty() {
            let mut list: Vec<Vec<(u16, f32)>> = vec![Vec::new(); count];
            for c in &mine {
                let b = bone_of.get(&c.1).copied().unwrap_or(0) as u16;
                for (k, &vi) in c.2.iter().enumerate() {
                    let w = c.3.get(k).copied().unwrap_or(0.0) as f32;
                    if w > 0.001 && (vi as usize) < count {
                        list[vi as usize].push((b, w));
                    }
                }
            }
            let attach = {
                let mut p = Some(m);
                let mut found = None;
                while let Some(q) = p {
                    if let Some(&b) = bone_of.get(&q) {
                        found = Some(b);
                        break;
                    }
                    p = model_parent.get(&q).copied();
                }
                found.unwrap_or(0) as u16
            };
            for mut l in list {
                if l.is_empty() {
                    l.push((attach, 1.0));
                }
                l.sort_by(|a, b| b.1.total_cmp(&a.1));
                l.truncate(4);
                let s: f32 = l.iter().map(|x| x.1).sum();
                l.iter_mut().for_each(|x| x.1 /= s.max(1e-6));
                weights.push(l);
            }
        }
        let layer = |n: &str| geo.child(n);
        let uv_layer = layer("LayerElementUV");
        let uvs = uv_layer.and_then(|l| l.data("UV")).map(|p| p.floats()).unwrap_or_default();
        let uv_idx = uv_layer.and_then(|l| l.data("UVIndex")).map(|p| p.ints());
        let uv_map = uv_layer.and_then(|l| l.data("MappingInformationType")).map(|p| p.text().to_string()).unwrap_or_default();
        let uv_at = |corner: usize, vert: usize| -> Option<Vec2> {
            let k = if uv_map == "ByControlPoint" || uv_map == "ByVertice" || uv_map == "ByVertex" { vert } else { corner };
            let i = match &uv_idx {
                Some(ix) => *ix.get(k)? as usize,
                None => k,
            };
            let u = *uvs.get(i * 2)?;
            let v = *uvs.get(i * 2 + 1)?;
            Some(Vec2::new(u as f32, 1.0 - v as f32))
        };
        let mat_layer = layer("LayerElementMaterial");
        let mat_ids = mat_layer.and_then(|l| l.data("Materials")).map(|p| p.ints()).unwrap_or_default();
        let all_same = mat_layer.and_then(|l| l.data("MappingInformationType")).is_none_or(|p| p.text() == "AllSame");
        let my_mats: Vec<i64> = kids_of[&m].iter().filter(|(k, _)| kind(*k) == "Material").map(|(k, _)| *k).collect();
        let mut corner = 0usize;
        let mut poly_n = 0usize;
        let mut cur: Vec<u32> = Vec::new();
        let mut cur_uv: Vec<Option<Vec2>> = Vec::new();
        for &raw in &poly {
            let end = raw < 0;
            let vi = if end { (!raw) as usize } else { raw as usize };
            cur.push(base + vi as u32);
            cur_uv.push(uv_at(corner, vi));
            corner += 1;
            if end {
                if cur.len() >= 3 {
                    let slot = if all_same { mat_ids.first().copied().unwrap_or(0) } else { mat_ids.get(poly_n).copied().unwrap_or(0) };
                    let mid = my_mats.get(slot.max(0) as usize).copied();
                    let (tex, tint) = match mid {
                        Some(id) => {
                            let mname = by_id.get(&id).map(|n| crate::convert::clean_name(&n.obj_name())).unwrap_or_default();
                            let folder = if mat_total <= 1 { name.to_string() } else { format!("{name}_{mname}") };
                            material(id, &folder)
                        }
                        None => (None, None),
                    };
                    let mut f = Face::new(std::mem::take(&mut cur));
                    if cur_uv.iter().all(|u| u.is_some()) {
                        f.uv = Some(cur_uv.iter().map(|u| u.unwrap()).collect());
                    }
                    f.texture = tex;
                    f.color = tint;
                    f.opacity = mid.and_then(opacity_of);
                    faces.push(f);
                }
                cur.clear();
                cur_uv.clear();
                poly_n += 1;
            }
        }
    }
    if faces.iter().all(|f| f.texture.is_none()) {
        let loose = crate::convert::loose_set(root, name);
        if let Some(set) = crate::convert::write_set(name, &loose) {
            notes.push(format!("{}: used the textures found next to it ({set})", file_name(src)));
            for f in faces.iter_mut() {
                f.texture = Some(set.clone());
                f.color = None;
            }
        }
    }

    let mut clips = Vec::new();
    if !bones.is_empty() {
        for stack in objects.all("AnimationStack") {
            let sid = stack.prop(0).map(|p| p.id()).unwrap_or(0);
            let Some(layer) = kids_of.get(&sid).and_then(|v| v.iter().find(|(k, _)| kind(*k) == "AnimationLayer")).map(|(k, _)| *k) else { continue };
            let mut chans: Vec<(i64, u8, [Option<Curve>; 3], Vec3)> = Vec::new();
            for (cn, _) in kids_of.get(&layer).cloned().unwrap_or_default() {
                if kind(cn) != "AnimationCurveNode" {
                    continue;
                }
                let Some((target, slot)) = parents_of.get(&cn).and_then(|v| v.iter().find(|(p, _)| kind(*p) == "Model")).cloned() else { continue };
                let path = match slot.as_str() {
                    "Lcl Translation" => 0,
                    "Lcl Rotation" => 1,
                    "Lcl Scaling" => 2,
                    _ => continue,
                };
                let node = by_id[&cn];
                let defaults = Vec3::new(
                    node.p70("d|X").and_then(|v| v.first().copied()).unwrap_or(0.0) as f32,
                    node.p70("d|Y").and_then(|v| v.first().copied()).unwrap_or(0.0) as f32,
                    node.p70("d|Z").and_then(|v| v.first().copied()).unwrap_or(0.0) as f32,
                );
                let mut curves: [Option<Curve>; 3] = [None, None, None];
                for (cv, which) in kids_of.get(&cn).cloned().unwrap_or_default() {
                    let Some(c) = by_id.get(&cv).filter(|n| n.name == "AnimationCurve") else { continue };
                    let k = match which.as_str() {
                        "d|X" => 0,
                        "d|Y" => 1,
                        "d|Z" => 2,
                        _ => continue,
                    };
                    let times = c.data("KeyTime").map(|p| p.ints()).unwrap_or_default().iter().map(|&t| (t as f64 / TICKS) as f32).collect();
                    let vals = c.data("KeyValueFloat").map(|p| p.floats()).unwrap_or_default().iter().map(|&v| v as f32).collect();
                    curves[k] = Some(Curve { times, vals });
                }
                chans.push((target, path, curves, defaults));
            }
            let start = chans.iter().flat_map(|c| c.2.iter().flatten()).filter_map(|c| c.times.first().copied()).fold(f32::INFINITY, f32::min);
            let end = chans.iter().flat_map(|c| c.2.iter().flatten()).filter_map(|c| c.times.last().copied()).fold(f32::NEG_INFINITY, f32::max);
            if !start.is_finite() || end <= start {
                continue;
            }
            let length = end - start;
            let frames = ((length * 30.0).ceil() as usize).max(1);
            let mut rot_keys: Vec<Vec<Key>> = vec![Vec::new(); bones.len()];
            let mut off_keys: Vec<Vec<Key>> = vec![Vec::new(); bones.len()];
            for f in 0..=frames {
                let t = (f as f32 / 30.0).min(length);
                let mut xf = rest.clone();
                for (target, path, curves, defaults) in &chans {
                    let Some(x) = xf.get_mut(target) else { continue };
                    let cur = match path {
                        0 => &mut x.t,
                        1 => &mut x.r,
                        _ => &mut x.s,
                    };
                    for k in 0..3 {
                        let v = match &curves[k] {
                            Some(c) => c.at(start + t),
                            None => continue,
                        };
                        cur[k] = v;
                    }
                    let _ = defaults;
                }
                let g = globals(&xf);
                let mats: Vec<Mat4> = (0..bones.len()).map(|b| conv * g[&bone_model[b]] * bind[b].inverse() * conv_inv).collect();
                for b in 0..bones.len() {
                    let d = match bones[b].parent {
                        Some(p) => mats[p].inverse() * mats[b],
                        None => mats[b],
                    };
                    let (_, r, tr) = d.to_scale_rotation_translation();
                    let h = bones[b].head;
                    let off = tr - h + r * h;
                    let (y, x, z) = r.to_euler(EulerRot::YXZ);
                    let mut e = Vec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees());
                    if let Some(prev) = rot_keys[b].last() {
                        e = Vec3::new(crate::convert::unwrap_deg(prev.v.x, e.x), crate::convert::unwrap_deg(prev.v.y, e.y), crate::convert::unwrap_deg(prev.v.z, e.z));
                    }
                    rot_keys[b].push(Key { t, v: e, ease: None });
                    off_keys[b].push(Key { t, v: off, ease: None });
                }
            }
            let mut tracks = Vec::new();
            for b in 0..bones.len() {
                if rot_keys[b].iter().any(|k| k.v.abs().max_element() > 0.05) {
                    tracks.push(Track { channel: Channel::Bone(bones[b].name.clone()), keys: std::mem::take(&mut rot_keys[b]) });
                }
                if off_keys[b].iter().any(|k| k.v.abs().max_element() > 1e-4) {
                    tracks.push(Track { channel: Channel::BoneOffset(bones[b].name.clone()), keys: std::mem::take(&mut off_keys[b]) });
                }
            }
            if tracks.is_empty() {
                continue;
            }
            let raw = stack.obj_name();
            let cname = raw.rsplit_once('|').map(|(_, b)| b.to_string()).unwrap_or(raw);
            let cname = if cname.is_empty() || cname == "mixamo.com" || cname.starts_with("Take ") { name.replace('_', " ") } else { cname };
            clips.push(Clip { name: cname, length, looping: true, interp: Interp::Linear, tracks });
        }
    }
    let skinned = !clusters.is_empty();
    if !bones.is_empty() && skinned {
        notes.push(format!(
            "{}: {} bones, {}",
            file_name(src),
            bones.len(),
            if clips.is_empty() { "no animations".to_string() } else { format!("animations: {}", clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")) }
        ));
    }
    let rig = (!bones.is_empty() && skinned).then(|| Rig { bones, skin: weights, ..Default::default() });
    let clips = if rig.is_some() { clips } else { Vec::new() };
    Ok(Model { points, faces, smooth: 40.0, rig, clips })
}

fn texture_file(tid: i64, by_id: &HashMap<i64, &Node>, kids_of: &HashMap<i64, Vec<(i64, String)>>, dir: &Path, root: &Path) -> Option<PathBuf> {
    let tex = by_id.get(&tid)?;
    let names: Vec<String> = ["RelativeFilename", "FileName", "Filename"].iter().filter_map(|k| tex.data(k)).map(|p| p.text().to_string()).filter(|s| !s.is_empty()).collect();
    for n in &names {
        let p = dir.join(n.replace('\\', "/"));
        if p.is_file() && crate::texture::is_image(&p) {
            return Some(p);
        }
        let abs = PathBuf::from(n);
        if abs.is_absolute() && abs.is_file() && crate::texture::is_image(&abs) {
            return Some(abs);
        }
    }
    for n in &names {
        if let Some(p) = crate::convert::find_file(root, n).filter(|p| crate::texture::is_image(p)) {
            return Some(p);
        }
    }
    for (vid, _) in kids_of.get(&tid).cloned().unwrap_or_default() {
        let Some(video) = by_id.get(&vid).filter(|n| n.name == "Video") else { continue };
        let Some(Prop::Bytes(data)) = video.child("Content").and_then(|c| c.props.first()).cloned() else { continue };
        if data.len() < 16 {
            continue;
        }
        let fname = video.data("RelativeFilename").or_else(|| video.data("Filename")).map(|p| p.text().replace('\\', "/")).unwrap_or_default();
        let ext = if data.starts_with(&[0x89, b'P', b'N', b'G']) {
            "png"
        } else if data.starts_with(&[0xFF, 0xD8]) {
            "jpg"
        } else {
            let e = Path::new(&fname).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if e == "png" || e == "jpg" || e == "jpeg" {
                if e == "png" { "png" } else { "jpg" }
            } else {
                match image::load_from_memory(&data) {
                    Ok(img) => {
                        let out = std::env::temp_dir().join(format!("rustez_fbxtex_{}_{tid}.png", std::process::id()));
                        img.save(&out).ok()?;
                        return Some(out);
                    }
                    Err(_) => continue,
                }
            }
        };
        let stem = Path::new(&fname).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| format!("tex{tid}"));
        let out = std::env::temp_dir().join(format!("rustez_fbxtex_{}_{stem}.{ext}", std::process::id()));
        std::fs::write(&out, &data).ok()?;
        return Some(out);
    }
    None
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}
