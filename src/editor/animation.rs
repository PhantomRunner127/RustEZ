use three_d::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke};
use three_d::egui::PointerButton as MouseButton;

use super::details::{grid, section, vec3_row};
use super::viewport::{dist_to_ring, dist_to_segment, draw_gizmo, euler_near, gizmo_at, ring_hit, ring_turn, Projector, SELECT};
use super::{Editor, GizmoMode};
use crate::actor::*;
use crate::anim::{self, Channel, Clip, Interp};
use crate::math::*;
use crate::rig::Rig;

#[derive(Clone, Debug)]
struct DragBone {
    bone: usize,
    start_pose: Vec3,
    start_tail: Vec3,
    start_offset: Vec3,
    parent: Quat,
    frame: Quat,
}

#[derive(Clone, Debug)]
pub(super) struct PoseDrag {
    axis: usize,
    start_mouse: Pos2,
    dir2d: egui::Vec2,
    px_per_unit: f32,
    axis_dir: Vec3,
    bones: Vec<DragBone>,
    editing: bool,
    moving: bool,
    center: Vec3,
    ring: Option<(Vec3, f32)>,
}

#[derive(Default)]
pub(super) struct AnimEditor {
    pub open: bool,
    pub clip: usize,
    pub time: f32,
    pub playing: bool,
    pub autokey: bool,
    pub edit_bones: bool,
    pub bone: Option<usize>,
    pub more: Vec<usize>,
    pub pose_mode: bool,
    pub key: Option<(Channel, usize)>,
    pub copied: Option<Vec3>,
    pub vr_open: bool,
    actor: Option<ActorId>,
    key_drag: Option<(Channel, usize, f32, f32)>,
    scrubbing: bool,
    pose_drag: Option<PoseDrag>,
    applied: Option<(ActorId, usize, u32, u64)>,
    before: Option<(ActorId, u64, Actor)>,
    seen: Vec<(Channel, Vec3)>,
}

impl AnimEditor {
    pub fn reset(&mut self) {
        let (open, autokey, copied, vr_open) = (self.open, self.autokey, self.copied, self.vr_open);
        *self = AnimEditor { open, autokey, copied, vr_open, ..Default::default() };
    }

    pub fn follow(&mut self, id: ActorId) {
        if self.actor != Some(id) {
            let pose = self.pose_mode;
            self.reset();
            self.pose_mode = pose;
            self.actor = Some(id);
        }
    }

    pub fn picked(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self.bone.into_iter().collect();
        for &b in &self.more {
            if !v.contains(&b) {
                v.push(b);
            }
        }
        v
    }

    pub fn is_picked(&self, b: usize) -> bool {
        self.bone == Some(b) || self.more.contains(&b)
    }

    pub fn pick(&mut self, b: Option<usize>, add: bool) {
        if !add {
            self.bone = b;
            self.more.clear();
            return;
        }
        let Some(b) = b else { return };
        if self.bone == Some(b) {
            self.bone = self.more.pop();
        } else if let Some(i) = self.more.iter().position(|&x| x == b) {
            self.more.remove(i);
        } else {
            if let Some(old) = self.bone {
                self.more.push(old);
            }
            self.bone = Some(b);
        }
    }

    pub fn invalidate(&mut self) {
        self.applied = None;
        self.seen.clear();
    }
}

pub(super) fn refresh_snapshot(cache: &mut Option<(ActorId, u64, Actor)>, a: &Actor, fp_now: u64) {
    if let Some((_, f, snap)) = cache.as_mut().filter(|(i, _, _)| *i == a.id) {
        if *f == fp_now {
            return;
        }
        snap.transform = a.transform;
        if let (Some(dm), Some(sm)) = (snap.mesh.as_mut(), a.mesh.as_ref()) {
            dm.color = sm.color;
        }
        if let (Some(dl), Some(sl)) = (snap.light.as_mut(), a.light.as_ref()) {
            dl.intensity = sl.intensity;
        }
        if let (Some(dr), Some(sr)) = (rig_mut(snap), rig_of(a)) {
            if dr.bones.len() == sr.bones.len() {
                for (d, s) in dr.bones.iter_mut().zip(&sr.bones) {
                    d.pose = s.pose;
                    d.offset = s.offset;
                }
            }
        }
        if crate::fingerprint::of(&*snap) == fp_now {
            *f = fp_now;
            return;
        }
    }
    *cache = Some((a.id, fp_now, a.clone()));
}

pub(super) fn rig_of(a: &Actor) -> Option<&Rig> {
    a.mesh.as_ref()?.model.as_ref()?.rig.as_ref()
}

fn rig_mut(a: &mut Actor) -> Option<&mut Rig> {
    a.mesh.as_mut()?.model.as_mut()?.rig.as_mut()
}

pub(super) fn add_rig(a: &mut Actor) {
    let Some(m) = a.mesh.as_mut() else { return };
    let shape = m.shape;
    let model = m.model.get_or_insert_with(|| crate::model::Model::from_shape(shape));
    if model.rig.is_some() {
        return;
    }
    let (c, h) = model.bounds();
    let bottom = c - Vec3::new(0.0, h.y, 0.0);
    let top = c + Vec3::new(0.0, h.y, 0.0);
    let mut rig = Rig::default();
    rig.bones.push(crate::rig::Bone { name: "Root".into(), parent: None, head: bottom, tail: c, pose: Vec3::ZERO, offset: Vec3::ZERO, reach: 0.0 });
    rig.bones.push(crate::rig::Bone { name: "Upper".into(), parent: Some(0), head: c, tail: top, pose: Vec3::ZERO, offset: Vec3::ZERO, reach: 0.0 });
    model.rig = Some(rig);
}

