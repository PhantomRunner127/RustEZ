
use three_d::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke};

use super::{Editor, GizmoDrag, GizmoMode};
use crate::actor::*;
use crate::camera::ViewCamera;
use three_d::egui::PointerButton as MouseButton;
use crate::math::*;

pub(super) const SELECT: Color32 = Color32::from_rgb(255, 150, 30);
pub(super) const AXIS: [Color32; 3] = [Color32::from_rgb(235, 70, 70), Color32::from_rgb(100, 220, 80), Color32::from_rgb(80, 130, 255)];

pub(super) struct Projector<'a> {
    pub(super) cam: &'a ViewCamera,
    pub(super) rect: Rect,
}

impl Projector<'_> {
    fn aspect(&self) -> f32 {
        self.rect.aspect_ratio().max(0.01)
    }

    pub(super) fn to_screen(&self, p: Vec3) -> Option<Pos2> {
        let ndc = self.cam.world_to_ndc(p, self.aspect())?;
        Some(Pos2::new(
            self.rect.left() + (ndc.x + 1.0) * 0.5 * self.rect.width(),
            self.rect.top() + (1.0 - ndc.y) * 0.5 * self.rect.height(),
        ))
    }

    pub(super) fn ray(&self, pos: Pos2) -> (Vec3, Vec3) {
        let ndc = Vec2::new(
            (pos.x - self.rect.left()) / self.rect.width() * 2.0 - 1.0,
            1.0 - (pos.y - self.rect.top()) / self.rect.height() * 2.0,
        );
        self.cam.ray_from_ndc(ndc, self.aspect())
    }
}

pub(super) fn ring_hit(proj: &Projector, center: Vec3, axis: Vec3, m: Pos2, min_facing: f32) -> Option<Vec3> {
    let axis = axis.normalize_or_zero();
    let (o, d) = proj.ray(m);
    let d = d.normalize_or_zero();
    let denom = d.dot(axis);
    if denom.abs() < min_facing.max(1e-4) {
        return None;
    }
    let t = (center - o).dot(axis) / denom;
    let v = o + d * t - center;
    (t > 0.0 && v.length() > 1e-5).then_some(v)
}

pub(super) fn ring_turn(proj: &Projector, center: Vec3, axis: Vec3, start: Vec3, m: Pos2, prev: f32) -> f32 {
    let axis = axis.normalize_or_zero();
    let Some(now) = ring_hit(proj, center, axis, m, 0.0) else { return prev };
    let raw = start.cross(now).dot(axis).atan2(start.dot(now)).to_degrees();
    prev + (raw - prev + 180.0).rem_euclid(360.0) - 180.0
}

pub(super) fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t).distance(p)
}


