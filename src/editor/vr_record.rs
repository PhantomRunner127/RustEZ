use std::time::{Duration, Instant};

use three_d as td;
use three_d::context::{self as gl, HasContext};
use three_d::egui::{self, Color32, RichText};

use super::Editor;
use crate::actor::ActorId;
use crate::camera::{ViewCamera, Z_FAR, Z_NEAR};
use crate::math::*;
use crate::render::Renderer;
use crate::vr;

struct EyeTarget {
    color: td::Texture2D,
    depth: td::DepthTexture2D,
    gl: Option<u32>,
    tried: bool,
}

struct Eyes {
    size: (u32, u32),
    eyes: Vec<EyeTarget>,
}

#[derive(Clone, Copy)]
struct Anchor {
    eye: Vec3,
    yaw: f32,
    head: Vec3,
    head_yaw: f32,
    actor: Option<ActorId>,
}

impl Anchor {
    fn turn(&self) -> Quat {
        Quat::from_rotation_y((self.yaw - self.head_yaw).to_radians())
    }

    fn point(&self, p: Vec3) -> Vec3 {
        self.eye + self.turn() * (p - self.head)
    }
}

pub(super) struct VrPanel {
    link: Option<vr::Link>,
    opt: vr::Options,
    rate: f32,
    name: String,
    countdown: Option<Instant>,
    target: Option<ActorId>,
    note: String,
    tried: bool,
    headset: bool,
    quality: f32,
    eyes: Option<Eyes>,
    anchor: Option<Anchor>,
    swap: Option<i32>,
    fast: bool,
    fps: f32,
    last: Option<Instant>,
    draw_ms: f32,
}

impl Default for VrPanel {
    fn default() -> Self {
        VrPanel {
            link: None,
            opt: vr::Options::default(),
            rate: 60.0,
            name: "VR Take".into(),
            countdown: None,
            target: None,
            note: String::new(),
            tried: false,
            headset: true,
            quality: 0.6,
            eyes: None,
            anchor: None,
            swap: None,
            fast: true,
            fps: 0.0,
            last: None,
            draw_ms: 0.0,
        }
    }
}

impl VrPanel {
    fn close(&mut self) {
        self.link = None;
        self.countdown = None;
        self.target = None;
        self.tried = false;
        self.eyes = None;
        self.anchor = None;
    }
}

fn new_eye(ctx: &td::Context, w: u32, h: u32) -> EyeTarget {
    let color = td::Texture2D::new_empty::<[u8; 4]>(
        ctx,
        w,
        h,
        td::Interpolation::Linear,
        td::Interpolation::Linear,
        None,
        td::Wrapping::ClampToEdge,
        td::Wrapping::ClampToEdge,
    );
    let depth = td::DepthTexture2D::new::<f32>(ctx, w, h, td::Wrapping::ClampToEdge, td::Wrapping::ClampToEdge);
    EyeTarget { color, depth, gl: None, tried: false }
}

fn hand_look(a: Option<&crate::actor::Actor>) -> (Vec3, Color) {
    let Some(a) = a else { return (Vec3::new(0.08, 0.06, 0.11), Color::from_array([0.8, 0.8, 0.8])) };
    let Some(mesh) = a.mesh.as_ref() else { return (Vec3::new(0.08, 0.06, 0.11), Color::from_array([0.8, 0.8, 0.8])) };
    let h = match &mesh.model {
        Some(m) => m.bounds().1,
        None => mesh.shape.half_extents(),
    };
    let s = (h.z * 0.35).max(0.04);
    (Vec3::new(s * 0.9, s * 0.7, s * 1.2) * a.transform.scale.abs(), mesh.color)
}

fn yaw_of(q: Quat) -> f32 {
    q.to_euler(EulerRot::YXZ).0.to_degrees()
}

impl Editor {
    pub fn headset_active(&self) -> bool {
        self.vr.eyes.is_some() && self.vr.fast
    }