pub(super) fn rig_ui(ui: &mut egui::Ui, a: &mut Actor, st: &mut AnimEditor) {
    if rig_of(a).is_none() {
        return;
    }
    st.follow(a.id);
    let id = a.id;
    let model = a.mesh.as_mut().unwrap().model.as_mut().unwrap();
    let rig = model.rig.as_mut().unwrap();
    let mut rename: Option<(String, String)> = None;
    let removed = section(ui, "🔗 Rig", true, |ui| {
        ui.horizontal(|ui| {
            let label = if st.pose_mode { "■ Exit Pose Mode" } else { "🔗 Pose Mode" };
            if ui
                .button(label)
                .on_hover_text("Click bones in the viewport.\nE rotates the bone, W moves it and the mesh follows.\nEsc leaves Pose Mode.")
                .clicked()
            {
                st.pose_mode = !st.pose_mode;
            }
            if st.pose_mode {
                ui.toggle_value(&mut st.edit_bones, "✏ Edit Bones").on_hover_text("W drags bone tips to place the bones (rest pose only).\nHold Shift with W for the same thing.");
            }
            if ui.button("Reset Pose").on_hover_text("Put every bone back to its rest pose").clicked() {
                rig.reset_pose();
            }
        });
        if st.bone.is_some_and(|b| b >= rig.bones.len()) {
            st.bone = None;
        }
        let nb = rig.bones.len();
        st.more.retain(|&b| b < nb);
        let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
        for i in 0..rig.bones.len() {
            let mut depth = 0;
            let mut p = rig.bones[i].parent;
            while let Some(q) = p.filter(|&q| q < rig.bones.len() && depth < 32) {
                depth += 1;
                p = rig.bones[q].parent;
            }
            ui.horizontal(|ui| {
                ui.add_space(depth as f32 * 12.0);
                if ui
                    .selectable_label(st.is_picked(i), format!("🔗 {}", rig.bones[i].name))
                    .on_hover_text("Shift or Ctrl click to select more than one bone")
                    .clicked()
                {
                    st.pick(Some(i), add);
                }
            });
        }
        ui.horizontal(|ui| {
            let child = if st.bone.is_some() { "➕ Child Bone" } else { "➕ Bone" };
            if ui.button(child).on_hover_text("Adds a bone at the tip of the selected bone").clicked() {
                let b = rig.add_bone(st.bone);
                st.pick(Some(b), false);
            }
            if st.bone.is_some() && ui.button("➕ Root Bone").clicked() {
                let b = rig.add_bone(None);
                st.pick(Some(b), false);
            }
            if st.bone.is_some() {
                let n = st.picked().len();
                let tip = if n > 1 { format!("Delete the {n} selected bones") } else { "Delete the selected bone".to_string() };
                if ui.button("🗑").on_hover_text(tip).clicked() {
                    let mut gone = st.picked();
                    gone.sort_unstable();
                    for b in gone.into_iter().rev() {
                        if b < rig.bones.len() {
                            rig.remove_bone(b);
                        }
                    }
                    st.pick(None, false);
                }
                if n > 1 {
                    ui.label(RichText::new(format!("{n} bones selected")).weak());
                }
            }
        });
        if let Some(b) = st.bone {
            grid(("bone", id, b), ui, |ui| {
                ui.label("Name");
                let mut name = rig.bones[b].name.clone();
                if ui.text_edit_singleline(&mut name).changed() {
                    let name = name.trim().to_string();
                    if !name.is_empty() && rig.find(&name).is_none() {
                        rename = Some((rig.bones[b].name.clone(), name.clone()));
                        rig.bones[b].name = name;
                    }
                }
                ui.end_row();
                ui.label("Parent");
                let current = rig.bones[b].parent.and_then(|p| rig.bones.get(p)).map_or("None".to_string(), |p| p.name.clone());
                egui::ComboBox::from_id_salt(("bone_parent", id, b)).selected_text(current).show_ui(ui, |ui| {
                    ui.selectable_value(&mut rig.bones[b].parent, None, "None");
                    for j in 0..b {
                        let n = rig.bones[j].name.clone();
                        ui.selectable_value(&mut rig.bones[b].parent, Some(j), n);
                    }
                });
                ui.end_row();
                ui.label("Head").on_hover_text("Where the bone starts and pivots (model space)");
                vec3_row(ui, &mut rig.bones[b].head, 0.01);
                ui.end_row();
                ui.label("Tip").on_hover_text("Where the bone ends (model space)");
                let mut tail = rig.bones[b].tail;
                vec3_row(ui, &mut tail, 0.01);
                if tail != rig.bones[b].tail {
                    rig.move_tail(b, tail);
                }
                ui.end_row();
                ui.label("Pose Rotation").on_hover_text("Pitch, yaw and roll of the bone away from its rest pose, in degrees");
                vec3_row(ui, &mut rig.bones[b].pose, 0.5);
                ui.end_row();
                ui.label("Pose Move").on_hover_text("How far the bone is moved away from its rest place, in its parent's space");
                vec3_row(ui, &mut rig.bones[b].offset, 0.01);
                ui.end_row();
            });
        }
        ui.horizontal(|ui| {
            ui.label("Skin Stiffness").on_hover_text("Low = soft bends shared between bones\nHigh = each part follows its nearest bone");
            ui.add(egui::Slider::new(&mut rig.falloff, 0.5..=12.0));
        });
    });
    if removed {
        model.rig = None;
        st.pose_mode = false;
        st.pick(None, false);
    }
    if let (Some((old, new)), Some(an)) = (rename, a.animation.as_mut()) {
        for c in &mut an.clips {
            for t in &mut c.tracks {
                if t.channel == Channel::BoneOffset(old.clone()) {
                    t.channel = Channel::BoneOffset(new.clone());
                } else if t.channel == Channel::Bone(old.clone()) {
                    t.channel = Channel::Bone(new.clone());
                }
            }
        }
    }
}

pub(super) fn animation_ui(ui: &mut egui::Ui, a: &mut Actor, st: &mut AnimEditor) {
    let id = a.id;
    let Some(an) = a.animation.as_mut() else { return };
    let removed = section(ui, "🎬 Animation", true, |ui| {
        grid(("anim", id), ui, |ui| {
            ui.label("Clips");
            ui.label(an.clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", "));
            ui.end_row();
            ui.label("Autoplay").on_hover_text("This clip starts playing when the game starts");
            let text = if an.autoplay.is_empty() { "None".to_string() } else { an.autoplay.clone() };
            egui::ComboBox::from_id_salt(("autoplay", id)).selected_text(text).show_ui(ui, |ui| {
                ui.selectable_value(&mut an.autoplay, String::new(), "None");
                for c in &an.clips {
                    ui.selectable_value(&mut an.autoplay, c.name.clone(), &c.name);
                }
            });
            ui.end_row();
            ui.label("Speed").on_hover_text("Playback speed: 1 is normal, 2 is twice as fast");
            ui.add(egui::DragValue::new(&mut an.speed).speed(0.01).range(-10.0..=10.0).max_decimals(2));
            ui.end_row();
            ui.label("Crossfade (s)").on_hover_text("How long switching from one clip to another blends");
            ui.add(egui::DragValue::new(&mut an.blend).speed(0.01).range(0.0..=5.0).max_decimals(2));
            ui.end_row();
        });
        if ui.button("🎬 Open Animation Editor").clicked() {
            st.open = true;
        }
    });
    if removed {
        a.animation = None;
    }
}