impl Editor {
    pub(super) fn viewport(&mut self, ui: &mut egui::Ui, dt: f32) {
        let rect = ui.max_rect();
        self.view_rect = rect;
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let ctx = ui.ctx().clone();

        if self.playing() {
            self.play_frame(ui, &resp, rect, dt);
            hud_and_border(&painter, rect, &mut self.world, self.paused);
            return;
        }

        self.camera_controls(&ctx, &resp, dt);
        self.viewport_drop(&resp, rect, &painter);
        if self.modeling.is_some() {
            self.modeling_viewport(&ctx, &resp, rect, &painter);
            return;
        }
        if self.anim.pose_mode {
            self.pose_viewport(&ctx, &resp, rect, &painter);
            return;
        }
        if let Some(brush) = self.brush {
            let tid = self.selected.filter(|id| self.world.get(*id).is_some_and(|a| a.terrain.is_some()));
            match tid {
                Some(tid) if !ctx.input(|i| i.key_pressed(egui::Key::Escape)) => {
                    self.sculpt_viewport(&ctx, &resp, rect, &painter, tid, brush, dt);
                    return;
                }
                _ => self.brush = None,
            }
        }

        let ui_rects = crate::ui_actor::draw_all(&painter, rect, &self.world, false);
        let ui_under = |m: Pos2| ui_rects.iter().rev().find(|(_, r)| r.contains(m)).map(|(id, _)| *id);

        let cam = self.cam.clone();
        let proj = Projector { cam: &cam, rect };
        let hover = ctx.input(|i| i.pointer.hover_pos());
        let gizmo = self.selected.and_then(|id| self.world.get(id)).and_then(|a| gizmo_handles(&proj, a, self.gizmo));
        let hovered_axis = match (&gizmo, hover, &self.drag) {
            (_, _, Some(d)) => Some(d.axis),
            (Some(g), Some(m), None) if resp.hovered() => {
                (0..3)
                    .map(|i| (i, if g.rings[i].is_empty() { dist_to_segment(m, g.origin, g.ends[i]) } else { dist_to_ring(m, &g.rings[i]) }))
                    .filter(|(_, d)| *d < 9.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(i, _)| i)
            }
            _ => None,
        };

        if resp.drag_started_by(MouseButton::Primary) {
            if let (Some(axis), Some(g), Some(id)) = (hovered_axis, &gizmo, self.selected) {
                let start_mouse = ctx.input(|i| i.pointer.press_origin()).unwrap_or_default();
                let mut v = g.ends[axis] - g.origin;
                let start = self.world.get(id).unwrap().transform;
                let axis_dir = gizmo_axes(self.world.get(id).unwrap(), self.gizmo)[axis];
                if !g.rings[axis].is_empty() {
                    let (_, p) = g.rings[axis].iter().min_by(|a, b| a.0.distance(start_mouse).total_cmp(&b.0.distance(start_mouse))).copied().unwrap();
                    let tangent = axis_dir.cross(p - start.position).normalize_or_zero();
                    if let (Some(a), Some(b)) = (proj.to_screen(p), proj.to_screen(p + tangent * g.length * 0.2)) {
                        v = b - a;
                    }
                }
                let px = v.length().max(1.0);
                let ring = (self.gizmo == GizmoMode::Rotate)
                    .then(|| ring_hit(&proj, start.position, axis_dir, start_mouse, 0.25))
                    .flatten()
                    .map(|h| (h, 0.0));
                let group = self.selection().into_iter().skip(1).filter_map(|o| self.world.get(o).map(|a| (o, a.transform))).collect();
                self.checkpoint();
                self.drag = Some(GizmoDrag {
                    axis,
                    start_mouse,
                    start,
                    group,
                    dir2d: v / px,
                    px_per_unit: px / g.length,
                    length: g.length,
                    axis_dir,
                    ring,
                });
            } else if hovered_axis.is_none() {
                let start = ctx.input(|i| i.pointer.press_origin()).unwrap_or_default();
                if let Some(id) = ui_under(start) {
                    if !self.selection().contains(&id) {
                        self.select_many(vec![id]);
                    }
                    if let Some(off) = self.world.get(id).and_then(|a| a.ui.as_ref()).map(|u| u.offset) {
                        self.checkpoint();
                        self.ui_drag = Some((id, off, start));
                    }
                }
            }
        }
        if let Some((id, start_offset, start_mouse)) = self.ui_drag {
            if resp.dragged_by(MouseButton::Primary) {
                let m = ctx.input(|i| i.pointer.hover_pos()).unwrap_or(start_mouse);
                let scale = crate::ui_actor::screen_scale(rect);
                let mut off = start_offset + Vec2::new(m.x - start_mouse.x, m.y - start_mouse.y) / scale;
                if self.snap.active(&ctx) {
                    off = (off / 10.0).round() * 10.0;
                }
                if let Some(u) = self.world.get_mut(id).and_then(|a| a.ui.as_mut()) {
                    u.offset = off;
                    self.dirty = true;
                }
            } else {
                self.ui_drag = None;
            }
        }
        if let (Some(d), Some(id)) = (self.drag.clone(), self.selected) {
            if resp.dragged_by(MouseButton::Primary) {
                let m = ctx.input(|i| i.pointer.hover_pos()).unwrap_or(d.start_mouse);
                let shift = ctx.input(|i| i.modifiers.shift);
                let pixels = (m - d.start_mouse).dot(d.dir2d);
                let units = pixels / d.px_per_unit;
                let snap = self.snap.active(&ctx).then_some(self.snap);
                let mode = self.gizmo;
                let deg = match d.ring {
                    Some((h, prev)) => {
                        let turn = ring_turn(&proj, d.start.position, d.axis_dir, h, m, prev);
                        if let Some(r) = self.drag.as_mut().and_then(|x| x.ring.as_mut()) {
                            r.1 = turn;
                        }
                        turn
                    }
                    None => pixels * 0.5,
                };
                if mode == GizmoMode::Pivot {
                    let edges = self.snap.edges != ctx.input(|i| i.modifiers.ctrl);
                    if let Some(a) = self.world.get_mut(id) {
                        let mut axis = Vec3::ZERO;
                        axis[d.axis] = 1.0;
                        let target = d.start.position + axis * units;
                        let mut t = d.start;
                        let snapped = if edges {
                            nearest_spot(&proj, a, &t, m)
                        } else {
                            None
                        };
                        t.set_pivot(snapped.unwrap_or_else(|| t.local_point(target)));
                        a.transform = t;
                    }
                }
                let mut now = None;
                if let Some(a) = self.world.get_mut(id).filter(|_| mode != GizmoMode::Pivot) {
                    apply_drag(&mut a.transform, &d, mode, units, deg, snap, shift);
                    now = Some(a.transform);
                }
                if let Some(now) = now {
                    for (other, start) in &d.group {
                        if let Some(a) = self.world.get_mut(*other) {
                            a.transform = follow(&d.start, &now, start);
                        }
                    }
                }
            } else {
                self.drag = None;
            }
        }

        let mut clicked_spot = false;
        if self.gizmo == GizmoMode::Pivot && self.snap.edges && resp.clicked_by(MouseButton::Primary) && hovered_axis.is_none() {
            if let (Some(m), Some(id)) = (hover, self.selected) {
                let spot = self.world.get(id).and_then(|a| nearest_spot(&proj, a, &a.transform, m));
                if let Some(spot) = spot {
                    self.checkpoint();
                    if let Some(a) = self.world.get_mut(id) {
                        a.transform.set_pivot(spot);
                    }
                    clicked_spot = true;
                }
            }
        }
        if resp.clicked_by(MouseButton::Primary) && hovered_axis.is_none() && !clicked_spot {
            if let Some(m) = hover {
                let (o, dir) = proj.ray(m);
                let hit = ui_under(m).or_else(|| {
                    self.world
                        .actors
                        .iter()
                        .filter_map(|a| ray_hit(a, o, dir).map(|t| (a.id, t)))
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(id, _)| id)
                });
                if ctx.input(|i| i.modifiers.shift) {
                    if let Some(id) = hit {
                        self.toggle_select(id);
                    }
                } else {
                    self.select_many(hit.into_iter().collect());
                }
            }
        }

