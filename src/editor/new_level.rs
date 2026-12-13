
use three_d::egui::{self, Color32, RichText};

use crate::actor::{Actor, CameraMode};
use crate::math::*;
use crate::prefabs;
use crate::world::World;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Template {
    Empty,
    Basic,
    Starter,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PlayerStart {
    None,
    FirstPerson,
    ThirdPerson,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sky {
    Day,
    Sunset,
    Night,
    Overcast,
}

impl Sky {
    const ALL: [Sky; 4] = [Sky::Day, Sky::Sunset, Sky::Night, Sky::Overcast];
    fn name(self) -> &'static str {
        match self {
            Sky::Day => "☀ Day",
            Sky::Sunset => "🌇 Sunset",
            Sky::Night => "🌙 Night",
            Sky::Overcast => "☁ Overcast",
        }
    }
}

#[derive(Clone, Debug)]
pub struct NewLevel {
    pub name: String,
    pub template: Template,
    pub floor: bool,
    pub floor_size: f32,
    pub floor_texture: Option<String>,
    pub floor_color: Color,
    pub player: PlayerStart,
    pub sky: Sky,
    pub gravity: f32,
    pub show_score: bool,
}

impl Default for NewLevel {
    fn default() -> Self {
        NewLevel {
            name: String::new(),
            template: Template::Basic,
            floor: true,
            floor_size: 40.0,
            floor_texture: Some("Textures/floor_tiles".into()),
            floor_color: Color::WHITE,
            player: PlayerStart::FirstPerson,
            sky: Sky::Day,
            gravity: 20.0,
            show_score: true,
        }
    }
}

impl NewLevel {
    pub fn build(&self) -> World {
        let mut w = World::new();
        w.name = if self.name.trim().is_empty() { "Untitled".into() } else { self.name.trim().to_string() };
        w.settings.gravity = self.gravity;
        w.settings.show_score = self.show_score;
        self.apply_sky(&mut w);
        let half = self.floor_size.max(1.0) / 2.0;
        if self.template != Template::Empty {
            if self.floor {
                let mut floor = Actor::cube("Floor").at(0.0, -0.5, 0.0).scaled(half * 2.0, 1.0, half * 2.0);
                floor = match &self.floor_texture {
                    Some(t) => floor.texture(t.clone(), 4.0).color(self.floor_color),
                    None => floor.color(self.floor_color),
                };
                w.spawn(floor);
            }
            let mut sun = Actor::sun("Sun").at(0.0, 10.0, 0.0);
            let (pitch, color, intensity) = match self.sky {
                Sky::Day => (-55.0, Color::rgb(1.0, 0.96, 0.88), 2.5),
                Sky::Sunset => (-12.0, Color::rgb(1.0, 0.62, 0.35), 2.2),
                Sky::Night => (-40.0, Color::rgb(0.55, 0.65, 1.0), 0.35),
                Sky::Overcast => (-60.0, Color::rgb(0.9, 0.92, 0.95), 1.2),
            };
            sun.transform.rotation.x = pitch;
            if let Some(l) = sun.light.as_mut() {
                l.color = color;
                l.intensity = intensity;
            }
            w.spawn(sun);
            if self.player != PlayerStart::None {
                let mut p = prefabs::player().at(0.0, 0.9, (half * 0.3).min(6.0));
                if let Some(c) = p.camera.as_mut() {
                    c.mode = if self.player == PlayerStart::ThirdPerson { CameraMode::ThirdPerson } else { CameraMode::Attached };
                }
                w.spawn(p);
            }
        }
        if self.template == Template::Starter {
            w.spawn(Actor::cube("Box").at(-4.0, 1.0, 0.0).scaled(2.0, 2.0, 2.0).color(Color::rgb(0.85, 0.35, 0.25)));
            w.spawn(Actor::sphere("Ball").at(3.0, 0.75, -1.0).scaled(1.5, 1.5, 1.5).color(Color::rgb(0.3, 0.6, 0.95)).metallic(0.6, 0.25));
            for i in 0..3 {
                w.spawn(prefabs::coin().at(-2.0 + i as f32 * 2.0, 1.0, -4.0));
            }
        }
        let view = (half * 0.45).clamp(6.0, 30.0);
        w.editor_camera.position = Vec3::new(0.0, view * 0.5, view);
        w.editor_camera.look_at(Vec3::ZERO);
        w
    }

    fn apply_sky(&self, w: &mut World) {
        let s = &mut w.settings;
        match self.sky {
            Sky::Day => {}
            Sky::Sunset => {
                s.sky_color = Color::rgb(0.95, 0.6, 0.42);
                s.ambient_color = Color::rgb(1.0, 0.75, 0.6);
                s.ambient_intensity = 0.3;
            }
            Sky::Night => {
                s.sky_color = Color::rgb(0.03, 0.04, 0.1);
                s.ambient_color = Color::rgb(0.4, 0.5, 0.9);
                s.ambient_intensity = 0.12;
                s.lighting.sun_in_sky = false;
            }
            Sky::Overcast => {
                s.sky_color = Color::rgb(0.62, 0.66, 0.7);
                s.ambient_color = Color::rgb(0.85, 0.88, 0.92);
                s.ambient_intensity = 0.55;
                s.lighting.sun_in_sky = false;
                s.lighting.fog_density = 0.012;
            }
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context, taken: impl Fn(&str) -> bool) -> Option<bool> {
        let mut answer = None;
        egui::Window::new("New Level")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                egui::Grid::new("new_level").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    ui.label("Name");
                    let edit = ui.add(egui::TextEdit::singleline(&mut self.name).hint_text("optional: asked on first save").desired_width(240.0));
                    if !edit.has_focus() && self.name.is_empty() && ui.memory(|m| m.focused().is_none()) {
                        edit.request_focus();
                    }
                    ui.end_row();
                    ui.label("");
                    let file = super::level_file_for(self.name.trim());
                    if !self.name.trim().is_empty() {
                        if taken(&file) {
                            ui.label(RichText::new(format!("{file} already exists: pick another name")).color(Color32::from_rgb(255, 180, 80)).small());
                        } else {
                            ui.label(RichText::new(format!("Saved as {file}")).weak().small());
                        }
                        ui.end_row();
                    }

                    ui.label("Start with");
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.template, Template::Empty, "Empty").on_hover_text("Nothing at all");
                        ui.selectable_value(&mut self.template, Template::Basic, "Basic").on_hover_text("Floor, sun and player");
                        ui.selectable_value(&mut self.template, Template::Starter, "Starter").on_hover_text("Basic, plus a box, a ball and coins to try");
                    });
                    ui.end_row();

                    let some = self.template != Template::Empty;
                    ui.add_enabled_ui(some, |ui| ui.label("Floor"));
                    ui.add_enabled_ui(some, |ui| {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut self.floor, "");
                            ui.add_enabled_ui(self.floor, |ui| {
                                ui.add(egui::DragValue::new(&mut self.floor_size).range(2.0..=2000.0).speed(1.0).suffix(" m"));
                                let shown = self.floor_texture.as_deref().map_or("No texture", crate::texture::display_name).to_string();
                                egui::ComboBox::from_id_salt("new_level_floor").selected_text(shown).width(120.0).show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.floor_texture, None, "No texture");
                                    for t in crate::texture::available() {
                                        let name = crate::texture::display_name(&t).to_string();
                                        ui.selectable_value(&mut self.floor_texture, Some(t), name);
                                    }
                                });
                                let mut c = self.floor_color.to_array();
                                if ui.color_edit_button_rgb(&mut c).changed() {
                                    self.floor_color = Color::from_array(c);
                                }
                            });
                        });
                    });
                    ui.end_row();

                    ui.add_enabled_ui(some, |ui| ui.label("Player"));
                    ui.add_enabled_ui(some, |ui| {
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut self.player, PlayerStart::FirstPerson, "First person");
                            ui.selectable_value(&mut self.player, PlayerStart::ThirdPerson, "Third person");
                            ui.selectable_value(&mut self.player, PlayerStart::None, "None");
                        });
                    });
                    ui.end_row();

                    ui.label("Sky");
                    ui.horizontal(|ui| {
                        for s in Sky::ALL {
                            ui.selectable_value(&mut self.sky, s, s.name());
                        }
                    });
                    ui.end_row();

                    ui.label("Gravity");
                    ui.add(egui::Slider::new(&mut self.gravity, 0.0..=60.0).suffix(" m/s²"));
                    ui.end_row();

                    ui.label("Show Score");
                    ui.checkbox(&mut self.show_score, "");
                    ui.end_row();
                });
                ui.label(RichText::new("You can change all of this later (World Settings, Details).").weak().small());
                ui.add_space(6.0);
                let ok = self.name.trim().is_empty() || !taken(&super::level_file_for(self.name.trim()));
                ui.horizontal(|ui| {
                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.add_enabled(ok, egui::Button::new(RichText::new("Create").strong())).clicked() || (enter && ok) {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        answer = Some(false);
                    }
                });
            });
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates() {
        let empty = NewLevel { template: Template::Empty, ..Default::default() }.build();
        assert!(empty.actors.is_empty());

        let basic = NewLevel { name: "Cave".into(), player: PlayerStart::ThirdPerson, floor_size: 100.0, ..Default::default() }.build();
        assert_eq!(basic.name, "Cave");
        let floor = basic.get(basic.find("Floor").unwrap()).unwrap();
        assert_eq!(floor.transform.scale.x, 100.0);
        let player = basic.get(basic.player().unwrap()).unwrap();
        assert_eq!(player.camera.as_ref().unwrap().mode, CameraMode::ThirdPerson);
        assert!(basic.find("Sun").is_some());

        let starter = NewLevel { template: Template::Starter, floor: false, player: PlayerStart::None, ..Default::default() }.build();
        assert!(starter.find("Floor").is_none() && starter.player().is_none());
        assert!(starter.find("Box").is_some());
    }

    #[test]
    fn night_is_dark() {
        let w = NewLevel { sky: Sky::Night, gravity: 9.8, ..Default::default() }.build();
        assert!(w.settings.sky_color.r < 0.1);
        assert_eq!(w.settings.gravity, 9.8);
        let sun = w.get(w.find("Sun").unwrap()).unwrap();
        assert!(sun.light.as_ref().unwrap().intensity < 1.0);
    }
}