fn fp<T: serde::Serialize>(v: &T) -> u64 {
    crate::fingerprint::of(v)
}

fn key_under(clip: &Clip, m: Pos2, rows: &[(Channel, f32)], tx: &dyn Fn(f32) -> f32) -> Option<(Channel, usize)> {
    let mut best: Option<((Channel, usize), f32)> = None;
    for (ch, y) in rows {
        let Some(tr) = clip.track(ch) else { continue };
        for (i, k) in tr.keys.iter().enumerate() {
            let d = Pos2::new(tx(k.t), *y).distance(m);
            if d < 8.0 && best.as_ref().is_none_or(|b| d < b.1) {
                best = Some(((ch.clone(), i), d));
            }
        }
    }
    best.map(|b| b.0)
}

fn ruler_step(len: f32, px: f32) -> f32 {
    for s in [0.05, 0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0] {
        if s / len.max(1e-3) * px >= 45.0 {
            return s;
        }
    }
    60.0
}

impl Editor {
    pub(super) fn animation_window(&mut self, ctx: &egui::Context) {
        if !self.anim.open || self.playing() {
            return;
        }
        let mut open = true;
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        egui::Window::new("🎬 Animation Editor")
            .open(&mut open)
            .default_size([780.0, 300.0])
            .min_width(520.0)
            .resizable(true)
            .show(ctx, |ui| self.anim_body(ui, dt));
        if !open {
            self.anim.open = false;
            self.anim.playing = false;
            self.anim.key = None;
        }
    }