        let flying = resp.dragged_by(MouseButton::Secondary);
        if !flying && !ctx.egui_wants_keyboard_input() && !ctx.input(|i| i.modifiers.command) {
            let (w, e, r, f) = ctx.input(|i| {
                (i.key_pressed(egui::Key::W), i.key_pressed(egui::Key::E), i.key_pressed(egui::Key::R), i.key_pressed(egui::Key::F))
            });
            if w {
                self.gizmo = GizmoMode::Move;
            }
            if e {
                self.gizmo = GizmoMode::Rotate;
            }
            if r {
                self.gizmo = GizmoMode::Scale;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::T)) {
                self.gizmo = GizmoMode::Pivot;
            }
            if f {
                self.focus_selected();
            }
        }

        let selection = self.selection();
        for (id, r) in &ui_rects {
            if selection.contains(id) {
                painter.rect_stroke(r.expand(3.0), 2.0, Stroke::new(2.0f32, SELECT), egui::StrokeKind::Outside);
            }
        }
        for a in &self.world.actors {
            if a.mesh.is_none() && a.ui.is_none() {
                if let Some(p) = proj.to_screen(a.transform.position) {
                    let sel = selection.contains(&a.id);
                    painter.circle_filled(p, 13.0, Color32::from_black_alpha(150));
                    if sel {
                        painter.circle_stroke(p, 14.0, Stroke::new(2.0f32, SELECT));
                    }
                    painter.text(p, Align2::CENTER_CENTER, super::panels::actor_icon(a), FontId::proportional(16.0), Color32::WHITE);
                }
            }
        }
        for id in &selection {
            if let Some(a) = self.world.get(*id) {
                draw_selection(&painter, &proj, a);
                super::animation::draw_bones(&painter, &proj, a, &[], false);
            }
        }
        if self.gizmo == GizmoMode::Pivot && self.snap.edges {
            if let Some(a) = self.selected.and_then(|id| self.world.get(id)) {
                let near = hover.and_then(|m| nearest_spot(&proj, a, &a.transform, m));
                for p in pivot_spots(a) {
                    if let Some(s) = proj.to_screen(a.transform.point(p)) {
                        if Some(p) == near {
                            painter.circle_filled(s, 6.0, Color32::from_rgb(255, 240, 80));
                        } else {
                            painter.circle_filled(s, 3.5, Color32::from_rgb(255, 150, 40));
                            painter.circle_stroke(s, 3.5, Stroke::new(1.0f32, Color32::BLACK));
                        }
                    }
                }
            }
        }
        if let Some(g) = &gizmo {
            draw_gizmo(&painter, g, self.gizmo, hovered_axis);
        }

        let info = format!(
            "Perspective · Lit    camera speed {:.0}    RMB+WASD fly · LMB select · W/E/R/T gizmo · F focus · F1 help",
            self.cam_speed
        );
        painter.text(rect.left_top() + egui::vec2(10.0, 8.0), Align2::LEFT_TOP, info, FontId::proportional(13.0), Color32::from_white_alpha(170));
        if self.world.actors.is_empty() {
            painter.text(rect.center(), Align2::CENTER_CENTER, "Empty level — add actors from the Place Actors panel", FontId::proportional(18.0), Color32::from_white_alpha(200));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn sculpt_viewport(&mut self, ctx: &egui::Context, resp: &egui::Response, rect: Rect, painter: &egui::Painter, tid: crate::actor::ActorId, brush: crate::terrain::Brush, dt: f32) {
        let cam = self.cam.clone();
        let proj = Projector { cam: &cam, rect };
        painter.text(rect.center_top() + egui::vec2(0.0, 14.0), Align2::CENTER_TOP, format!("Sculpting: {} (Esc to stop)", brush.name()), FontId::proportional(14.0), Color32::from_rgb(255, 200, 90));
        let Some(m) = ctx.input(|i| i.pointer.hover_pos()).filter(|m| rect.contains(*m)) else { return };
        let (o, d) = proj.ray(m);
        let Some(a) = self.world.get(tid) else { return };
        let Some((t, _)) = crate::actor::ray_hit_normal(a, o, d) else { return };
        let hit = o + d * t;
        let tr = a.transform;
        let size = self.brush_size.max(0.1);
        let ring: Vec<Pos2> = (0..=40)
            .filter_map(|i| {
                let ang = i as f32 / 40.0 * std::f32::consts::TAU;
                let p = hit + Vec3::new(ang.cos(), 0.0, ang.sin()) * size;
                let y = crate::terrain::ground(a, p).map_or(hit.y, |g| g.0);
                proj.to_screen(Vec3::new(p.x, y + 0.05, p.z))
            })
            .collect();
        painter.add(egui::Shape::line(ring, Stroke::new(2.0f32, Color32::from_rgb(255, 200, 90))));
        if let Some(c) = proj.to_screen(hit) {
            painter.circle_filled(c, 3.0, Color32::from_rgb(255, 200, 90));
        }
        if resp.drag_started_by(egui::PointerButton::Primary) || resp.clicked_by(egui::PointerButton::Primary) {
            self.checkpoint();
        }
        let held = ctx.input(|i| i.pointer.primary_down()) && (resp.dragged_by(egui::PointerButton::Primary) || resp.is_pointer_button_down_on());
        if !held {
            return;
        }
        let l = tr.matrix().inverse().transform_point3(hit);
        let (sx, sy, sz) = (tr.scale.x.abs().max(1e-3), tr.scale.y.abs().max(1e-3), tr.scale.z.abs().max(1e-3));
        let k = self.brush_strength * dt.clamp(0.0, 0.1);
        let amount = match brush {
            crate::terrain::Brush::Raise | crate::terrain::Brush::Lower => k * 6.0 / sy,
            _ => k * 6.0,
        };
        if let Some(t) = self.world.get_mut(tid).and_then(|a| a.terrain.as_mut()) {
            t.brush(l.x, l.z, size / sx, size / sz, amount, brush);
            self.dirty = true;
        }
        ctx.request_repaint();
    }

    fn camera_controls(&mut self, ctx: &egui::Context, resp: &egui::Response, dt: f32) {
        let (delta, scroll) = ctx.input(|i| (i.pointer.delta(), i.smooth_scroll_delta.y));
        if resp.dragged_by(MouseButton::Secondary) {
            self.cam.yaw -= delta.x * 0.2;
            self.cam.pitch = (self.cam.pitch - delta.y * 0.2).clamp(-89.0, 89.0);
            use egui::Key;
            let k = |key| ctx.input(|i| i.key_down(key));
            let fwd = self.cam.forward();
            let right = self.cam.right();
            let mut mv = Vec3::ZERO;
            if k(Key::W) { mv += fwd; }
            if k(Key::S) { mv -= fwd; }
            if k(Key::D) { mv += right; }
            if k(Key::A) { mv -= right; }
            if k(Key::E) { mv += Vec3::Y; }
            if k(Key::Q) { mv -= Vec3::Y; }
            let boost = if ctx.input(|i| i.modifiers.shift) { 3.0 } else { 1.0 };
            self.cam.position += mv.normalize_or_zero() * self.cam_speed * boost * dt;
            if scroll != 0.0 {
                self.cam_speed = (self.cam_speed * 1.1f32.powf(scroll / 40.0)).clamp(1.0, 200.0);
            }
            ctx.request_repaint();
        } else if resp.dragged_by(MouseButton::Middle) {
            let s = 0.01 * self.cam_speed.sqrt() * 3.0;
            let up = self.cam.right().cross(self.cam.forward());
            self.cam.position += -self.cam.right() * delta.x * s + up * delta.y * s;
        } else if resp.hovered() && scroll != 0.0 {
            self.cam.position += self.cam.forward() * scroll * 0.02 * self.cam_speed.sqrt();
        }
    }

    fn play_frame(&mut self, ui: &mut egui::Ui, resp: &egui::Response, rect: Rect, dt: f32) {
        let ctx = ui.ctx().clone();
        let keyboard = !ctx.egui_wants_keyboard_input();
        let mouse = resp.hovered() || resp.dragged();
        ctx.input(|i| self.input.update(i, keyboard, mouse, Vec2::new(rect.left(), rect.top())));
        let mut dt = dt;
        if let Some(next) = self.world.take_level_request() {
            self.switch_play_level(&next);
            dt = 0.0;
        }
        if !self.paused {
            if let Some(game) = &mut self.game {
                game.tick(&mut self.world, &self.input, dt);
            }
        }
        if self.world.restart_requested {
            self.restart();
        }
        ctx.request_repaint();
    }
}