    pub fn headset_frame(&mut self, renderer: &mut Renderer, ctx: &td::Context) {
        let status = if self.vr.headset { self.vr.link.as_ref().map(|l| l.status()) } else { None };
        let hand_index = status.as_ref().map_or([None, None], |s| s.hands);
        let comp = status.and_then(|s| s.compositor);
        let Some(comp) = comp else {
            self.vr.eyes = None;
            self.vr.last = None;
            self.vr.fps = 0.0;
            if let Some(prev) = self.vr.swap.take() {
                vr::swap_interval(prev);
            }
            return;
        };
        if self.vr.swap.is_none() {
            self.vr.swap = Some(vr::swap_interval(0).unwrap_or(1));
        }
        let Some(poses) = comp.wait() else { return };
        let head = poses[0];
        let now = Instant::now();
        if let Some(prev) = self.vr.last.replace(now) {
            let dt = (now - prev).as_secs_f32().max(1e-4);
            self.vr.fps = if self.vr.fps <= 0.0 { 1.0 / dt } else { self.vr.fps * 0.9 + 0.1 / dt };
        }
        let started = now;
        if self.vr.anchor.is_none() {
            let actor = self.vr.target.or(self.selected).and_then(|id| self.world.actors.iter().find(|a| a.id == id));
            let (eye, yaw, id) = match actor {
                Some(a) => (crate::game::eye_position(a), a.transform.rotation.y, Some(a.id)),
                None => {
                    let c = self.view_camera();
                    (c.position, c.yaw, None)
                }
            };
            self.vr.anchor = Some(Anchor { eye, yaw, head: head.pos, head_yaw: yaw_of(head.rot), actor: id });
        }
        let anchor = self.vr.anchor.unwrap();
        let eyes = [comp.eye(0), comp.eye(1)];
        let x = eyes.iter().map(|e| e.left.abs().max(e.right.abs())).fold(0.1f32, f32::max);
        let y = eyes.iter().map(|e| e.top.abs().max(e.bottom.abs())).fold(0.1f32, f32::max);
        let (_, rh) = comp.render_size();
        let span = (eyes[0].bottom - eyes[0].top).abs().max(0.1);
        let h = ((rh.max(512) as f32) * (2.0 * y / span) * self.vr.quality).clamp(256.0, 2048.0).round() as u32;
        let w = ((h as f32) * x / y).round().max(16.0) as u32;
        if self.vr.eyes.as_ref().is_none_or(|e| e.size != (w, h)) {
            self.vr.eyes = Some(Eyes { size: (w, h), eyes: vec![new_eye(ctx, w, h), new_eye(ctx, w, h)] });
        }
        let fov = (2.0 * y.atan()).to_degrees();
        let turn = anchor.turn();
        let hide = anchor.actor;
        let (size, color) = hand_look(hide.and_then(|id| self.world.actors.iter().find(|a| a.id == id)));
        let hands: Vec<(Mat4, Color)> = hand_index
            .iter()
            .flatten()
            .filter_map(|i| poses.get(*i as usize))
            .filter(|p| p.valid)
            .map(|p| (Mat4::from_scale_rotation_translation(size, turn * p.rot, anchor.point(p.pos)), color))
            .collect();
        let world = &self.world;
        let targets = self.vr.eyes.as_mut().unwrap();
        let mut ready: Vec<(usize, u32, [f32; 4])> = Vec::new();
        for (i, (e, t)) in eyes.iter().zip(targets.eyes.iter_mut()).enumerate() {
            let pos = anchor.point(head.pos + head.rot * e.to_head.pos);
            let rot = turn * head.rot * e.to_head.rot;
            let fwd = rot * Vec3::NEG_Z;
            let up = rot * Vec3::Y;
            let cam = td::Camera::new_perspective(
                td::Viewport::new_at_origo(w, h),
                td::vec3(pos.x, pos.y, pos.z),
                td::vec3(pos.x + fwd.x, pos.y + fwd.y, pos.z + fwd.z),
                td::vec3(up.x, up.y, up.z),
                td::degrees(fov),
                Z_NEAR,
                Z_FAR,
            );
            let view = ViewCamera {
                position: pos,
                yaw: (-fwd.x).atan2(-fwd.z).to_degrees(),
                pitch: fwd.y.clamp(-1.0, 1.0).asin().to_degrees(),
                fov,
            };
            let target = td::RenderTarget::new(t.color.as_color_target(None), t.depth.as_depth_target());
            renderer.render_eye(&target, w, h, &view, cam, world, hide, self.vr.fast, &hands);
            if !t.tried {
                t.tried = true;
                let mut id = 0u32;
                let _ = target.write::<std::io::Error>(|| {
                    id = unsafe {
                        ctx.get_framebuffer_attachment_parameter_i32(
                            gl::FRAMEBUFFER,
                            gl::COLOR_ATTACHMENT0,
                            gl::FRAMEBUFFER_ATTACHMENT_OBJECT_NAME,
                        )
                    } as u32;
                    Ok(())
                });
                t.gl = (id != 0).then_some(id);
            }
            let bounds = [(e.left + x) / (2.0 * x), (y - e.bottom) / (2.0 * y), (e.right + x) / (2.0 * x), (y - e.top) / (2.0 * y)];
            if let Some(id) = t.gl {
                ready.push((i, id, bounds));
            }
        }
        unsafe { ctx.finish() };
        for (i, id, bounds) in ready {
            comp.submit(i, id, bounds);
        }
        comp.handoff();
        let ms = started.elapsed().as_secs_f32() * 1000.0;
        self.vr.draw_ms = if self.vr.draw_ms <= 0.0 { ms } else { self.vr.draw_ms * 0.9 + ms * 0.1 };
    }

}