    fn anim_body(&mut self, ui: &mut egui::Ui, dt: f32) {
        let Some(idx) = self.selected.and_then(|id| self.world.actors.iter().position(|a| a.id == id)) else {
            ui.label(RichText::new("Select an actor to animate it.").weak());
            return;
        };
        let id = self.world.actors[idx].id;
        self.anim.follow(id);
        if self.world.actors[idx].animation.is_none() {
            ui.label(format!("{} has no Animation component yet.", self.world.actors[idx].name));
            if ui.button("➕ Add Animation").clicked() {
                self.checkpoint();
                self.world.actors[idx].animation = Some(Default::default());
                self.dirty = true;
            }
            return;
        }

        let fp0 = fp(&self.world.actors[idx]);
        refresh_snapshot(&mut self.anim.before, &self.world.actors[idx], fp0);
        let st = &mut self.anim;
        let a = &mut self.world.actors[idx];

        if st.autokey && !st.playing && st.key_drag.is_none() && !st.seen.is_empty() {
            let clip_i = st.clip;
            let t = st.time;
            let changed: Vec<(Channel, Vec3)> = st
                .seen
                .iter()
                .filter_map(|(ch, old)| anim::read(a, ch).filter(|v| (*v - *old).length() > 1e-5).map(|v| (ch.clone(), v)))
                .collect();
            if let Some(c) = a.animation.as_mut().and_then(|an| an.clips.get_mut(clip_i)) {
                for (ch, v) in changed {
                    c.set_key(&ch, t, v);
                }
            }
        }

        let channels = anim::channels(a);
        let pose_bones: Vec<String> = if st.pose_mode {
            rig_of(a).map(|r| st.picked().into_iter().filter_map(|b| r.bones.get(b).map(|b| b.name.clone())).collect()).unwrap_or_default()
        } else {
            Vec::new()
        };
        let values: Vec<(Channel, Vec3)> = channels.iter().filter_map(|c| anim::read(a, c).map(|v| (c.clone(), v))).collect();
        let an = a.animation.as_mut().unwrap();
        if an.clips.is_empty() {
            an.clips.push(Clip::new("Idle"));
        }
        if st.clip >= an.clips.len() {
            st.clip = 0;
        }

        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(150.0);
                ui.label(RichText::new("Clips").strong());
                egui::ScrollArea::vertical().id_salt("anim_clips").max_height(150.0).show(ui, |ui| {
                    for i in 0..an.clips.len() {
                        let auto = an.autoplay == an.clips[i].name;
                        let text = if auto { format!("▶ {}", an.clips[i].name) } else { an.clips[i].name.clone() };
                        if ui.selectable_label(st.clip == i, text).on_hover_text(if auto { "Autoplays when the game starts" } else { "" }).clicked() {
                            st.clip = i;
                            st.time = 0.0;
                            st.key = None;
                            st.playing = false;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.small_button("➕").on_hover_text("New clip").clicked() {
                        let name = an.unique_name("Clip");
                        an.clips.push(Clip::new(name));
                        st.clip = an.clips.len() - 1;
                        st.key = None;
                    }
                    if ui.small_button("🗐").on_hover_text("Duplicate clip").clicked() {
                        let mut c = an.clips[st.clip].clone();
                        c.name = an.unique_name(&format!("{} Copy", c.name));
                        an.clips.insert(st.clip + 1, c);
                        st.clip += 1;
                        st.key = None;
                    }
                    if an.clips.len() > 1 && ui.small_button("🗑").on_hover_text("Delete clip").clicked() {
                        let gone = an.clips.remove(st.clip);
                        if an.autoplay == gone.name {
                            an.autoplay.clear();
                        }
                        st.clip = st.clip.saturating_sub(1);
                        st.key = None;
                    }
                });
                ui.label("Name");
                let mut name = an.clips[st.clip].name.clone();
                if ui.text_edit_singleline(&mut name).changed() {
                    let name = name.trim().to_string();
                    let old = an.clips[st.clip].name.clone();
                    if !name.is_empty() && (name.eq_ignore_ascii_case(&old) || an.clip(&name).is_none()) {
                        if an.autoplay == old {
                            an.autoplay = name.clone();
                        }
                        an.clips[st.clip].name = name;
                    }
                }
                let mut auto = an.autoplay == an.clips[st.clip].name;
                if ui.checkbox(&mut auto, "Autoplay").changed() {
                    an.autoplay = if auto { an.clips[st.clip].name.clone() } else { String::new() };
                }
                if ui.button("⏺ Record from VR").on_hover_text("Record your headset and controllers through SteamVR into a new clip").clicked() {
                    st.vr_open = true;
                }
            });
            ui.separator();
            ui.vertical(|ui| {
                let clip = &mut an.clips[st.clip];
                ui.horizontal(|ui| {
                    if ui.button("⏮").on_hover_text("Back to the start").clicked() {
                        st.time = 0.0;
                    }
                    let play = if st.playing { "⏸" } else { "▶" };
                    if ui.button(play).on_hover_text("Play the clip in the viewport").clicked() {
                        st.playing = !st.playing;
                        if st.playing && !clip.looping && st.time >= clip.length {
                            st.time = 0.0;
                        }
                    }
                    if ui.button("⏹").on_hover_text("Stop and go back to the start").clicked() {
                        st.playing = false;
                        st.time = 0.0;
                    }
                    ui.label("Time");
                    ui.add(egui::DragValue::new(&mut st.time).speed(0.01).range(0.0..=clip.length).max_decimals(2).suffix(" s"));
                    ui.label("Length");
                    ui.add(egui::DragValue::new(&mut clip.length).speed(0.01).range(0.05..=600.0).max_decimals(2).suffix(" s"));
                    ui.checkbox(&mut clip.looping, "Loop");
                    egui::ComboBox::from_id_salt(("interp", id)).selected_text(clip.interp.name()).width(105.0).show_ui(ui, |ui| {
                        for i in Interp::ALL {
                            ui.selectable_value(&mut clip.interp, i, i.name()).on_hover_text(i.hint());
                        }
                    })
                    .response
                    .on_hover_text("The clip's ease: how values move between keys. A key can pick its own ease instead.");
                });
                ui.horizontal(|ui| {
                    let what = match pose_bones.len() {
                        0 => "Key Position, Rotation and Scale".to_string(),
                        1 => format!("Key the bone {}", pose_bones[0]),
                        n => format!("Key the {n} selected bones"),
                    };
                    let key_btn = egui::Button::new(RichText::new("🔑 Key").strong()).fill(Color32::from_rgb(120, 90, 20));
                    if ui.add(key_btn).on_hover_text(format!("{what} at the playhead")).clicked() {
                        let chs: Vec<Channel> = if pose_bones.is_empty() {
                            vec![Channel::Position, Channel::Rotation, Channel::Scale]
                        } else {
                            let mut v = Vec::new();
                            for b in &pose_bones {
                                let off = Channel::BoneOffset(b.clone());
                                let moved = clip.track(&off).is_some() || values.iter().any(|(c, v)| *c == off && *v != Vec3::ZERO);
                                v.push(Channel::Bone(b.clone()));
                                if moved {
                                    v.push(off);
                                }
                            }
                            v
                        };
                        for ch in chs {
                            if let Some((_, v)) = values.iter().find(|(c, _)| *c == ch) {
                                clip.set_key(&ch, st.time, *v);
                            }
                        }
                    }
                    ui.menu_button("Key ⏷", |ui| {
                        for (ch, v) in &values {
                            if ui.button(ch.label()).clicked() {
                                clip.set_key(ch, st.time, *v);
                                ui.close();
                            }
                        }
                        let bones: Vec<&(Channel, Vec3)> = values.iter().filter(|(c, _)| matches!(c, Channel::Bone(_) | Channel::BoneOffset(_))).collect();
                        if !bones.is_empty() && ui.button("All Bones").clicked() {
                            for (ch, v) in bones {
                                clip.set_key(ch, st.time, *v);
                            }
                            ui.close();
                        }
                        if !clip.tracks.is_empty() && ui.button("Every Track In This Clip").clicked() {
                            let chs: Vec<Channel> = clip.tracks.iter().map(|t| t.channel.clone()).collect();
                            for ch in chs {
                                if let Some((_, v)) = values.iter().find(|(c, _)| *c == ch) {
                                    clip.set_key(&ch, st.time, *v);
                                }
                            }
                            ui.close();
                        }
                    });
                    let ak = RichText::new("⏺ Autokey").color(if st.autokey { Color32::from_rgb(255, 90, 90) } else { Color32::GRAY });
                    ui.toggle_value(&mut st.autokey, ak).on_hover_text("When on, any change you make to the actor or its bones is keyed at the playhead");
                    ui.separator();
                    if let Some((ch, i)) = st.key.clone() {
                        let mut del = false;
                        if let Some(k) = clip.track(&ch).and_then(|t| t.keys.get(i)).copied() {
                            ui.label(RichText::new(format!("{} key", ch.label())).color(SELECT));
                            let mut kt = k.t;
                            let mut kv = k.v;
                            ui.add(egui::DragValue::new(&mut kt).speed(0.01).range(0.0..=clip.length).max_decimals(2).suffix(" s"));
                            vec3_row(ui, &mut kv, if ch.is_angle() { 0.5 } else { 0.01 });
                            if kt != k.t || kv != k.v {
                                let tr = clip.track_mut(&ch);
                                tr.keys[i] = crate::anim::Key { t: kt, v: kv, ease: k.ease };
                                tr.sort();
                                st.key = tr.keys.iter().position(|q| q.t == kt && q.v == kv).map(|j| (ch.clone(), j));
                            }
                            let mut ke = k.ease;
                            let shown = ke.map_or(format!("Clip ({})", clip.interp.name()), |e| e.name().to_string());
                            egui::ComboBox::from_id_salt(("key_ease", id)).selected_text(shown).width(110.0).show_ui(ui, |ui| {
                                ui.selectable_value(&mut ke, None, format!("Clip ({})", clip.interp.name()))
                                    .on_hover_text("Use the clip's ease");
                                for e in Interp::ALL {
                                    ui.selectable_value(&mut ke, Some(e), e.name()).on_hover_text(e.hint());
                                }
                            })
                            .response
                            .on_hover_text("How this key eases into the next one");
                            if ke != k.ease {
                                if let Some(key) = clip.track_mut(&ch).keys.get_mut(i) {
                                    key.ease = ke;
                                }
                            }
                            if ui.small_button("Copy").on_hover_text("Ctrl+C").clicked() {
                                st.copied = Some(k.v);
                            }
                            if ui.small_button("🗑").on_hover_text("Delete key (Delete)").clicked() {
                                del = true;
                            }
                        } else {
                            st.key = None;
                        }
                        if st.copied.is_some() && ui.small_button("Paste").on_hover_text("Paste the copied value as a key at the playhead (Ctrl+V)").clicked() {
                            let v = st.copied.unwrap();
                            let tr = clip.track_mut(&ch);
                            tr.set_key(st.time, v);
                            st.key = tr.keys.iter().position(|q| (q.t - st.time).abs() < 1e-3).map(|j| (ch.clone(), j));
                        }
                        if del {
                            delete_key(clip, st);
                        }
                    } else {
                        ui.label(RichText::new("Click a ♦ to edit it").weak());
                    }
                });

                let rows: Vec<Channel> = clip.tracks.iter().map(|t| t.channel.clone()).collect();
                let row_h = 22.0;
                let ruler_h = 20.0;
                let label_w = 150.0;
                let h = ruler_h + row_h * rows.len().max(1) as f32 + 6.0;
                let mut remove_track: Option<Channel> = None;
                egui::ScrollArea::vertical()
                    .id_salt(("anim_tracks", id))
                    .max_height(420.0)
                    .auto_shrink([false, true])
                    .scroll_source(egui::scroll_area::ScrollSource::SCROLL_BAR | egui::scroll_area::ScrollSource::MOUSE_WHEEL)
                    .show(ui, |ui| {
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width().max(300.0), h), Sense::click_and_drag());
                    let view = rect.intersect(ui.clip_rect());
                    let p = ui.painter_at(view);
                    let top = view.top();
                    let len = clip.length.max(0.05);
                    let x0 = rect.left() + label_w;
                    let x1 = rect.right() - 10.0;
                    let tx = |t: f32| x0 + t / len * (x1 - x0);
                    let xt = |x: f32| ((x - x0) / (x1 - x0) * len).clamp(0.0, len);
                    p.rect_filled(view, 3.0, Color32::from_gray(24));
                    let step = ruler_step(len, x1 - x0);
                    let mut grid = Vec::new();
                    let mut t = 0.0;
                    while t <= len + 1e-4 {
                        grid.push(t);
                        t += step;
                    }
                    for &t in &grid {
                        let x = tx(t);
                        p.line_segment([Pos2::new(x, top + ruler_h - 6.0), Pos2::new(x, view.bottom())], Stroke::new(1.0f32, Color32::from_gray(48)));
                    }
                    let row_y: Vec<(Channel, f32)> = rows.iter().enumerate().map(|(i, c)| (c.clone(), rect.top() + ruler_h + row_h * (i as f32 + 0.5) + 2.0)).collect();
                    let vis: Vec<(Channel, f32)> =
                        row_y.iter().filter(|(_, y)| *y + row_h * 0.5 > top + ruler_h && *y - row_h * 0.5 < view.bottom()).cloned().collect();
                    let hover = ui.input(|i| i.pointer.hover_pos());
                    let mut diamonds = egui::epaint::Mesh::default();
                    let mut diamond = |c: Pos2, s: f32, col: Color32| {
                        let i = diamonds.vertices.len() as u32;
                        for d in [egui::vec2(0.0, -s), egui::vec2(s, 0.0), egui::vec2(0.0, s), egui::vec2(-s, 0.0)] {
                            diamonds.colored_vertex(c + d, col);
                        }
                        diamonds.add_triangle(i, i + 1, i + 2);
                        diamonds.add_triangle(i, i + 2, i + 3);
                    };
                    let mut selected_key: Option<Pos2> = None;
                    for (ch, y) in &vis {
                        let i = row_y.iter().position(|(c, _)| c == ch).unwrap_or(0);
                        if i % 2 == 1 {
                            p.rect_filled(Rect::from_center_size(Pos2::new(rect.center().x, *y), egui::vec2(rect.width(), row_h)), 0.0, Color32::from_white_alpha(6));
                        }
                        p.text(Pos2::new(rect.left() + 8.0, *y), Align2::LEFT_CENTER, ch.label(), FontId::proportional(13.0), Color32::from_gray(220));
                        let xpos = Pos2::new(x0 - 14.0, *y);
                        let hot = hover.is_some_and(|m| m.distance(xpos) < 8.0);
                        p.text(xpos, Align2::CENTER_CENTER, "✖", FontId::proportional(11.0), if hot { Color32::from_rgb(255, 120, 120) } else { Color32::from_gray(90) });
                        if hot && resp.clicked_by(MouseButton::Primary) {
                            remove_track = Some(ch.clone());
                        }
                        if let Some(tr) = clip.track(ch) {
                            let sel_k = st.key.as_ref().filter(|(c, _)| c == ch).map(|(_, k)| *k);
                            let mut last_x = f32::NEG_INFINITY;
                            for (k, key) in tr.keys.iter().enumerate() {
                                let c = Pos2::new(tx(key.t), *y);
                                if sel_k == Some(k) {
                                    selected_key = Some(c);
                                    continue;
                                }
                                if c.x - last_x < 1.5 {
                                    continue;
                                }
                                last_x = c.x;
                                diamond(c, 6.5, Color32::BLACK);
                                diamond(c, 5.0, Color32::from_gray(215));
                            }
                        }
                    }
                    if let Some(c) = selected_key {
                        diamond(c, 8.5, Color32::BLACK);
                        diamond(c, 7.0, SELECT);
                    }
                    p.add(egui::Shape::mesh(diamonds));
                    if rows.is_empty() {
                        p.text(Pos2::new(x0 + 8.0, rect.top() + ruler_h + row_h * 0.5 + 2.0), Align2::LEFT_CENTER, "No tracks yet: press 🔑 Key, or add a track below", FontId::proportional(13.0), Color32::from_gray(140));
                    }
                    p.rect_filled(Rect::from_min_max(Pos2::new(view.left(), top), Pos2::new(view.right(), top + ruler_h)), 0.0, Color32::from_gray(24));
                    p.rect_filled(Rect::from_min_max(Pos2::new(x0, top), Pos2::new(x1, top + ruler_h)), 0.0, Color32::from_gray(38));
                    for &t in &grid {
                        let x = tx(t);
                        p.line_segment([Pos2::new(x, top + ruler_h - 6.0), Pos2::new(x, top + ruler_h)], Stroke::new(1.0f32, Color32::from_gray(60)));
                        p.text(Pos2::new(x + 2.0, top + 2.0), Align2::LEFT_TOP, format!("{}", (t * 100.0).round() / 100.0), FontId::proportional(11.0), Color32::from_gray(170));
                    }
                    let px = tx(st.time.clamp(0.0, len));
                    p.line_segment([Pos2::new(px, top), Pos2::new(px, view.bottom())], Stroke::new(2.0f32, Color32::from_rgb(240, 70, 70)));
                    p.add(egui::Shape::convex_polygon(
                        vec![Pos2::new(px - 6.0, top), Pos2::new(px + 6.0, top), Pos2::new(px, top + 8.0)],
                        Color32::from_rgb(240, 70, 70),
                        Stroke::NONE,
                    ));

                    if resp.drag_started_by(MouseButton::Primary) {
                        let o = ui.input(|i| i.pointer.press_origin()).unwrap_or_default();
                        if let Some((ch, k)) = key_under(clip, o, &vis, &tx).filter(|_| o.y >= top + ruler_h) {
                            let t0 = clip.track(&ch).unwrap().keys[k].t;
                            st.key = Some((ch.clone(), k));
                            st.key_drag = Some((ch, k, t0, o.x));
                        } else if o.x >= x0 - 4.0 {
                            st.scrubbing = true;
                            st.playing = false;
                        }
                    }
                    if resp.dragged_by(MouseButton::Primary) {
                        let m = hover.unwrap_or_default();
                        if let Some((ch, k, t0, ox)) = st.key_drag.clone() {
                            let mut nt = (t0 + (m.x - ox) / (x1 - x0) * len).clamp(0.0, len);
                            if !ui.input(|i| i.modifiers.shift) {
                                nt = (nt * 100.0).round() / 100.0;
                            }
                            let tr = clip.track_mut(&ch);
                            if let Some(key) = tr.keys.get_mut(k) {
                                key.t = nt;
                                let v = key.v;
                                tr.sort();
                                let j = tr.keys.iter().position(|q| q.t == nt && q.v == v).unwrap_or(k);
                                st.key = Some((ch.clone(), j));
                                st.key_drag = Some((ch, j, t0, ox));
                            }
                        } else if st.scrubbing {
                            st.time = xt(m.x);
                        }
                    }
                    if resp.drag_stopped() {
                        if let Some((ch, _, _, _)) = st.key_drag.take() {
                            let tr = clip.track_mut(&ch);
                            let mut seen: Vec<f32> = Vec::new();
                            tr.keys.retain(|k| {
                                let dup = seen.iter().any(|s| (s - k.t).abs() < 1e-3);
                                seen.push(k.t);
                                !dup
                            });
                            st.key = st.key.clone().filter(|(c, i)| clip.track(c).is_some_and(|t| *i < t.keys.len()));
                        }
                        st.scrubbing = false;
                    }
                    if resp.clicked_by(MouseButton::Primary) && remove_track.is_none() {
                        if let Some(m) = hover {
                            let on_ruler = m.y < top + ruler_h;
                            match key_under(clip, m, &vis, &tx).filter(|_| !on_ruler) {
                                Some(k) => st.key = Some(k),
                                None if m.x >= x0 - 4.0 => {
                                    st.time = xt(m.x);
                                    st.key = None;
                                    st.playing = false;
                                }
                                None => st.key = None,
                            }
                        }
                    }
                });
                if let Some(ch) = remove_track {
                    clip.tracks.retain(|t| t.channel != ch);
                    st.key = None;
                }
                ui.horizontal(|ui| {
                    ui.menu_button("➕ Track", |ui| {
                        let mut any = false;
                        for (ch, v) in &values {
                            if clip.track(ch).is_none() {
                                any = true;
                                if ui.button(ch.label()).clicked() {
                                    clip.set_key(ch, st.time, *v);
                                    ui.close();
                                }
                            }
                        }
                        if !any {
                            ui.label("Every property already has a track");
                        }
                    });
                    ui.label(RichText::new("Drag ♦ to move a key (Shift = no snapping) · click the ruler to scrub · Delete removes the selected key").weak().small());
                });
            });
        });

        if fp(&self.world.actors[idx]) != fp0 {
            let before = self.anim.before.take().unwrap().2;
            self.after_edit(|lvl| {
                if let Some(slot) = lvl.actors.iter_mut().find(|x| x.id == before.id) {
                    *slot = before.clone();
                }
            });
            self.anim.applied = None;
        }

        let st = &mut self.anim;
        let a = &mut self.world.actors[idx];
        let an = a.animation.as_ref().unwrap();
        let Some(clip) = an.clips.get(st.clip) else { return };
        let (clip_len, clip_loop) = (clip.length, clip.looping);
        let clip_fp = fp(clip);
        if st.playing {
            st.time += dt * an.speed;
            if st.time > clip_len || st.time < 0.0 {
                if clip_loop {
                    st.time = st.time.rem_euclid(clip_len.max(0.05));
                } else {
                    st.time = st.time.clamp(0.0, clip_len);
                    st.playing = false;
                }
            }
            ui.ctx().request_repaint();
        }
        let want = (id, st.clip, (st.time * 10000.0).round() as u32, clip_fp);
        if st.applied.as_ref() != Some(&want) && st.key_drag.is_none() {
            let clip = clip.clone();
            anim::apply_clip(a, &clip, st.time);
            st.applied = Some(want);
        }
        st.seen = anim::channels(a).into_iter().filter_map(|c| anim::read(a, &c).map(|v| (c, v))).collect();
    }

    fn anim_clip_mut(&mut self) -> Option<&mut Clip> {
        let id = self.selected?;
        let i = self.anim.clip;
        self.world.get_mut(id)?.animation.as_mut()?.clips.get_mut(i)
    }

    pub(super) fn anim_key_shortcut(&mut self, delete: bool, copy: bool, paste: bool) -> bool {
        if !self.anim.open || self.anim.key.is_none() || self.playing() {
            return false;
        }
        if !(delete || copy || paste) {
            return true;
        }
        if delete || paste {
            self.checkpoint();
        }
        let time = self.anim.time;
        let Some((ch, i)) = self.anim.key.clone() else { return true };
        let copied = self.anim.copied;
        let Some(clip) = self.anim_clip_mut() else { return true };
        let mut st_key = Some((ch.clone(), i));
        let mut st_copied = copied;
        if copy {
            st_copied = clip.track(&ch).and_then(|t| t.keys.get(i)).map(|k| k.v).or(copied);
        }
        if paste {
            if let Some(v) = copied {
                let tr = clip.track_mut(&ch);
                tr.set_key(time, v);
                st_key = tr.keys.iter().position(|q| (q.t - time).abs() < 1e-3).map(|j| (ch.clone(), j));
            }
        }
        if delete {
            let tr = clip.track_mut(&ch);
            if i < tr.keys.len() {
                tr.keys.remove(i);
            }
            if tr.keys.is_empty() {
                clip.tracks.retain(|t| t.channel != ch);
            }
            st_key = None;
        }
        self.anim.key = st_key;
        self.anim.copied = st_copied;
        self.anim.applied = None;
        self.dirty = true;
        true
    }

    pub(super) fn pose_viewport(&mut self, ctx: &egui::Context, resp: &egui::Response, rect: Rect, painter: &egui::Painter) {
        let Some(id) = self.selected else {
            self.anim.pose_mode = false;
            return;
        };
        self.anim.follow(id);
        let Some(a) = self.world.get(id) else { return };
        let Some(rig) = rig_of(a).map(|r| Rig { bones: r.bones.clone(), falloff: r.falloff, hold: r.hold, skin: Vec::new() }) else {
            self.anim.pose_mode = false;
            return;
        };
        if !ctx.egui_wants_keyboard_input() && !ctx.input(|i| i.modifiers.command) && !resp.dragged_by(MouseButton::Secondary) {
            if ctx.input(|i| i.key_pressed(egui::Key::W)) {
                self.gizmo = GizmoMode::Move;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::E) || i.key_pressed(egui::Key::R) || i.key_pressed(egui::Key::T)) {
                self.gizmo = GizmoMode::Rotate;
            }
        }
        let moving = self.gizmo == GizmoMode::Move;
        let editing = moving && (self.anim.edit_bones || ctx.input(|i| i.modifiers.shift));
        let mode = if moving { GizmoMode::Move } else { GizmoMode::Rotate };
        let tf = a.transform;
        let cam = self.cam.clone();
        let proj = Projector { cam: &cam, rect };
        let joints = rig.posed_joints();
        let rots = rig.rotations();
        let bone = self.anim.bone.filter(|&b| b < rig.bones.len());
        let axes_of = |q: Quat| [q * Vec3::X, q * Vec3::Y, q * Vec3::Z];
        let gizmo = bone.and_then(|b| {
            if moving {
                gizmo_at(&proj, tf.point(if editing { joints[b].1 } else { joints[b].0 }), axes_of(tf.quat()), mode, 0.6)
            } else {
                gizmo_at(&proj, tf.point(joints[b].0), axes_of(tf.quat() * rots[b]), mode, 0.6)
            }
        });
        let hover = ctx.input(|i| i.pointer.hover_pos());
        let hovered_axis = match (&gizmo, hover, &self.anim.pose_drag) {
            (_, _, Some(d)) => Some(d.axis),
            (Some(g), Some(m), None) if resp.hovered() => (0..3)
                .map(|i| (i, if g.rings[i].is_empty() { dist_to_segment(m, g.origin, g.ends[i]) } else { dist_to_ring(m, &g.rings[i]) }))
                .filter(|(_, d)| *d < 9.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i),
            _ => None,
        };

        if resp.drag_started_by(MouseButton::Primary) {
            if let (Some(axis), Some(g), Some(b)) = (hovered_axis, &gizmo, bone) {
                let start_mouse = ctx.input(|i| i.pointer.press_origin()).unwrap_or_default();
                let axes = if moving { axes_of(tf.quat()) } else { axes_of(tf.quat() * rots[b]) };
                let axis_dir = axes[axis];
                let mut v = g.ends[axis] - g.origin;
                if !g.rings[axis].is_empty() {
                    let origin3 = tf.point(joints[b].0);
                    let (_, pt) = g.rings[axis].iter().min_by(|a, b| a.0.distance(start_mouse).total_cmp(&b.0.distance(start_mouse))).copied().unwrap();
                    let tangent = axis_dir.cross(pt - origin3).normalize_or_zero();
                    if let (Some(s0), Some(s1)) = (proj.to_screen(pt), proj.to_screen(pt + tangent * g.length * 0.2)) {
                        v = s1 - s0;
                    }
                }
                let px = v.length().max(1.0);
                self.checkpoint();
                let mut picked = self.anim.picked();
                picked.retain(|&p| p < rig.bones.len());
                if !picked.contains(&b) {
                    picked.insert(0, b);
                }
                let bones = picked
                    .into_iter()
                    .map(|p| DragBone {
                        bone: p,
                        start_pose: rig.bones[p].pose,
                        start_tail: rig.bones[p].tail,
                        start_offset: rig.bones[p].offset,
                        parent: rig.parent_rotation(p),
                        frame: tf.quat() * rig.parent_rotation(p),
                    })
                    .collect();
                let center = tf.point(joints[b].0);
                let ring = if moving { None } else { ring_hit(&proj, center, axis_dir, start_mouse, 0.25).map(|h| (h, 0.0)) };
                self.anim.pose_drag = Some(PoseDrag { axis, start_mouse, dir2d: v / px, px_per_unit: px / g.length, axis_dir, bones, editing, moving, center, ring });
            }
        }
        if let Some(d) = self.anim.pose_drag.clone() {
            if resp.dragged_by(MouseButton::Primary) {
                let m = hover.unwrap_or(d.start_mouse);
                let pixels = (m - d.start_mouse).dot(d.dir2d);
                let units = pixels / d.px_per_unit;
                let snap = self.snap.active(ctx).then_some(self.snap);
                let posed = rig.is_posed();
                if let Some(r) = self.world.get_mut(id).and_then(rig_mut) {
                    if d.moving {
                        let s = tf.scale;
                        let mut delta = Vec3::ZERO;
                        delta[d.axis] = units / if s[d.axis].abs() < 1e-4 { 1e-4 } else { s[d.axis] };
                        if let Some(s) = snap {
                            delta[d.axis] = super::Snap::round(delta[d.axis], s.grid * 0.1);
                        }
                        for db in &d.bones {
                            if db.bone >= r.bones.len() {
                                continue;
                            }
                            if d.editing {
                                if !posed {
                                    r.move_tail(db.bone, db.start_tail + delta);
                                }
                            } else {
                                r.bones[db.bone].offset = db.start_offset + db.parent.inverse() * delta;
                            }
                        }
                    } else {
                        let mut deg = match d.ring {
                            Some((h, prev)) => ring_turn(&proj, d.center, d.axis_dir, h, m, prev),
                            None => pixels * 0.5,
                        };
                        if let Some(r) = self.anim.pose_drag.as_mut().and_then(|x| x.ring.as_mut()) {
                            r.1 = deg;
                        }
                        if let Some(s) = snap {
                            deg = super::Snap::round(deg, s.angle);
                        }
                        let rot = Quat::from_axis_angle(d.axis_dir.normalize_or(Vec3::Y), deg.to_radians());
                        for db in &d.bones {
                            if db.bone < r.bones.len() {
                                let local = db.frame.inverse() * rot * db.frame * rotation_quat(db.start_pose);
                                r.bones[db.bone].pose = euler_near(local, db.start_pose);
                            }
                        }
                    }
                    self.dirty = true;
                }
            } else {
                self.anim.pose_drag = None;
            }
        }

        if resp.clicked_by(MouseButton::Primary) && hovered_axis.is_none() {
            if let Some(m) = hover {
                let add = ctx.input(|i| i.modifiers.shift || i.modifiers.command);
                let hit = joints
                    .iter()
                    .enumerate()
                    .filter_map(|(i, (h, t))| {
                        let (hs, ts) = (proj.to_screen(tf.point(*h))?, proj.to_screen(tf.point(*t))?);
                        Some((i, dist_to_segment(m, hs, ts)))
                    })
                    .filter(|(_, d)| *d < 10.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(i, _)| i);
                if hit.is_some() || !add {
                    self.anim.pick(hit, add);
                }
            }
        }

        if let Some(a) = self.world.get(id) {
            let picked = self.anim.picked();
            draw_bones(painter, &proj, a, &picked, true);
        }
        if let Some(g) = &gizmo {
            draw_gizmo(painter, g, mode, hovered_axis);
        }
        let info = if editing {
            let warn = if rig.is_posed() { "   (Reset Pose first: bones are placed in the rest pose)" } else { "" };
            format!("✏ Edit Bones · W drags the bone tip at rest{warn} · Shift+W does this without the toggle · Esc exits")
        } else {
            "🔗 Pose Mode · click a bone (Shift or Ctrl adds more) · E rotate · W move (the mesh follows) · Shift+W or ✏ Edit Bones places tips at rest · Esc exits".to_string()
        };
        painter.text(rect.left_top() + egui::vec2(10.0, 8.0), Align2::LEFT_TOP, info, FontId::proportional(13.0), Color32::from_rgb(255, 200, 120));
    }
}