fn hud_and_border(p: &egui::Painter, rect: Rect, world: &mut crate::world::World, paused: bool) {
    let hits = crate::hud::draw(p, rect, world);
    crate::ui_actor::record_hits(world, rect, hits);
    p.rect_stroke(rect.shrink(1.0), 0.0, Stroke::new(3.0f32, Color32::from_rgb(60, 200, 90)), egui::StrokeKind::Inside);
    let text = if paused { "PAUSED — press Resume" } else { "PLAYING — Esc to stop" };
    p.text(rect.center_bottom() - egui::vec2(0.0, 10.0), Align2::CENTER_BOTTOM, text, FontId::proportional(14.0), Color32::from_white_alpha(190));
}

pub(super) struct Gizmo {
    pub(super) origin: Pos2,
    pub(super) ends: [Pos2; 3],
    pub(super) length: f32,
    pub(super) rings: [Vec<(Pos2, Vec3)>; 3],
    pub(super) near: [Vec<bool>; 3],
}

fn gizmo_axes(a: &Actor, mode: GizmoMode) -> [Vec3; 3] {
    match mode {
        GizmoMode::Scale | GizmoMode::Rotate => [a.transform.right(), a.transform.up(), -a.transform.forward()],
        _ => [Vec3::X, Vec3::Y, Vec3::Z],
    }
}

