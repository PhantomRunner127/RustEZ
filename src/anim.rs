use serde::{Deserialize, Serialize};

use crate::actor::Actor;
use crate::math::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Interp {
    #[default]
    Smooth,
    Linear,
    Step,
    SuperSmooth,
    EaseIn,
    EaseOut,
    EaseInOut,
    Sine,
    Snappy,
    Overshoot,
    Anticipate,
    Bounce,
    Elastic,
}

impl Interp {
    pub const ALL: [Interp; 13] = [
        Interp::Smooth,
        Interp::SuperSmooth,
        Interp::Linear,
        Interp::Step,
        Interp::EaseIn,
        Interp::EaseOut,
        Interp::EaseInOut,
        Interp::Sine,
        Interp::Snappy,
        Interp::Overshoot,
        Interp::Anticipate,
        Interp::Bounce,
        Interp::Elastic,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Interp::Smooth => "Smooth",
            Interp::Linear => "Linear",
            Interp::Step => "Step",
            Interp::SuperSmooth => "Super Smooth",
            Interp::EaseIn => "Ease In",
            Interp::EaseOut => "Ease Out",
            Interp::EaseInOut => "Ease In-Out",
            Interp::Sine => "Sine",
            Interp::Snappy => "Snappy",
            Interp::Overshoot => "Overshoot",
            Interp::Anticipate => "Anticipate",
            Interp::Bounce => "Bounce",
            Interp::Elastic => "Elastic",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Interp::Smooth => "Starts and stops gently",
            Interp::Linear => "Constant speed, no easing",
            Interp::Step => "Jumps to the next key, no in-between",
            Interp::SuperSmooth => "Even gentler start and stop than Smooth",
            Interp::EaseIn => "Starts slow, ends fast",
            Interp::EaseOut => "Starts fast, ends slow",
            Interp::EaseInOut => "Slow, fast in the middle, slow",
            Interp::Sine => "Soft, wave-like start and stop",
            Interp::Snappy => "Waits, zips across, then settles",
            Interp::Overshoot => "Goes a bit past the next key, then settles back",
            Interp::Anticipate => "Pulls back a little before moving",
            Interp::Bounce => "Bounces into place like a dropped ball",
            Interp::Elastic => "Springs past the key and wobbles into place",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Channel {
    Position,
    Rotation,
    Scale,
    Color,
    Intensity,
    Bone(String),
    BoneOffset(String),
}

impl Channel {
    pub fn label(&self) -> String {
        match self {
            Channel::Position => "Position".into(),
            Channel::Rotation => "Rotation".into(),
            Channel::Scale => "Scale".into(),
            Channel::Color => "Color".into(),
            Channel::Intensity => "Light Intensity".into(),
            Channel::Bone(b) => format!("🔗 {b}"),
            Channel::BoneOffset(b) => format!("🔗 {b} Move"),
        }
    }

    pub fn is_angle(&self) -> bool {
        matches!(self, Channel::Rotation | Channel::Bone(_))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    pub t: f32,
    pub v: Vec3,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ease: Option<Interp>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub channel: Channel,
    pub keys: Vec<Key>,
}

impl Track {
    pub fn sort(&mut self) {
        self.keys.sort_by(|a, b| a.t.total_cmp(&b.t));
    }

    pub fn set_key(&mut self, t: f32, v: Vec3) {
        match self.keys.iter_mut().find(|k| (k.t - t).abs() < 1e-3) {
            Some(k) => k.v = v,
            None => {
                self.keys.push(Key { t, v, ease: None });
                self.sort();
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Clip {
    pub name: String,
    pub length: f32,
    pub looping: bool,
    pub interp: Interp,
    pub tracks: Vec<Track>,
}

impl Default for Clip {
    fn default() -> Self {
        Clip { name: "Clip".into(), length: 1.0, looping: true, interp: Interp::Smooth, tracks: Vec::new() }
    }
}

impl Clip {
    pub fn new(name: impl Into<String>) -> Self {
        Clip { name: name.into(), ..Default::default() }
    }

    pub fn track(&self, ch: &Channel) -> Option<&Track> {
        self.tracks.iter().find(|t| &t.channel == ch)
    }

    pub fn track_mut(&mut self, ch: &Channel) -> &mut Track {
        let i = match self.tracks.iter().position(|t| &t.channel == ch) {
            Some(i) => i,
            None => {
                self.tracks.push(Track { channel: ch.clone(), keys: Vec::new() });
                self.tracks.sort_by(|a, b| a.channel.cmp(&b.channel));
                self.tracks.iter().position(|t| &t.channel == ch).unwrap()
            }
        };
        &mut self.tracks[i]
    }

    pub fn set_key(&mut self, ch: &Channel, t: f32, v: Vec3) {
        self.track_mut(ch).set_key(t, v);
    }

    pub fn local_time(&self, t: f32) -> f32 {
        let len = self.length.max(1e-3);
        if self.looping { t.rem_euclid(len) } else { t.clamp(0.0, len) }
    }

    pub fn sample(&self, t: f32) -> Vec<(Channel, Vec3)> {
        let t = self.local_time(t);
        self.tracks
            .iter()
            .filter_map(|tr| sample_keys(&tr.keys, t, self.interp, self.looping.then_some(self.length)).map(|v| (tr.channel.clone(), v)))
            .collect()
    }
}

pub fn ease(interp: Interp, f: f32) -> f32 {
    use std::f32::consts::PI;
    let f = f.clamp(0.0, 1.0);
    let (c1, c3) = (1.70158f32, 2.70158f32);
    match interp {
        Interp::Linear => f,
        Interp::Smooth => f * f * (3.0 - 2.0 * f),
        Interp::Step => 0.0,
        Interp::SuperSmooth => f * f * f * (f * (f * 6.0 - 15.0) + 10.0),
        Interp::EaseIn => f * f * f,
        Interp::EaseOut => 1.0 - (1.0 - f).powi(3),
        Interp::EaseInOut => {
            if f < 0.5 {
                4.0 * f * f * f
            } else {
                1.0 - (-2.0 * f + 2.0).powi(3) / 2.0
            }
        }
        Interp::Sine => -((PI * f).cos() - 1.0) / 2.0,
        Interp::Snappy => {
            if f <= 0.0 {
                0.0
            } else if f >= 1.0 {
                1.0
            } else if f < 0.5 {
                2f32.powf(20.0 * f - 10.0) / 2.0
            } else {
                (2.0 - 2f32.powf(-20.0 * f + 10.0)) / 2.0
            }
        }
        Interp::Overshoot => 1.0 + c3 * (f - 1.0).powi(3) + c1 * (f - 1.0).powi(2),
        Interp::Anticipate => c3 * f * f * f - c1 * f * f,
        Interp::Bounce => {
            let (n, d) = (7.5625f32, 2.75f32);
            if f < 1.0 / d {
                n * f * f
            } else if f < 2.0 / d {
                let g = f - 1.5 / d;
                n * g * g + 0.75
            } else if f < 2.5 / d {
                let g = f - 2.25 / d;
                n * g * g + 0.9375
            } else {
                let g = f - 2.625 / d;
                n * g * g + 0.984375
            }
        }
        Interp::Elastic => {
            if f <= 0.0 {
                0.0
            } else if f >= 1.0 {
                1.0
            } else {
                2f32.powf(-10.0 * f) * ((f * 10.0 - 0.75) * (2.0 * PI / 3.0)).sin() + 1.0
            }
        }
    }
}

pub fn sample_keys(keys: &[Key], t: f32, interp: Interp, wrap: Option<f32>) -> Option<Vec3> {
    let first = keys.first()?;
    let last = keys.last()?;
    if keys.len() == 1 {
        return Some(first.v);
    }
    if t <= first.t || t >= last.t {
        let Some(len) = wrap.filter(|l| *l > last.t - first.t + 1e-4) else {
            return Some(if t <= first.t { first.v } else { last.v });
        };
        let gap = len - last.t + first.t;
        let since = if t >= last.t { t - last.t } else { t + len - last.t };
        return Some(last.v.lerp(first.v, ease(last.ease.unwrap_or(interp), since / gap.max(1e-4))));
    }
    let i = keys.iter().position(|k| k.t > t)?;
    let (a, b) = (keys[i - 1], keys[i]);
    let f = (t - a.t) / (b.t - a.t).max(1e-6);
    Some(a.v.lerp(b.v, ease(a.ease.unwrap_or(interp), f)))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnimationComponent {
    pub clips: Vec<Clip>,
    pub autoplay: String,
    pub speed: f32,
    pub blend: f32,
}

impl Default for AnimationComponent {
    fn default() -> Self {
        AnimationComponent { clips: vec![Clip::new("Idle")], autoplay: String::new(), speed: 1.0, blend: 0.25 }
    }
}

impl AnimationComponent {
    pub fn clip(&self, name: &str) -> Option<&Clip> {
        self.clips.iter().find(|c| c.name.eq_ignore_ascii_case(name))
    }

    pub fn unique_name(&self, base: &str) -> String {
        if self.clip(base).is_none() {
            return base.to_string();
        }
        (2..).map(|n| format!("{base} {n}")).find(|n| self.clip(n).is_none()).unwrap()
    }
}

#[derive(Clone, Debug, Default)]
pub struct AnimState {
    pub clip: Option<String>,
    pub time: f32,
    pub playing: bool,
    pub prev: Option<(String, f32)>,
    pub fade: f32,
    pub fade_len: f32,
    pub blend: Option<(String, f32)>,
}

pub fn read(a: &Actor, ch: &Channel) -> Option<Vec3> {
    match ch {
        Channel::Position => Some(a.transform.position),
        Channel::Rotation => Some(a.transform.rotation),
        Channel::Scale => Some(a.transform.scale),
        Channel::Color => a.mesh.as_ref().map(|m| Vec3::from(m.color.to_array())),
        Channel::Intensity => a.light.as_ref().map(|l| Vec3::new(l.intensity, 0.0, 0.0)),
        Channel::Bone(b) => {
            let rig = a.mesh.as_ref()?.model.as_ref()?.rig.as_ref()?;
            rig.find(b).map(|i| rig.bones[i].pose)
        }
        Channel::BoneOffset(b) => {
            let rig = a.mesh.as_ref()?.model.as_ref()?.rig.as_ref()?;
            rig.find(b).map(|i| rig.bones[i].offset)
        }
    }
}

pub fn write(a: &mut Actor, ch: &Channel, v: Vec3) {
    match ch {
        Channel::Position => a.transform.position = v,
        Channel::Rotation => a.transform.rotation = v,
        Channel::Scale => a.transform.scale = v,
        Channel::Color => {
            if let Some(m) = a.mesh.as_mut() {
                m.color = Color::from_array(v.to_array());
            }
        }
        Channel::Intensity => {
            if let Some(l) = a.light.as_mut() {
                l.intensity = v.x.max(0.0);
            }
        }
        Channel::Bone(b) => {
            if let Some(rig) = a.mesh.as_mut().and_then(|m| m.model.as_mut()).and_then(|m| m.rig.as_mut()) {
                if let Some(i) = rig.find(b) {
                    rig.bones[i].pose = v;
                }
            }
        }
        Channel::BoneOffset(b) => {
            if let Some(rig) = a.mesh.as_mut().and_then(|m| m.model.as_mut()).and_then(|m| m.rig.as_mut()) {
                if let Some(i) = rig.find(b) {
                    rig.bones[i].offset = v;
                }
            }
        }
    }
}

pub fn channels(a: &Actor) -> Vec<Channel> {
    let mut out = vec![Channel::Position, Channel::Rotation, Channel::Scale];
    if a.mesh.is_some() {
        out.push(Channel::Color);
    }
    if a.light.is_some() {
        out.push(Channel::Intensity);
    }
    if let Some(rig) = a.mesh.as_ref().and_then(|m| m.model.as_ref()).and_then(|m| m.rig.as_ref()) {
        for b in &rig.bones {
            out.push(Channel::Bone(b.name.clone()));
            out.push(Channel::BoneOffset(b.name.clone()));
        }
    }
    out
}

pub fn apply_clip(a: &mut Actor, clip: &Clip, t: f32) {
    for (ch, v) in clip.sample(t) {
        write(a, &ch, v);
    }
}

pub fn play(a: &mut Actor, name: &str, fade: Option<f32>) -> bool {
    let Some(anim) = a.animation.as_ref() else { return false };
    let Some(clip) = anim.clip(name) else { return false };
    let name = clip.name.clone();
    let fade = fade.unwrap_or(anim.blend).max(0.0);
    let st = &mut a.rt.anim;
    if st.playing && st.clip.as_deref() == Some(name.as_str()) {
        return true;
    }
    st.prev = st.clip.take().filter(|_| fade > 0.0).map(|c| (c, st.time));
    st.fade = 0.0;
    st.fade_len = fade;
    st.clip = Some(name);
    st.time = 0.0;
    st.playing = true;
    true
}

pub fn stop(a: &mut Actor) {
    a.rt.anim.playing = false;
    a.rt.anim.prev = None;
}

pub fn is_playing(a: &Actor, name: Option<&str>) -> bool {
    let st = &a.rt.anim;
    st.playing && name.is_none_or(|n| st.clip.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(n)))
}

pub fn tick(a: &mut Actor, dt: f32) {
    let Some(anim) = a.animation.as_ref() else { return };
    if !a.rt.anim.playing {
        return;
    }
    let dt = dt * anim.speed;
    let st = &mut a.rt.anim;
    let Some(clip) = st.clip.as_deref().and_then(|n| anim.clip(n)).cloned() else {
        st.playing = false;
        return;
    };
    st.time += dt;
    if !clip.looping && st.time >= clip.length {
        st.time = clip.length;
        st.playing = false;
    }
    let mut values = clip.sample(st.time);
    if let Some((pname, ptime)) = st.prev.as_mut() {
        *ptime += dt;
        st.fade += dt.abs();
        let w = if st.fade_len > 0.0 { (st.fade / st.fade_len).clamp(0.0, 1.0) } else { 1.0 };
        if let Some(prev) = anim.clip(pname) {
            let old = prev.sample(*ptime);
            for (ch, v) in values.iter_mut() {
                if let Some((_, o)) = old.iter().find(|(c, _)| c == ch) {
                    *v = o.lerp(*v, ease(Interp::Smooth, w));
                }
            }
            if w < 1.0 {
                for (ch, o) in old {
                    if !values.iter().any(|(c, _)| *c == ch) {
                        values.push((ch, o));
                    }
                }
            }
        }
        if w >= 1.0 {
            st.prev = None;
        }
    }
    if let Some((bname, w)) = a.rt.anim.blend.clone() {
        if let Some(b) = anim.clip(&bname) {
            let frac = if clip.length > 0.0 { a.rt.anim.time / clip.length } else { 0.0 };
            let w = w.clamp(0.0, 1.0);
            for (ch, bv) in b.sample(frac * b.length) {
                match values.iter_mut().find(|(c, _)| *c == ch) {
                    Some((_, v)) => *v = v.lerp(bv, w),
                    None => {
                        let cur = read(a, &ch).unwrap_or(bv);
                        values.push((ch, cur.lerp(bv, w)));
                    }
                }
            }
        }
    }
    for (ch, v) in values {
        write(a, &ch, v);
    }
}

pub fn begin(a: &mut Actor) {
    let auto = a.animation.as_ref().map(|c| c.autoplay.clone()).unwrap_or_default();
    if !auto.trim().is_empty() {
        play(a, &auto, Some(0.0));
    }
}