fn delete_key(clip: &mut Clip, st: &mut AnimEditor) {
    if let Some((ch, i)) = st.key.take() {
        let tr = clip.track_mut(&ch);
        if i < tr.keys.len() {
            tr.keys.remove(i);
        }
        if tr.keys.is_empty() {
            clip.tracks.retain(|t| t.channel != ch);
        }
    }
}

pub(super) fn draw_bones(p: &egui::Painter, proj: &Projector, a: &Actor, selected: &[usize], active: bool) {
    let Some(rig) = rig_of(a) else { return };
    for (i, (h, t)) in rig.posed_joints().into_iter().enumerate() {
        let (Some(hs), Some(ts)) = (proj.to_screen(a.transform.point(h)), proj.to_screen(a.transform.point(t))) else { continue };
        let sel = selected.contains(&i);
        let color = if sel {
            SELECT
        } else if active {
            Color32::from_rgb(120, 200, 255)
        } else {
            Color32::from_rgba_unmultiplied(120, 200, 255, 110)
        };
        let dir = ts - hs;
        let len = dir.length();
        if len < 2.0 {
            p.circle_filled(hs, 4.0, color);
            continue;
        }
        let n = dir / len;
        let side = egui::vec2(-n.y, n.x) * (len * 0.12).clamp(2.0, 9.0);
        let mid = hs + dir * 0.2;
        let w: f32 = if sel { 2.5 } else { 1.5 };
        p.add(egui::Shape::closed_line(vec![hs, mid + side, ts, mid - side], Stroke::new(w, color)));
        p.circle_filled(hs, if sel { 4.5 } else { 3.0 }, color);
    }
}