fn gizmo_handles(proj: &Projector, a: &Actor, mode: GizmoMode) -> Option<Gizmo> {
    if a.ui.is_some() {
        return None;
    }
    gizmo_at(proj, a.transform.position, gizmo_axes(a, mode), mode, 1.0)
}

pub(super) fn gizmo_at(proj: &Projector, p: Vec3, axes: [Vec3; 3], mode: GizmoMode, size: f32) -> Option<Gizmo> {
    let length = (p - proj.cam.position).length() * 0.16 * size;
    let origin = proj.to_screen(p)?;
    let ends = [proj.to_screen(p + axes[0] * length)?, proj.to_screen(p + axes[1] * length)?, proj.to_screen(p + axes[2] * length)?];
    let mut rings: [Vec<(Pos2, Vec3)>; 3] = Default::default();
    let mut near: [Vec<bool>; 3] = Default::default();
    if mode == GizmoMode::Rotate {
        let to_cam = (proj.cam.position - p).normalize_or_zero();
        for k in 0..3 {
            let (u, v) = (axes[(k + 1) % 3], axes[(k + 2) % 3]);
            for s in 0..=64 {
                let ang = s as f32 / 64.0 * std::f32::consts::TAU;
                let off = (u * ang.cos() + v * ang.sin()) * length;
                if let Some(sp) = proj.to_screen(p + off) {
                    rings[k].push((sp, p + off));
                    near[k].push(off.dot(to_cam) >= -0.05 * length);
                }
            }
        }
    }
    Some(Gizmo { origin, ends, length, rings, near })
}

