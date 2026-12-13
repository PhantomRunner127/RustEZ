
use serde::{Deserialize, Serialize};
use three_d::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke};

use crate::actor::Actor;
use crate::math::{Color, Vec2};
use crate::world::World;

pub const REFERENCE_HEIGHT: f32 = 1080.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiKind {
    #[default]
    Text,
    Image,
    Panel,
}

impl UiKind {
    pub fn name(self) -> &'static str {
        match self {
            UiKind::Text => "Text",
            UiKind::Image => "Image",
            UiKind::Panel => "Panel",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    #[default]
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Anchor {
    pub const ALL: [Anchor; 9] = [
        Anchor::TopLeft,
        Anchor::Top,
        Anchor::TopRight,
        Anchor::Left,
        Anchor::Center,
        Anchor::Right,
        Anchor::BottomLeft,
        Anchor::Bottom,
        Anchor::BottomRight,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Anchor::TopLeft => "Top Left",
            Anchor::Top => "Top",
            Anchor::TopRight => "Top Right",
            Anchor::Left => "Left",
            Anchor::Center => "Center",
            Anchor::Right => "Right",
            Anchor::BottomLeft => "Bottom Left",
            Anchor::Bottom => "Bottom",
            Anchor::BottomRight => "Bottom Right",
        }
    }

    pub fn fraction(self) -> Vec2 {
        let i = Anchor::ALL.iter().position(|a| *a == self).unwrap_or(4);
        Vec2::new((i % 3) as f32 * 0.5, (i / 3) as f32 * 0.5)
    }

    fn align(self) -> Align2 {
        let f = self.fraction();
        let h = [egui::Align::Min, egui::Align::Center, egui::Align::Max][(f.x * 2.0) as usize];
        let v = [egui::Align::Min, egui::Align::Center, egui::Align::Max][(f.y * 2.0) as usize];
        Align2([h, v])
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiComponent {
    pub kind: UiKind,
    pub anchor: Anchor,
    pub offset: Vec2,
    pub size: Vec2,
    pub text: String,
    pub font_size: f32,
    pub color: Color,
    pub opacity: f32,
    pub shadow: bool,
    pub image: Option<String>,
    pub tile_x: bool,
    pub tile_y: bool,
    pub flip_x: bool,
    pub flip_y: bool,
    pub angle: f32,
    pub lock_aspect: bool,
    pub blur: f32,
    pub velocity: Vec2,
    pub corner_radius: f32,
    pub layer: i32,
    pub blend: crate::ui_blend::BlendMode,
    pub show_in_editor: bool,
}

impl Default for UiComponent {
    fn default() -> Self {
        Self {
            kind: UiKind::Text,
            anchor: Anchor::Center,
            offset: Vec2::ZERO,
            size: Vec2::new(300.0, 120.0),
            text: "Text".into(),
            font_size: 40.0,
            color: Color::WHITE,
            opacity: 1.0,
            shadow: true,
            image: None,
            tile_x: false,
            tile_y: false,
            flip_x: false,
            flip_y: false,
            angle: 0.0,
            lock_aspect: false,
            blur: 0.0,
            velocity: Vec2::ZERO,
            corner_radius: 0.0,
            layer: 0,
            blend: Default::default(),
            show_in_editor: true,
        }
    }
}

impl UiComponent {
    pub fn text(text: &str) -> Self {
        UiComponent { kind: UiKind::Text, text: text.into(), ..Default::default() }
    }
    pub fn image() -> Self {
        UiComponent { kind: UiKind::Image, size: Vec2::new(200.0, 200.0), text: String::new(), ..Default::default() }
    }
    pub fn panel() -> Self {
        UiComponent {
            kind: UiKind::Panel,
            size: Vec2::new(400.0, 200.0),
            text: String::new(),
            color: Color::rgb(0.05, 0.06, 0.08),
            opacity: 0.7,
            corner_radius: 12.0,
            layer: -1,
            ..Default::default()
        }
    }

    fn pin(&self, screen: Rect, scale: f32) -> Pos2 {
        let f = self.anchor.fraction();
        let p = screen.min + egui::vec2(screen.width() * f.x, screen.height() * f.y);
        p + egui::vec2(self.offset.x, self.offset.y) * scale
    }

    fn color_f32(&self) -> [f32; 4] {
        let a = self.opacity.clamp(0.0, 1.0);
        let c = |v: f32| v.clamp(0.0, 1.0) * a;
        [c(self.color.r), c(self.color.g), c(self.color.b), a]
    }

    fn color32(&self) -> Color32 {
        let [r, g, b] = self.color.to_u8();
        Color32::from_rgba_unmultiplied(r, g, b, (self.opacity.clamp(0.0, 1.0) * 255.0) as u8)
    }

    pub fn rect(&self, screen: Rect) -> Rect {
        let scale = screen_scale(screen);
        let size = match self.kind {
            UiKind::Text => {
                let lines = self.text.lines().count().max(1) as f32;
                let longest = self.text.lines().map(|l| l.chars().count()).max().unwrap_or(0) as f32;
                egui::vec2(longest.max(1.0) * self.font_size * 0.5, lines * self.font_size * 1.2) * scale
            }
            _ => egui::vec2(self.size.x.abs(), self.size.y.abs()) * scale,
        };
        self.anchor.align().anchor_size(self.pin(screen, scale), size)
    }
}

impl UiComponent {
    pub fn image_uv(&self, size: egui::Vec2, image: Vec2, scale: f32, time: f32) -> Rect {
        let aspect = (image.x / image.y.max(1.0)).max(1e-3);
        let tile = match (self.tile_x, self.tile_y) {
            (false, false) => egui::vec2(size.x, size.y),
            (true, false) => egui::vec2(size.y * aspect, size.y),
            (false, true) => egui::vec2(size.x, size.x / aspect),
            (true, true) => egui::vec2(image.x, image.y) * scale,
        };
        let tile = tile.max(egui::vec2(1e-3, 1e-3));
        let repeats = egui::vec2(size.x / tile.x, size.y / tile.y);
        let shift = egui::vec2(self.velocity.x, self.velocity.y) * scale * time;
        let start = egui::vec2(-shift.x / tile.x, -shift.y / tile.y);
        let start = egui::vec2(start.x.rem_euclid(1.0), start.y.rem_euclid(1.0));
        let mut uv = Rect::from_min_size(Pos2::new(start.x, start.y), repeats);
        if self.flip_x {
            std::mem::swap(&mut uv.min.x, &mut uv.max.x);
        }
        if self.flip_y {
            std::mem::swap(&mut uv.min.y, &mut uv.max.y);
        }
        uv
    }
}

pub fn screen_scale(screen: Rect) -> f32 {
    (screen.height() / REFERENCE_HEIGHT).max(0.05)
}

pub fn visible(world: &World, playing: bool) -> Vec<&Actor> {
    let mut v: Vec<&Actor> = world
        .actors
        .iter()
        .filter(|a| a.ui.as_ref().is_some_and(|u| if playing { !a.hidden_in_game } else { u.show_in_editor }))
        .filter(|a| !a.rt.pending_destroy)
        .collect();
    v.sort_by_key(|a| a.ui.as_ref().map_or(0, |u| u.layer));
    v
}

pub fn order(world: &World) -> Vec<crate::actor::ActorId> {
    let mut v: Vec<&Actor> = world.actors.iter().filter(|a| a.ui.is_some() && !a.rt.pending_destroy).collect();
    v.sort_by_key(|a| a.ui.as_ref().map_or(0, |u| u.layer));
    v.into_iter().map(|a| a.id).collect()
}

pub fn move_to(world: &mut World, id: crate::actor::ActorId, to: usize) {
    let mut ids = order(world);
    let Some(from) = ids.iter().position(|&i| i == id) else { return };
    ids.remove(from);
    ids.insert(to.min(ids.len()), id);
    for (layer, i) in ids.into_iter().enumerate() {
        if let Some(u) = world.get_mut(i).and_then(|a| a.ui.as_mut()) {
            u.layer = layer as i32;
        }
    }
}

pub fn place(world: &World, id: crate::actor::ActorId) -> Option<usize> {
    order(world).iter().position(|&i| i == id)
}

pub fn draw(p: &egui::Painter, screen: Rect, ui: &UiComponent, time: f32) -> Rect {
    use crate::ui_blend::Quad;
    let scale = screen_scale(screen);
    let color = ui.color32();
    let radius = ui.corner_radius.max(0.0) * scale;
    let angle = ui.angle.to_radians();
    let rect = match ui.kind {
        UiKind::Text => {
            let font = FontId::proportional((ui.font_size * scale).max(1.0));
            let galley = p.layout_no_wrap(ui.text.clone(), font, color);
            let rect = ui.anchor.align().anchor_size(ui.pin(screen, scale), galley.size());
            let text = |pos: Pos2, c: Color32| {
                let shape = egui::epaint::TextShape::new(pos, galley.clone(), c).with_override_text_color(c);
                p.add(shape.with_angle_and_anchor(angle, Align2::CENTER_CENTER));
            };
            if ui.shadow {
                let shadow = Color32::from_black_alpha((180.0 * ui.opacity.clamp(0.0, 1.0)) as u8);
                let offset = egui::vec2(1.0, 1.0) * (ui.font_size * scale / 20.0).clamp(1.0, 4.0);
                text(rect.min + offset, shadow);
            }
            text(rect.min, color);
            rect
        }
        UiKind::Panel => {
            let rect = ui.rect(screen);
            crate::ui_blend::paint(p, rect, Quad { texture: None, uv: Rect::ZERO, color: ui.color_f32(), radius, angle }, ui.blend);
            rect
        }
        UiKind::Image => {
            let rect = ui.rect(screen);
            let repeat = ui.tile_x || ui.tile_y || ui.velocity != Vec2::ZERO;
            let path = ui.image.as_deref().filter(|i| !i.trim().is_empty());
            let tex = path.and_then(|i| {
                let [w, h] = crate::hud::image_size(i)?;
                if ui.blur > 0.0 {
                    let sigma = ui.blur * w as f32 / ui.size.x.abs().max(1.0);
                    let b = crate::hud::blurred_texture(p.ctx(), i, repeat, sigma)?;
                    let grow = egui::vec2(b.pad.x * rect.width(), b.pad.y * rect.height());
                    Some((b.texture.clone(), [w, h], rect.expand2(grow)))
                } else {
                    Some((crate::hud::image_texture_with(p.ctx(), i, repeat)?, [w, h], rect))
                }
            });
            match tex {
                Some((tex, [w, h], rect)) => {
                    let uv = ui.image_uv(rect.size(), Vec2::new(w as f32, h as f32), scale, time);
                    crate::ui_blend::paint(p, rect, Quad { texture: Some(tex.id()), uv, color: ui.color_f32(), radius: 0.0, angle }, ui.blend);
                }
                None => {
                    let fill = egui::epaint::RectShape::new(
                        rect,
                        radius,
                        Color32::from_rgba_unmultiplied(120, 120, 130, 120),
                        Stroke::new(1.0f32, Color32::from_white_alpha(120)),
                        egui::StrokeKind::Inside,
                    );
                    p.add(fill.with_angle(angle));
                    p.text(rect.center(), Align2::CENTER_CENTER, "🖼", FontId::proportional((rect.height() * 0.4).clamp(8.0, 64.0)), Color32::WHITE);
                }
            }
            rect
        }
    };
    turned_bounds(rect, angle)
}

fn turned_bounds(rect: Rect, angle: f32) -> Rect {
    if angle == 0.0 {
        return rect;
    }
    let rot = egui::emath::Rot2::from_angle(angle);
    let c = rect.center();
    Rect::from_points(&[rect.left_top(), rect.right_top(), rect.left_bottom(), rect.right_bottom()].map(|q| c + rot * (q - c)))
}

pub fn record_hits(world: &mut World, view: Rect, hits: Vec<(crate::actor::ActorId, Rect)>) {
    world.view_size = Vec2::new(view.width(), view.height());
    world.ui_hits = hits
        .into_iter()
        .map(|(id, r)| (id, [r.min.x - view.min.x, r.min.y - view.min.y, r.max.x - view.min.x, r.max.y - view.min.y]))
        .collect();
}

pub fn draw_all(p: &egui::Painter, screen: Rect, world: &World, playing: bool) -> Vec<(crate::actor::ActorId, Rect)> {
    let time = if playing { world.time } else { p.ctx().input(|i| i.time) as f32 };
    visible(world, playing).into_iter().map(|a| (a.id, draw(p, screen, a.ui.as_ref().unwrap(), time))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_pin_to_the_right_spot_and_scale() {
        let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(960.0, 540.0));
        let mut u = UiComponent::panel();
        u.size = Vec2::new(200.0, 100.0);
        u.anchor = Anchor::TopLeft;
        u.offset = Vec2::new(40.0, 20.0);
        assert_eq!(u.rect(screen), Rect::from_min_size(Pos2::new(20.0, 10.0), egui::vec2(100.0, 50.0)));
        u.anchor = Anchor::BottomRight;
        u.offset = Vec2::new(-40.0, -20.0);
        assert_eq!(u.rect(screen), Rect::from_min_max(Pos2::new(840.0, 480.0), Pos2::new(940.0, 530.0)));
        u.anchor = Anchor::Center;
        u.offset = Vec2::ZERO;
        assert_eq!(u.rect(screen).center(), Pos2::new(480.0, 270.0));
    }

    #[test]
    fn image_tiling_and_scrolling() {
        let mut u = UiComponent::image();
        let img = Vec2::new(64.0, 32.0);
        let size = egui::vec2(400.0, 100.0);
        let close = |a: Rect, b: Rect| (a.min - b.min).length() < 1e-4 && (a.max - b.max).length() < 1e-4;
        let full = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        assert!(close(u.image_uv(size, img, 1.0, 5.0), full), "stretched, no movement");
        u.tile_x = true;
        assert!(close(u.image_uv(size, img, 1.0, 0.0), Rect::from_min_size(Pos2::ZERO, egui::vec2(2.0, 1.0))));
        u.tile_y = true;
        assert!(close(u.image_uv(size, img, 1.0, 0.0), Rect::from_min_size(Pos2::ZERO, egui::vec2(6.25, 3.125))));
        u.velocity = Vec2::new(16.0, 0.0);
        let uv = u.image_uv(size, img, 1.0, 1.0);
        assert!((uv.min.x - 0.75).abs() < 1e-4 && uv.min.y.abs() < 1e-4, "{uv:?}");
        let mut f = UiComponent::image();
        f.flip_x = true;
        assert!(close(f.image_uv(size, img, 1.0, 0.0), Rect { min: Pos2::new(1.0, 0.0), max: Pos2::new(0.0, 1.0) }));
        f.flip_y = true;
        assert!(close(f.image_uv(size, img, 1.0, 0.0), Rect { min: Pos2::new(1.0, 1.0), max: Pos2::new(0.0, 0.0) }));
    }

    #[test]
    fn turned_bounds_grow_to_fit() {
        let r = Rect::from_center_size(Pos2::new(100.0, 100.0), egui::vec2(200.0, 100.0));
        assert_eq!(turned_bounds(r, 0.0), r);
        let q = turned_bounds(r, 90f32.to_radians());
        assert!((q.width() - 100.0).abs() < 1e-3 && (q.height() - 200.0).abs() < 1e-3 && (q.center() - r.center()).length() < 1e-3, "{q:?}");
    }

    #[test]
    fn reordering() {
        let mut w = World::new();
        let back = w.spawn(Actor::new("Back").with_ui(UiComponent::panel()));
        let a = w.spawn(Actor::new("A").with_ui(UiComponent::text("a")));
        let b = w.spawn(Actor::new("B").with_ui(UiComponent::text("b")));
        w.spawn(Actor::cube("Not UI"));
        assert_eq!(order(&w), vec![back, a, b]);
        move_to(&mut w, b, 0);
        assert_eq!(order(&w), vec![b, back, a]);
        move_to(&mut w, b, 99);
        assert_eq!(order(&w), vec![back, a, b]);
        move_to(&mut w, back, 1);
        assert_eq!(order(&w), vec![a, back, b]);
        assert_eq!(place(&w, back), Some(1));
        let layers: Vec<i32> = order(&w).iter().map(|&i| w.get(i).unwrap().ui.as_ref().unwrap().layer).collect();
        assert_eq!(layers, vec![0, 1, 2]);
    }

    #[test]
    fn hidden_and_editor_only_rules() {
        let mut w = World::new();
        let a = w.spawn(Actor::new("Title").with_ui(UiComponent::text("Hi")));
        let mut b = Actor::new("Backdrop").with_ui(UiComponent::panel());
        b.ui.as_mut().unwrap().show_in_editor = false;
        w.spawn(b);
        w.spawn(Actor::cube("Box"));
        assert_eq!(visible(&w, false).len(), 1);
        assert_eq!(visible(&w, true).len(), 2);
        assert_eq!(visible(&w, true)[0].name, "Backdrop", "panels (layer -1) go under text");
        w.get_mut(a).unwrap().hidden_in_game = true;
        assert_eq!(visible(&w, true).len(), 1);
    }
}
