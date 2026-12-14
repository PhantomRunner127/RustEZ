
use three_d::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke};

use crate::world::{CrosshairStyle, World};

fn shadowed_text(p: &egui::Painter, pos: Pos2, align: Align2, text: &str, size: f32, color: Color32) {
    let font = FontId::proportional(size);
    p.text(pos + egui::vec2(1.5, 1.5), align, text, font.clone(), Color32::from_black_alpha(180));
    p.text(pos, align, text, font, color);
}

pub fn draw(p: &egui::Painter, rect: Rect, world: &World) -> Vec<(crate::actor::ActorId, Rect)> {
    let hits = crate::ui_actor::draw_all(p, rect, world, true);
    crosshair(p, rect, world);
    if let Some(text) = &world.prompt {
        let at = rect.center() + egui::vec2(0.0, 34.0);
        shadowed_text(p, at, Align2::CENTER_TOP, text, 20.0, Color32::WHITE);
    }
    let mut y = rect.top() + 12.0;
    let x = rect.left() + 14.0;
    let has_score = world.settings.show_score
        && (world.score != 0
            || world.actors.iter().any(|a| {
                a.behaviors.iter().any(|b| matches!(b, crate::behavior::Behavior::Pickup { .. }))
            }));
    if has_score {
        shadowed_text(p, Pos2::new(x, y), Align2::LEFT_TOP, &format!("Score: {}", world.score), 26.0, Color32::WHITE);
        y += 34.0;
    }
    for (label, value) in &world.hud {
        shadowed_text(p, Pos2::new(x, y), Align2::LEFT_TOP, &format!("{label}: {value}"), 20.0, Color32::WHITE);
        y += 26.0;
    }
    y += 6.0;
    for m in &world.messages {
        let alpha = (m.time_left.min(1.0) * 255.0) as u8;
        let c = Color32::from_rgba_unmultiplied(120, 220, 255, alpha);
        shadowed_text(p, Pos2::new(x, y), Align2::LEFT_TOP, &m.text, 17.0, c);
        y += 22.0;
    }
    if let Some(text) = &world.banner {
        let center = rect.center();
        let band = Rect::from_center_size(center, egui::vec2(rect.width(), 110.0));
        p.rect_filled(band, 0.0, Color32::from_black_alpha(140));
        p.line_segment([band.left_top(), band.right_top()], Stroke::new(2.0f32, Color32::from_rgb(255, 200, 60)));
        p.line_segment([band.left_bottom(), band.right_bottom()], Stroke::new(2.0f32, Color32::from_rgb(255, 200, 60)));
        shadowed_text(p, center, Align2::CENTER_CENTER, text, 54.0, Color32::from_rgb(255, 220, 90));
    }
    hits
}

fn crosshair(p: &egui::Painter, rect: Rect, world: &World) {
    let c = &world.settings.crosshair;
    let cam = crate::game::Game::camera_actor(world).and_then(|a| a.camera.as_ref());
    let first_person = cam.is_some_and(|cam| cam.mode == crate::actor::CameraMode::Attached);
    if cam.is_some_and(|cam| cam.hide_crosshair) {
        return;
    }
    if c.style == CrosshairStyle::None || !(first_person || c.always) {
        return;
    }
    let center = rect.center();
    let s = c.size.max(1.0);
    let color = Color32::from_rgb((c.color.r * 255.0) as u8, (c.color.g * 255.0) as u8, (c.color.b * 255.0) as u8);
    let shadow = Color32::from_black_alpha(140);
    match c.style {
        CrosshairStyle::None => {}
        CrosshairStyle::Dot => {
            p.circle_filled(center, s * 0.5 + 1.0, shadow);
            p.circle_filled(center, s * 0.5, color);
        }
        CrosshairStyle::Circle => {
            p.circle_stroke(center, s, Stroke::new(3.5f32, shadow));
            p.circle_stroke(center, s, Stroke::new(1.5f32, color));
            p.circle_filled(center, 1.5, color);
        }
        CrosshairStyle::Cross => {
            let gap = (s * 0.35).max(2.0);
            let arms = [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)];
            for (w, col) in [(4.0f32, shadow), (2.0, color)] {
                for (dx, dy) in arms {
                    let d = egui::vec2(dx, dy);
                    p.line_segment([center + d * gap, center + d * (gap + s * 1.6)], Stroke::new(w, col));
                }
            }
        }
        CrosshairStyle::Texture => {
            let tex = c.texture.as_deref().and_then(|path| image_texture(p.ctx(), path));
            match tex {
                Some(t) => {
                    let r = Rect::from_center_size(center, egui::vec2(s * 4.0, s * 4.0));
                    p.image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), color);
                }
                None => {
                    p.circle_filled(center, 4.0, shadow);
                    p.circle_filled(center, 3.0, color);
                }
            }
        }
    }
}