pub(super) fn dist_to_ring(m: Pos2, ring: &[(Pos2, Vec3)]) -> f32 {
    ring.windows(2).map(|w| dist_to_segment(m, w[0].0, w[1].0)).fold(f32::MAX, f32::min)
}

pub(super) fn euler_near(q: glam::Quat, near: Vec3) -> Vec3 {
    let (y, x, z) = q.to_euler(glam::EulerRot::YXZ);
    let a = Vec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees());
    let b = Vec3::new(180.0 - a.x, a.y + 180.0, a.z + 180.0);
    let wrap = |v: Vec3| {
        let f = |c: f32, n: f32| c + ((n - c) / 360.0).round() * 360.0;
        Vec3::new(f(v.x, near.x), f(v.y, near.y), f(v.z, near.z))
    };
    let (a, b) = (wrap(a), wrap(b));
    if (a - near).length_squared() <= (b - near).length_squared() { a } else { b }
}

pub(super) fn draw_gizmo(p: &egui::Painter, g: &Gizmo, mode: GizmoMode, hovered: Option<usize>) {
    for i in 0..3 {
        let color = if hovered == Some(i) { Color32::from_rgb(255, 240, 80) } else { AXIS[i] };
        if mode == GizmoMode::Rotate {
            for (w, n) in g.rings[i].windows(2).zip(g.near[i].iter()) {
                let stroke = if *n { Stroke::new(3.0f32, color) } else { Stroke::new(1.5f32, color.gamma_multiply(0.35)) };
                p.line_segment([w[0].0, w[1].0], stroke);
            }
            continue;
        }
        p.line_segment([g.origin, g.ends[i]], Stroke::new(3.0f32, color));
        match mode {
            GizmoMode::Move | GizmoMode::Pivot => {
                let dir = (g.ends[i] - g.origin).normalized();
                let side = egui::vec2(-dir.y, dir.x);
                let tip = g.ends[i] + dir * 12.0;
                p.add(egui::Shape::convex_polygon(
                    vec![tip, g.ends[i] + side * 6.0, g.ends[i] - side * 6.0],
                    color,
                    Stroke::NONE,
                ));
            }
            GizmoMode::Rotate => {}
            GizmoMode::Scale => {
                p.rect_filled(Rect::from_center_size(g.ends[i], egui::vec2(11.0, 11.0)), 1.0, color);
            }
        }
    }
    if mode == GizmoMode::Pivot {
        p.circle_filled(g.origin, 6.0, Color32::from_rgb(255, 150, 40));
        p.circle_stroke(g.origin, 9.0, Stroke::new(2.0f32, Color32::WHITE));
    } else {
        p.circle_filled(g.origin, 4.0, Color32::WHITE);
    }
}

