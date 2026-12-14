
use std::collections::HashMap;

use three_d::egui::{self, Color32, RichText, Sense, Stroke};

use super::viewport::Projector;
use super::Editor;
use crate::math::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Payload {
    Texture(String),
    Model(String),
    Prefab(String),
    Sound(String),
}

impl Payload {
    pub fn label(&self) -> String {
        match self {
            Payload::Texture(p) => format!("Texture: {}", crate::texture::display_name(p)),
            Payload::Model(p) => format!("Model: {}", model_name(p)),
            Payload::Prefab(n) => n.clone(),
            Payload::Sound(p) => format!("Sound: {}", crate::audio::display_name(p)),
        }
    }
}

fn model_name(path: &str) -> String {
    std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

type Lists = (Vec<String>, Vec<String>, Vec<String>);

#[derive(Default)]
pub struct Thumbs(HashMap<String, Option<egui::TextureHandle>>, Option<(std::time::Instant, Lists)>);

impl Thumbs {
    fn lists(&mut self) -> Lists {
        let fresh = self.1.as_ref().is_some_and(|(at, _)| at.elapsed().as_secs_f32() < 1.5);
        if !fresh {
            self.1 = Some((std::time::Instant::now(), (crate::texture::available(), crate::model::available(), crate::audio::available())));
        }
        self.1.as_ref().map(|(_, l)| l.clone()).unwrap_or_default()
    }

    fn get(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
        self.0
            .entry(path.to_string())
            .or_insert_with(|| {
                let set = crate::texture::find_maps(path).ok()?;
                let img = image::open(set.color?).ok()?.thumbnail(96, 96).to_rgba8();
                let size = [img.width() as usize, img.height() as usize];
                let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
                Some(ctx.load_texture(format!("thumb:{path}"), color, egui::TextureOptions::LINEAR))
            })
            .clone()
    }

    pub fn clear(&mut self) {
        self.0.clear();
        self.1 = None;
    }
}

pub(super) fn drag_source(ui: &egui::Ui, resp: &egui::Response, payload: Payload) {
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    if resp.drag_started() {
        egui::DragAndDrop::set_payload(ui.ctx(), payload.clone());
    }
    if resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(pos) = ui.ctx().pointer_latest_pos() {
            egui::Area::new(egui::Id::new("drag_preview"))
                .fixed_pos(pos + egui::vec2(14.0, 10.0))
                .order(egui::Order::Tooltip)
                .interactable(false)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(payload.label()));
                });
        }
    }
}

fn tile(ui: &mut egui::Ui, thumb: Option<&egui::TextureHandle>, icon: &str, name: &str, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(84.0, 98.0), Sense::click_and_drag());
    let p = ui.painter();
    let bg = if resp.hovered() || selected { Color32::from_gray(60) } else { Color32::from_gray(38) };
    p.rect_filled(rect, 4.0, bg);
    let img = egui::Rect::from_min_size(rect.min + egui::vec2(6.0, 6.0), egui::vec2(72.0, 72.0));
    match thumb {
        Some(t) => {
            egui::Image::new(t).corner_radius(3.0).paint_at(ui, img);
        }
        None => {
            p.rect_filled(img, 3.0, Color32::from_gray(28));
            p.text(img.center(), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(30.0), Color32::from_gray(200));
        }
    }
    let mut short = name.to_string();
    if short.chars().count() > 12 {
        short = short.chars().take(11).collect::<String>() + "…";
    }
    p.text(rect.center_bottom() - egui::vec2(0.0, 10.0), egui::Align2::CENTER_CENTER, short, egui::FontId::proportional(12.0), Color32::from_gray(220));
    if selected {
        p.rect_stroke(rect, 4.0, Stroke::new(2.0f32, super::viewport::SELECT), egui::StrokeKind::Inside);
    }
    resp.on_hover_text(name)
}