thread_local! {
    static IMAGES: std::cell::RefCell<std::collections::HashMap<(String, bool), Option<egui::TextureHandle>>> = Default::default();
}

pub fn image_texture(ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
    image_texture_with(ctx, path, false)
}

pub fn image_texture_with(ctx: &egui::Context, path: &str, repeat: bool) -> Option<egui::TextureHandle> {
    IMAGES.with(|cache| {
        cache
            .borrow_mut()
            .entry((path.to_string(), repeat))
            .or_insert_with(|| {
                let file = crate::texture::find_maps(path).ok()?.color?;
                let bytes = crate::pack::read(&file).ok()?;
                let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
                let size = [img.width() as usize, img.height() as usize];
                let pixels = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
                let mut options = egui::TextureOptions::LINEAR;
                if repeat {
                    options.wrap_mode = egui::TextureWrapMode::Repeat;
                }
                Some(ctx.load_texture(format!("image:{path}:{repeat}"), pixels, options))
            })
            .clone()
    })
}

pub struct Blurred {
    pub texture: egui::TextureHandle,
    pub pad: egui::Vec2,
}

thread_local! {
    static DECODED: std::cell::RefCell<std::collections::HashMap<String, Option<std::rc::Rc<image::RgbaImage>>>> = Default::default();
    static BLURRED: std::cell::RefCell<std::collections::HashMap<(String, bool, u32), (std::rc::Rc<Blurred>, u64)>> = Default::default();
    static BLUR_CLOCK: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn decoded(path: &str) -> Option<std::rc::Rc<image::RgbaImage>> {
    DECODED.with(|cache| {
        cache
            .borrow_mut()
            .entry(path.to_string())
            .or_insert_with(|| {
                let file = crate::texture::find_maps(path).ok()?.color?;
                let bytes = crate::pack::read(&file).ok()?;
                Some(std::rc::Rc::new(image::load_from_memory(&bytes).ok()?.to_rgba8()))
            })
            .clone()
    })
}

pub fn image_size(path: &str) -> Option<[u32; 2]> {
    decoded(path).map(|i| [i.width(), i.height()])
}

pub fn blurred_texture(ctx: &egui::Context, path: &str, repeat: bool, sigma: f32) -> Option<std::rc::Rc<Blurred>> {
    let q = (sigma * 4.0).round().clamp(1.0, 4000.0) as u32;
    let key = (path.to_string(), repeat, q);
    let now = BLUR_CLOCK.with(|c| {
        c.set(c.get() + 1);
        c.get()
    });
    if let Some(b) = BLURRED.with(|m| m.borrow_mut().get_mut(&key).map(|e| {
        e.1 = now;
        e.0.clone()
    })) {
        return Some(b);
    }
    let src = decoded(path)?;
    let sigma = q as f32 / 4.0;
    let pad = if repeat { 0 } else { (sigma * 3.0).ceil() as u32 };
    let (w, h) = (src.width() + pad * 2, src.height() + pad * 2);
    let mut img = image::RgbaImage::new(w, h);
    for (x, y, p) in src.enumerate_pixels() {
        let [r, g, b, a] = p.0;
        let m = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
        img.put_pixel(x + pad, y + pad, image::Rgba([m(r), m(g), m(b), a]));
    }
    let img = image::imageops::fast_blur(&img, sigma);
    let pixels = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], img.as_raw());
    let mut options = egui::TextureOptions::LINEAR;
    if repeat {
        options.wrap_mode = egui::TextureWrapMode::Repeat;
    }
    let texture = ctx.load_texture(format!("image:{path}:{repeat}:blur{q}"), pixels, options);
    let blurred = std::rc::Rc::new(Blurred {
        texture,
        pad: egui::vec2(pad as f32 / src.width() as f32, pad as f32 / src.height() as f32),
    });
    BLURRED.with(|m| {
        let mut m = m.borrow_mut();
        m.insert(key, (blurred.clone(), now));
        while m.len() > 16 {
            let oldest = m.iter().min_by_key(|(_, (_, t))| *t).map(|(k, _)| k.clone()).unwrap();
            m.remove(&oldest);
        }
    });
    Some(blurred)
}