impl Editor {
    pub(super) fn sync_rest_pose(&mut self) {
        let modeled = self.modeling.as_ref().map(|m| m.actor);
        for a in &mut self.world.actors {
            let id = a.id;
            if let Some(rig) = rig_mut(a) {
                rig.hold = Some(id) == modeled;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor_with_posed_arm() -> (Editor, ActorId) {
        let mut a = Actor::cube("Arm");
        add_rig(&mut a);
        let rig = rig_mut(&mut a).unwrap();
        rig.bones[1].pose = Vec3::new(0.0, 0.0, 40.0);
        rig.bones[0].offset = Vec3::new(0.5, 0.0, 0.0);
        let mut world = crate::world::World::new();
        let id = world.spawn(a);
        let mut e = Editor::new(world, "untitled_test.ron".into(), std::rc::Rc::new(Default::default()), Default::default());
        e.selected = Some(id);
        (e, id)
    }

    fn pose_of(e: &Editor, id: ActorId) -> (Vec<Vec3>, Vec<Vec3>, bool) {
        let a = e.world.get(id).unwrap();
        let rig = rig_of(a).unwrap();
        let posed = a.mesh.as_ref().unwrap().model.as_ref().unwrap().posed().is_some();
        (rig.bones.iter().map(|b| b.pose).collect(), rig.bones.iter().map(|b| b.offset).collect(), posed)
    }

    #[test]
    fn modeling_shows_the_rest_mesh_and_every_way_out_keeps_the_pose() {
        let (mut e, id) = editor_with_posed_arm();
        let start = pose_of(&e, id);
        assert!(start.2);

        e.start_modeling();
        e.sync_rest_pose();
        let during = pose_of(&e, id);
        assert_eq!((&during.0, &during.1), (&start.0, &start.1), "the pose is kept");
        assert!(!during.2, "the rest mesh shows while modeling");
        e.stop_modeling();
        e.sync_rest_pose();
        assert_eq!(pose_of(&e, id), start, "leaving Modeling puts the pose back");

        e.start_modeling();
        e.sync_rest_pose();
        e.world.get_mut(id).unwrap().transform.position.x += 1.0;
        e.checkpoint();
        e.undo();
        e.sync_rest_pose();
        assert!(!pose_of(&e, id).2, "still modeling after undo, so still the rest mesh");
        e.modeling = None;
        e.sync_rest_pose();
        assert_eq!(pose_of(&e, id), start, "the pose survives undo while modeling");
    }
}