impl Editor {
    pub(super) fn bottom_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.content_tab, true, RichText::new("Content Browser").strong());
            ui.selectable_value(&mut self.content_tab, false, RichText::new("Output Log").strong());
            ui.separator();
            if self.content_tab {
                if ui.small_button("⟳ Refresh").on_hover_text("Re-scan the Textures and Models folders and reload textures").clicked() {
                    self.thumbs.clear();
                    self.reload_textures = true;
                }
                if ui.small_button("Open Folder").on_hover_text("Show the Textures folder in Explorer. You can also drag files onto this window.").clicked() {
                    let dir = std::env::current_dir().map(|c| c.join(crate::paths::TEXTURE_DIR)).unwrap_or_default();
                    let _ = std::fs::create_dir_all(&dir);
                    #[cfg(windows)]
                    let opener = "explorer";
                    #[cfg(target_os = "macos")]
                    let opener = "open";
                    #[cfg(all(unix, not(target_os = "macos")))]
                    let opener = "xdg-open";
                    if let Err(e) = std::process::Command::new(opener).arg(&dir).spawn() {
                        self.note(super::toast::Kind::Error, format!("Can't open {}: {e}", dir.display()));
                    }
                }
                ui.label(RichText::new("Drag a texture onto an actor (or onto a face while modeling). Drag models into the level.").weak().small());
            } else if ui.small_button("Clear").clicked() {
                self.world.log.clear();
            }
        });
        if self.content_tab {
            self.content(ui);
        } else {
            self.output_log(ui);
        }
    }

    fn content(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let (textures, models, sounds) = self.thumbs.lists();
        let selected_tex = self.selected.and_then(|id| self.world.get(id)).and_then(|a| a.mesh.as_ref()).and_then(|m| m.texture.clone());
        let mut place = None;
        egui::ScrollArea::vertical().id_salt("content_scroll").auto_shrink([false, false]).show(ui, |ui| {
            ui.label(RichText::new(format!("Textures  ·  {}", crate::texture::TEXTURE_DIR)).weak());
            ui.horizontal_wrapped(|ui| {
                if textures.is_empty() {
                    ui.label(RichText::new("No textures yet: put image files or texture folders in the Textures folder, or drag them onto this window").weak());
                }
                for t in &textures {
                    let thumb = self.thumbs.get(&ctx, t);
                    let resp = tile(ui, thumb.as_ref(), "?", crate::texture::display_name(t), selected_tex.as_deref() == Some(t));
                    drag_source(ui, &resp, Payload::Texture(t.clone()));
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new(format!("Models  ·  {}  (click to place, or drag into the level)", crate::model::MODEL_DIR)).weak());
            ui.horizontal_wrapped(|ui| {
                if models.is_empty() {
                    ui.label(RichText::new("No models yet: select a mesh, press Tab to model it, then Details > Save as Model").weak());
                }
                for m in &models {
                    let resp = tile(ui, None, "■", &model_name(m), false);
                    if resp.clicked() && !self.playing() {
                        place = Some(m.clone());
                    }
                    drag_source(ui, &resp, Payload::Model(m.clone()));
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new(format!("Sounds  ·  {}  (click to listen, drag into the level to place a Sound)", crate::audio::SOUND_DIR)).weak());
            ui.horizontal_wrapped(|ui| {
                if sounds.is_empty() {
                    ui.label(RichText::new("No sounds yet: drag MP3, OGG, WAV or FLAC files onto this window").weak());
                }
                for s in &sounds {
                    let key = ui.id().with(("sound_tile", s));
                    let playing: Option<u64> = ui.data(|d| d.get_temp(key)).filter(|&p| crate::audio::is_playing(p));
                    let icon = if playing.is_some() { "■" } else { "🔊" };
                    let resp = tile(ui, None, icon, crate::audio::display_name(s), playing.is_some())
                        .on_hover_text(format!("{s}\nClick to listen; drag into the level to place a Sound actor"));
                    if resp.clicked() {
                        match playing {
                            Some(p) => {
                                crate::audio::stop(p, 0.0);
                                ui.data_mut(|d| d.remove::<u64>(key));
                            }
                            None => match crate::audio::play(s, 1.0, 1.0, false) {
                                Ok(p) => {
                                    ui.data_mut(|d| d.insert_temp(key, p));
                                }
                                Err(e) => super::toast::error(e),
                            },
                        }
                    }
                    if playing.is_some() {
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                    }
                    drag_source(ui, &resp, Payload::Sound(s.clone()));
                }
            });
        });
        if let Some(m) = place {
            self.place_model(&m, None);
        }
    }

    pub(super) fn drop_target(&self, proj: &Projector, pos: egui::Pos2) -> (Option<crate::actor::ActorId>, Vec3) {
        let (o, d) = proj.ray(pos);
        if let Some(id) = self.modeling.as_ref().map(|m| m.actor) {
            if let Some(t) = self.world.get(id).and_then(|a| crate::actor::ray_hit(a, o, d)) {
                return (Some(id), o + d * t);
            }
        }
        let hit = self
            .world
            .actors
            .iter()
            .filter_map(|a| crate::actor::ray_hit(a, o, d).map(|t| (a.id, t)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let point = match hit {
            Some((_, t)) => o + d * t,
            None if d.y < -0.01 => o + d * (-o.y / d.y),
            None => o + d * 10.0,
        };
        (hit.map(|h| h.0), point)
    }

    fn face_at(&self, proj: &Projector, pos: egui::Pos2, id: crate::actor::ActorId) -> Option<usize> {
        let me = self.modeling.as_ref()?;
        if me.actor != id {
            return None;
        }
        let a = self.world.get(id)?;
        let model = a.mesh.as_ref()?.model.as_ref()?;
        let inv = a.transform.matrix().inverse();
        let (o, d) = proj.ray(pos);
        model.ray_pick(inv.transform_point3(o), inv.transform_vector3(d)).map(|(f, _)| f)
    }

    pub(super) fn viewport_drop(&mut self, resp: &egui::Response, rect: egui::Rect, painter: &egui::Painter) {
        let cam = self.cam.clone();
        let proj = Projector { cam: &cam, rect };
        let pos = resp.ctx.pointer_latest_pos();
        if let (Some(p), Some(pos)) = (resp.dnd_hover_payload::<Payload>(), pos) {
            let (hit, _) = self.drop_target(&proj, pos);
            let text = match (&*p, hit) {
                (Payload::Texture(t), Some(id)) => {
                    let name = self.world.get(id).map(|a| a.name.clone()).unwrap_or_default();
                    match self.face_at(&proj, pos, id) {
                        Some(_) => format!("Apply {} to the face", crate::texture::display_name(t)),
                        None => format!("Apply {} to {name}", crate::texture::display_name(t)),
                    }
                }
                (Payload::Texture(_), None) => "Drop onto an actor".to_string(),
                (other, _) => format!("Place {}", other.label()),
            };
            painter.rect_stroke(rect.shrink(2.0), 0.0, Stroke::new(2.0f32, Color32::from_rgb(90, 170, 255)), egui::StrokeKind::Inside);
            painter.text(pos + egui::vec2(16.0, 34.0), egui::Align2::LEFT_TOP, text, egui::FontId::proportional(14.0), Color32::WHITE);
        }
        let (Some(p), Some(pos)) = (resp.dnd_release_payload::<Payload>(), pos) else { return };
        if self.playing() {
            return;
        }
        let (hit, point) = self.drop_target(&proj, pos);
        match &*p {
            Payload::Texture(t) => {
                let Some(id) = hit else {
                    self.world.log("Drop textures onto an actor");
                    return;
                };
                let face = self.face_at(&proj, pos, id);
                let name = crate::texture::display_name(t).to_string();
                if self.world.get(id).is_some_and(|a| a.mesh.is_none()) {
                    self.world.log("That actor has no mesh to texture");
                    return;
                }
                self.checkpoint();
                let selection = self.modeling.as_ref().map(|m| m.faces.clone()).unwrap_or_default();
                let a = self.world.get_mut(id).unwrap();
                let actor_name = a.name.clone();
                let mesh = a.mesh.as_mut().unwrap();
                let msg = match (face, mesh.model.as_mut()) {
                    (Some(f), Some(model)) => {
                        let faces: Vec<usize> = if selection.contains(&f) { selection.into_iter().collect() } else { vec![f] };
                        for f in &faces {
                            if let Some(face) = model.faces.get_mut(*f) {
                                face.texture = Some(t.clone());
                                face.color.get_or_insert(Color::WHITE);
                            }
                        }
                        format!("Applied {name} to {} face(s) of {actor_name}", faces.len())
                    }
                    _ => {
                        if mesh.texture.is_none() {
                            mesh.color = Color::WHITE;
                        }
                        mesh.texture = Some(t.clone());
                        format!("Applied {name} to {actor_name}")
                    }
                };
                self.selected = Some(id);
                self.world.log(msg);
            }
            Payload::Model(m) => self.place_model(m, Some(point)),
            Payload::Prefab(name) => self.spawn_prefab_at(name, Some(point)),
            Payload::Sound(s) => {
                let name = self.world.unique_name(crate::audio::display_name(s));
                self.spawn_prefab_at("Sound", Some(point));
                if let Some(a) = self.selected.and_then(|id| self.world.get_mut(id)) {
                    a.name = name;
                    if let Some(c) = a.audio.as_mut() {
                        c.sound = Some(s.clone());
                    }
                }
            }
        }
    }
}