const SNAP_PX: f32 = 14.0;

fn pivot_spots(a: &Actor) -> Vec<Vec3> {
    let (c, h) = a.local_bounds();
    let mut out = Vec::new();
    for x in [-1.0, 0.0, 1.0] {
        for y in [-1.0, 0.0, 1.0] {
            for z in [-1.0, 0.0, 1.0] {
                out.push(c + h * Vec3::new(x, y, z));
            }
        }
    }
    if let Some(model) = a.mesh.as_ref().and_then(|m| m.model.as_ref()) {
        for (fi, f) in model.faces.iter().enumerate() {
            let n = f.v.len();
            for k in 0..n {
                let (p, q) = (model.points[f.v[k] as usize], model.points[f.v[(k + 1) % n] as usize]);
                out.push(p);
                out.push((p + q) * 0.5);
            }
            out.push(model.face_center(fi));
        }
    }
    out.dedup_by(|a, b| a.distance_squared(*b) < 1e-8);
    out
}

fn nearest_spot(proj: &Projector, a: &Actor, t: &Transform, mouse: Pos2) -> Option<Vec3> {
    pivot_spots(a)
        .into_iter()
        .filter_map(|p| proj.to_screen(t.point(p)).map(|s| (p, s.distance(mouse))))
        .filter(|(_, d)| *d < SNAP_PX)
        .min_by(|x, y| x.1.total_cmp(&y.1))
        .map(|(p, _)| p)
}

fn apply_drag(t: &mut Transform, d: &GizmoDrag, mode: GizmoMode, units: f32, deg: f32, snap: Option<super::Snap>, shift: bool) {
    let i = d.axis;
    match mode {
        GizmoMode::Move => {
            let mut v = d.start.position[i] + units;
            if let Some(s) = snap {
                v = super::Snap::round(v, s.grid);
            }
            *t = d.start;
            t.position[i] = v;
        }
        GizmoMode::Rotate => {
            let _ = i;
            let mut deg = deg;
            if let Some(s) = snap {
                deg = super::Snap::round(deg, s.angle);
            }
            *t = d.start;
            let q = glam::Quat::from_axis_angle(d.axis_dir.normalize_or(Vec3::Y), deg.to_radians()) * d.start.quat();
            t.rotation = euler_near(q, d.start.rotation);
        }
        GizmoMode::Scale => {
            let factor = 1.0 + units / d.length.max(0.01);
            *t = d.start;
            let axes: Vec<usize> = if shift { vec![0, 1, 2] } else { vec![i] };
            for k in axes {
                let mut v = d.start.scale[k] * factor;
                if let Some(s) = snap {
                    v = super::Snap::round(v, s.scale);
                }
                t.scale[k] = v.max(0.05);
            }
        }
        GizmoMode::Pivot => {}
    }
}