fn device(ui: &mut egui::Ui, name: &str, on: bool, p: &vr::Pose) {
    ui.label(name);
    if !on {
        ui.label(RichText::new("off").weak());
    } else if p.valid {
        ui.label(RichText::new("✔ tracked").color(Color32::from_rgb(110, 210, 110)));
    } else {
        ui.label(RichText::new("✖ not tracked").color(Color32::from_rgb(230, 120, 90)));
    }
    ui.end_row();
}

impl Editor {
    pub(super) fn vr_window(&mut self, ctx: &egui::Context) {
        if !self.anim.vr_open {
            if self.vr.link.is_some() {
                self.vr.close();
            }
            return;
        }
        if self.playing() {
            return;
        }
        let mut open = true;
        egui::Window::new("⏺ Record from VR")
            .open(&mut open)
            .default_width(360.0)
            .resizable(false)
            .show(ctx, |ui| self.vr_body(ui));
        if !open {
            self.anim.vr_open = false;
            self.vr.close();
        }
        let busy = self.vr.countdown.is_some() || self.vr.link.as_ref().is_some_and(|l| l.is_recording());
        if busy {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if self.vr.link.is_some() {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
    }

    fn vr_body(&mut self, ui: &mut egui::Ui) {
        if self.vr.link.is_none() && !self.vr.tried {
            self.vr.tried = true;
            self.vr.link = Some(vr::Link::connect(self.vr.rate, self.vr.headset));
        }
        let status = self.vr.link.as_ref().map(|l| l.status()).unwrap_or_default();
        ui.horizontal(|ui| {
            if status.connected {
                ui.label(RichText::new("🟢 Connected to SteamVR").strong());
            } else if status.finished || self.vr.link.is_none() {
                ui.label(RichText::new("🔴 Not connected").strong());
            } else {
                ui.label(RichText::new("⏳ Connecting…").strong());
            }
            let label = if status.connected { "Reconnect" } else { "🔌 Connect" };
            if self.vr.countdown.is_none() && !self.vr.link.as_ref().is_some_and(|l| l.is_recording()) && ui.button(label).clicked() {
                drop(self.vr.link.take());
                self.vr.link = Some(vr::Link::connect(self.vr.rate, self.vr.headset));
            }
        });
        let busy_now = self.vr.countdown.is_some() || self.vr.link.as_ref().is_some_and(|l| l.is_recording());
        ui.horizontal(|ui| {
            let was = self.vr.headset;
            ui.add_enabled_ui(!busy_now, |ui| {
                ui.checkbox(&mut self.vr.headset, "👓 Show the level in the headset")
                    .on_hover_text("See the level in VR while you record, standing where the actor stands. Off: SteamVR only lends its tracking.");
            });
            if self.vr.headset != was {
                drop(self.vr.link.take());
                self.vr.eyes = None;
                self.vr.anchor = None;
                self.vr.link = Some(vr::Link::connect(self.vr.rate, self.vr.headset));
            }
            if self.vr.headset && status.compositor.is_some() && ui.button("🎯 Re-center").on_hover_text("Put your current spot and facing at the actor's eyes").clicked() {
                self.vr.anchor = None;
            }
        });
        if self.vr.headset && status.compositor.is_some() {
            ui.horizontal(|ui| {
                ui.label("Headset sharpness");
                ui.add(egui::Slider::new(&mut self.vr.quality, 0.4..=1.2).show_value(false))
                    .on_hover_text("Lower is faster. Turn it down if the headset view stutters.");
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.vr.fast, "Fast headset view").on_hover_text("Skip post effects in the headset so it keeps up with the display");
                let size = self.vr.eyes.as_ref().map_or((0, 0), |e| e.size);
                let budget = 1000.0 / self.vr.fps.max(30.0);
                let ok = self.vr.fps >= 70.0 && self.vr.draw_ms < budget * 0.75;
                let col = if ok { Color32::from_rgb(110, 210, 110) } else { Color32::from_rgb(230, 120, 90) };
                ui.label(RichText::new(format!("{:.0} fps, draw {:.1} of {:.1} ms, {}×{} per eye", self.vr.fps, self.vr.draw_ms, budget, size.0, size.1)).color(col))
                    .on_hover_text("Red means frames are late and SteamVR fills in warped ones (wobbly edges). Lower Headset sharpness.");
            });
        }
        if !status.connected && !status.message.is_empty() {
            ui.label(RichText::new(&status.message).color(Color32::from_rgb(230, 170, 90)));
        }
        if !status.connected {
            ui.label(RichText::new("Start SteamVR on this PC and stream your headset to it (Steam Frame, Link or any SteamVR headset).").weak());
        }
        ui.add_space(4.0);
        let opt = &mut self.vr.opt;
        egui::Grid::new("vr_devices").num_columns(3).spacing([12.0, 4.0]).show(ui, |ui| {
            ui.checkbox(&mut opt.head, "");
            device(ui, "Headset → body + Head bone", opt.head, &status.live.head);
            ui.checkbox(&mut opt.left, "");
            device(ui, "Left controller → Hand.L", opt.left, &status.live.left);
            ui.checkbox(&mut opt.right, "");
            device(ui, "Right controller → Hand.R", opt.right, &status.live.right);
        });
        if status.connected {
            egui::CollapsingHeader::new(format!("Devices SteamVR sees ({})", status.devices.len())).id_salt("vr_all_devices").show(ui, |ui| {
                if status.devices.is_empty() {
                    ui.label(RichText::new("None. Is the headset streaming to this PC?").weak());
                }
                for d in &status.devices {
                    let state = if d.valid { "tracked" } else { "no pose" };
                    ui.label(format!("#{}  {}  ({}) - {}", d.index, d.kind(), d.side(), state));
                }
                if !status.devices.iter().any(|d| d.class == 2 || d.class == 3) {
                    ui.label(RichText::new("No controllers. Turn them on (or pick them up) so SteamVR shows them, then they will track here.").color(Color32::from_rgb(230, 170, 90)));
                }
            });
        }
        ui.separator();

        let target = self.vr.target.or(self.selected);
        let actor = target.and_then(|id| self.world.actors.iter().find(|a| a.id == id));
        let mut add_rig = false;
        match actor {
            Some(a) => {
                ui.label(format!("Records onto: {}", a.name));
                if !vr::has_rig(a, &self.vr.opt) {
                    ui.label(
                        RichText::new(format!("{} gets Head, Visor and hand bones (with a visor and small hand blocks) when the take is saved.", a.name))
                            .weak()
                            .small(),
                    );
                    add_rig = ui.button("🔗 Add them now").on_hover_text("Add the VR bones and parts now, so clips you already recorded show them").clicked();
                }
            }
            None => {
                ui.label(RichText::new("Select the player (or any actor) to record onto.").color(Color32::from_rgb(230, 170, 90)));
            }
        }
        if let (true, Some(id)) = (add_rig, target) {
            self.checkpoint();
            let opt = self.vr.opt;
            if let Some(a) = self.world.actors.iter_mut().find(|a| a.id == id) {
                if let Err(e) = vr::ensure_rig(a, &opt) {
                    self.vr.note = e;
                }
            }
            self.anim.invalidate();
            self.dirty = true;
        }
        let actor = target.and_then(|id| self.world.actors.iter().find(|a| a.id == id));
        let recording = self.vr.link.as_ref().is_some_and(|l| l.is_recording());
        let idle = self.vr.countdown.is_none() && !recording;
        ui.add_enabled_ui(idle, |ui| {
            let opt = &mut self.vr.opt;
            ui.horizontal(|ui| {
                ui.label("Clip name");
                ui.text_edit_singleline(&mut self.vr.name);
            });
            ui.checkbox(&mut opt.position, "Record movement").on_hover_text("Off: only rotations are recorded (head turn, hand twist), the actor stays put");
            ui.horizontal(|ui| {
                ui.checkbox(&mut opt.reduce, "Reduce keys").on_hover_text("Drop keys that a straight line between their neighbours already matches");
                ui.add_enabled(opt.reduce, egui::DragValue::new(&mut opt.tolerance).speed(0.05).range(0.05..=10.0).max_decimals(2).suffix(" cm / °"));
            });
            ui.horizontal(|ui| {
                ui.label("Samples per second");
                for r in [30.0, 60.0, 90.0] {
                    if ui.selectable_label(self.vr.rate == r, format!("{r}")).clicked() {
                        self.vr.rate = r;
                        if let Some(l) = &self.vr.link {
                            l.set_rate(r);
                        }
                    }
                }
            });
        });
        ui.label(RichText::new("Positions are relative to where you stand when recording starts, so the clip plays from the actor's own spot.").weak().small());
        ui.separator();

        if let Some(at) = self.vr.countdown {
            let left = at.saturating_duration_since(Instant::now()).as_secs_f32();
            if left <= 0.0 {
                self.vr.countdown = None;
                if let Some(l) = &self.vr.link {
                    l.start_recording();
                }
                self.vr.anchor = None;
            } else {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}", left.ceil() as i32)).size(40.0).strong().color(Color32::from_rgb(255, 200, 80)));
                    ui.label("Get into your start pose…");
                    if ui.button("Cancel").clicked() {
                        self.vr.countdown = None;
                        self.vr.target = None;
                    }
                });
                return;
            }
        }
        let recording = self.vr.link.as_ref().is_some_and(|l| l.is_recording());
        if recording {
            let (n, secs) = self.vr.link.as_ref().map(|l| l.recorded()).unwrap_or_default();
            ui.horizontal(|ui| {
                let stop = egui::Button::new(RichText::new("⏹ Stop").strong()).fill(Color32::from_rgb(150, 40, 40));
                let clicked = ui.add(stop).clicked();
                ui.label(RichText::new(format!("⏺ Recording  {secs:.1} s  ({n} samples)")).color(Color32::from_rgb(255, 90, 90)));
                if clicked {
                    let samples = self.vr.link.as_ref().map(|l| l.stop_recording()).unwrap_or_default();
                    self.vr_finish(samples);
                }
            });
        } else {
            let any = self.vr.opt.head || self.vr.opt.left || self.vr.opt.right;
            let can = status.connected && actor.is_some() && any;
            let rec = egui::Button::new(RichText::new("⏺ Record").strong()).fill(Color32::from_rgb(120, 30, 30));
            if ui.add_enabled(can, rec).on_hover_text("Counts down 3-2-1, then records until you press Stop").clicked() {
                self.vr.target = target;
                self.vr.countdown = Some(Instant::now() + Duration::from_secs(3));
                self.vr.note.clear();
            }
        }
        if !self.vr.note.is_empty() {
            ui.label(&self.vr.note);
        }
    }

    fn vr_finish(&mut self, samples: Vec<vr::Sample>) {
        let Some(id) = self.vr.target.take() else { return };
        if samples.len() < 2 {
            self.vr.note = "Nothing was recorded.".into();
            return;
        }
        let Some(idx) = self.world.actors.iter().position(|a| a.id == id) else {
            self.vr.note = "The actor is gone, the take was dropped.".into();
            return;
        };
        let opt = self.vr.opt;
        self.checkpoint();
        let a = &mut self.world.actors[idx];
        if !vr::has_rig(a, &opt) {
            if let Err(e) = vr::ensure_rig(a, &opt) {
                self.vr.note = e;
            }
        }
        let base = if self.vr.name.trim().is_empty() { "VR Take" } else { self.vr.name.trim() };
        let name = a.animation.get_or_insert_with(Default::default).unique_name(base);
        let clip = vr::build_clip(a, &name, &samples, &opt);
        let keys: usize = clip.tracks.iter().map(|t| t.keys.len()).sum();
        let length = clip.length;
        let an = a.animation.as_mut().unwrap();
        an.clips.push(clip);
        let ci = an.clips.len() - 1;
        self.selected = Some(id);
        self.anim.follow(id);
        self.anim.clip = ci;
        self.anim.time = 0.0;
        self.anim.open = true;
        self.anim.invalidate();
        self.dirty = true;
        let msg = format!("Saved \"{name}\": {length:.1} s, {keys} keys from {} samples.", samples.len());
        self.vr.note = if self.vr.note.is_empty() { msg } else { format!("{}\n{msg}", self.vr.note) };
    }
}