fn draw_selection(p: &egui::Painter, proj: &Projector, a: &Actor) {
    let Some(_) = &a.mesh else {
        if let Some(l) = &a.light {
            if l.kind == LightKind::Sun {
                let from = a.transform.position;
                if let (Some(s), Some(e)) = (proj.to_screen(from), proj.to_screen(from + a.transform.forward() * 3.0)) {
                    p.line_segment([s, e], Stroke::new(2.0f32, Color32::from_rgb(255, 230, 120)));
                    p.circle_filled(e, 4.0, Color32::from_rgb(255, 230, 120));
                }
            }
        }
        return;
    };
    let (center, he) = a.local_bounds();
    let m = a.transform.matrix();
    let mut corners = [Pos2::ZERO; 8];
    for (k, c) in corners.iter_mut().enumerate() {
        let local = center + Vec3::new(
            if k & 1 == 0 { -he.x } else { he.x },
            if k & 2 == 0 { -he.y } else { he.y },
            if k & 4 == 0 { -he.z } else { he.z },
        );
        match proj.to_screen(m.transform_point3(local)) {
            Some(s) => *c = s,
            None => return,
        }
    }
    let edges = [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)];
    for (x, y) in edges {
        p.line_segment([corners[x], corners[y]], Stroke::new(1.5f32, SELECT));
    }
}

fn follow(from: &Transform, to: &Transform, other: &Transform) -> Transform {
    let mut t = *other;
    let turn = rotation_quat(to.rotation) * rotation_quat(from.rotation).inverse();
    t.position = to.position + turn * (other.position - from.position);
    if (to.rotation - from.rotation).length_squared() > 1e-8 {
        let (y, x, z) = (turn * rotation_quat(other.rotation)).to_euler(EulerRot::YXZ);
        t.rotation = Vec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees());
    }
    for k in 0..3 {
        if from.scale[k].abs() > 1e-6 {
            t.scale[k] = (other.scale[k] * to.scale[k] / from.scale[k]).max(0.05);
        }
    }
    t
}

#[cfg(test)]
mod group_tests {
    use super::*;

    fn at(x: f32, y: f32, z: f32) -> Transform {
        Transform { position: Vec3::new(x, y, z), ..Default::default() }
    }

    #[test]
    fn others_follow_the_active_actor() {
        let from = at(0.0, 0.0, 0.0);
        let other = at(2.0, 0.0, 0.0);
        let t = follow(&from, &at(1.0, 0.0, 3.0), &other);
        assert!((t.position - Vec3::new(3.0, 0.0, 3.0)).length() < 1e-4);
        let mut turned = from;
        turned.rotation.y = 90.0;
        let t = follow(&from, &turned, &other);
        assert!((t.position - Vec3::new(0.0, 0.0, -2.0)).length() < 1e-3, "{:?}", t.position);
        assert!((t.rotation.y - 90.0).abs() < 1e-3);
        let mut big = from;
        big.scale = Vec3::splat(2.0);
        assert_eq!(follow(&from, &big, &other).scale, Vec3::splat(2.0));
    }
}

#[cfg(test)]
mod rotate_tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-3
    }

    #[test]
    fn turning_the_red_ring_of_a_turned_actor_tilts_it_on_its_own_axis() {
        let t = Transform { rotation: Vec3::new(0.0, 90.0, 0.0), ..Default::default() };
        let red = t.right();
        let q = glam::Quat::from_axis_angle(red, 30f32.to_radians()) * t.quat();
        assert!(close(euler_near(q, t.rotation), Vec3::new(30.0, 90.0, 0.0)), "{:?}", euler_near(q, t.rotation));
    }

    #[test]
    fn numbers_stay_smooth_past_180() {
        let near = Vec3::new(0.0, 170.0, 0.0);
        let q = rotation_quat(Vec3::new(0.0, 200.0, 0.0));
        assert!(close(euler_near(q, near), Vec3::new(0.0, 200.0, 0.0)), "{:?}", euler_near(q, near));
        let near = Vec3::new(10.0, 0.0, 0.0);
        let q = rotation_quat(Vec3::new(-15.0, 0.0, 0.0));
        assert!(close(euler_near(q, near), Vec3::new(-15.0, 0.0, 0.0)));
    }
}
