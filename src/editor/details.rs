
use three_d::egui::{self, Color32, RichText};

use super::Editor;
use crate::actor::*;
use crate::behavior::Behavior;
use crate::math::*;
use crate::world::WorldSettings;

const AXIS_COLORS: [Color32; 3] =
    [Color32::from_rgb(225, 85, 85), Color32::from_rgb(115, 200, 95), Color32::from_rgb(95, 145, 245)];

pub(super) fn vec3_row(ui: &mut egui::Ui, v: &mut Vec3, speed: f64) {
    ui.horizontal(|ui| {
        for i in 0..3 {
            ui.label(RichText::new(["X", "Y", "Z"][i]).color(AXIS_COLORS[i]).strong());
            ui.add(egui::DragValue::new(&mut v[i]).speed(speed).max_decimals(2));
        }
    });
}

fn color_row(ui: &mut egui::Ui, c: &mut Color) {
    let mut a = c.to_array();
    if ui.color_edit_button_rgb(&mut a).changed() {
        *c = Color::from_array(a);
    }
}

fn drag(ui: &mut egui::Ui, v: &mut f32, speed: f64, min: f32, max: f32) {
    ui.add(egui::DragValue::new(v).speed(speed).range(min..=max).max_decimals(2));
}

fn slider(ui: &mut egui::Ui, v: &mut f32, min: f32, max: f32) {
    ui.add(egui::Slider::new(v, min..=max));
}

pub(super) fn section(ui: &mut egui::Ui, title: &str, removable: bool, contents: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut removed = false;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).strong().color(Color32::from_rgb(255, 190, 90)));
            if removable {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("✖").on_hover_text("Remove").clicked() {
                        removed = true;
                    }
                });
            }
        });
        contents(ui);
    });
    removed
}

pub(super) fn preview_button(ui: &mut egui::Ui, key: impl std::hash::Hash, sound: Option<&str>, volume: f32, pitch: f32) {
    let key = ui.id().with(key);
    let playing: Option<u64> = ui.data(|d| d.get_temp(key)).filter(|&s| crate::audio::is_playing(s));
    let Some(path) = sound else { return };
    if let Some(s) = playing {
        if ui.small_button("■").on_hover_text("Stop").clicked() {
            crate::audio::stop(s, 0.0);
            ui.data_mut(|d| d.remove::<u64>(key));
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    } else if ui.small_button("▶").on_hover_text("Listen").clicked() {
        match crate::audio::play(path, volume, pitch, false) {
            Ok(s) => {
                ui.data_mut(|d| d.insert_temp(key, s));
            }
            Err(e) => super::toast::error(e),
        }
    }
}

pub(super) fn grid(id: impl std::hash::Hash, ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id).num_columns(2).spacing([10.0, 4.0]).show(ui, contents);
}

fn fingerprint<T: serde::Serialize>(v: &T) -> u64 {
    crate::fingerprint::of(v)
}

impl Editor {
    pub(super) fn details(&mut self, ui: &mut egui::Ui) {
        ui.heading("Details");
        if self.playing() {
            ui.label(RichText::new("Playing: changes are lost when you stop.").color(Color32::from_rgb(255, 180, 80)).small());
        }
        let count = self.selection().len();
        if count > 1 {
            let name = self.selected.and_then(|id| self.world.get(id)).map(|a| a.name.clone()).unwrap_or_default();
            ui.label(
                RichText::new(format!("{count} actors selected. Editing {name}; moving, rotating, scaling, deleting and copying apply to all."))
                    .color(Color32::from_rgb(120, 190, 255))
                    .small(),
            );
        }
        egui::ScrollArea::vertical().id_salt("details_scroll").auto_shrink([false, false]).show(ui, |ui| {
            let idx = self.selected.and_then(|id| self.world.actors.iter().position(|a| a.id == id));
            match idx {
                Some(idx) => self.actor_details(ui, idx),
                None => self.world_settings(ui),
            }
        });
    }

    fn world_settings(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Nothing selected — showing World Settings.").weak());
        let before = (self.world.name.clone(), self.world.settings.clone());
        let fp = fingerprint(&before);
        section(ui, "World Settings", false, |ui| {
            let s: &mut WorldSettings = &mut self.world.settings;
            grid("world_grid", ui, |ui| {
                ui.label("Level Name");
                ui.text_edit_singleline(&mut self.world.name);
                ui.end_row();
                ui.label("Sky Color");
                color_row(ui, &mut s.sky_color);
                ui.end_row();
                ui.label("Ambient Color");
                color_row(ui, &mut s.ambient_color);
                ui.end_row();
                ui.label("Ambient Light");
                slider(ui, &mut s.ambient_intensity, 0.0, 2.0);
                ui.end_row();
                ui.label("Gravity (m/s²)");
                drag(ui, &mut s.gravity, 0.1, -100.0, 100.0);
                ui.end_row();
                ui.label("Kill Z").on_hover_text("Things falling below this height are destroyed; players respawn.");
                drag(ui, &mut s.kill_z, 0.1, -10000.0, 10000.0);
                ui.end_row();
                ui.label("Show Score");
                ui.checkbox(&mut s.show_score, "");
                ui.end_row();
                ui.label("Pause Menu").on_hover_text(
                    "Esc opens the pause menu (Resume, Restart, Quit) in your exported game.\nOff: Esc does nothing, so you can make your own (a script can check key_pressed(\"esc\")).",
                );
                ui.checkbox(&mut s.pause_menu, "");
                ui.end_row();
                ui.label("Show Cursor").on_hover_text(
                    "Show the mouse cursor while playing: for menus and point-and-click. The mouse then doesn't turn the camera.\nOff: the cursor is hidden and the mouse looks around.\nScripts can change it while playing: show_cursor(), hide_cursor().",
                );
                ui.checkbox(&mut s.show_cursor, "");
                ui.end_row();
            });
        });
        section(ui, "Lighting & Post Processing", false, |ui| {
            let l = &mut self.world.settings.lighting;
            grid("lighting_grid", ui, |ui| {
                ui.label("Post Processing").on_hover_text("Bloom, fog, ambient occlusion and tone mapping.\nTurn off for the simplest, fastest look.");
                ui.checkbox(&mut l.post_processing, "");
                ui.end_row();
                ui.label("Shadow Quality").on_hover_text("Sharper sun shadows cost more video memory");
                egui::ComboBox::from_id_salt("shadow_q").selected_text(format!("{:?}", l.shadow_quality)).show_ui(ui, |ui| {
                    for q in crate::world::ShadowQuality::ALL {
                        ui.selectable_value(&mut l.shadow_quality, q, format!("{q:?} ({} px)", q.resolution()));
                    }
                });
                ui.end_row();
                ui.label("Sun in Sky").on_hover_text("Draw the sun disc and its glow in the sky (also seen in shiny reflections)");
                ui.checkbox(&mut l.sun_in_sky, "");
                ui.end_row();
            });
            ui.add_enabled_ui(l.post_processing, |ui| {
                grid("post_grid", ui, |ui| {
                    ui.label("Exposure").on_hover_text("Overall brightness");
                    slider(ui, &mut l.exposure, 0.1, 4.0);
                    ui.end_row();
                    ui.label("Tone Mapping").on_hover_text("How very bright light is squeezed into what a screen can show");
                    egui::ComboBox::from_id_salt("tone_map").selected_text(l.tone_mapping.label()).show_ui(ui, |ui| {
                        for t in crate::world::ToneMapping::ALL {
                            ui.selectable_value(&mut l.tone_mapping, t, t.label());
                        }
                    });
                    ui.end_row();
                    ui.label("Bloom").on_hover_text("Glow around very bright things: glowing materials, the sun");
                    slider(ui, &mut l.bloom, 0.0, 2.0);
                    ui.end_row();
                    ui.label("Bloom Threshold").on_hover_text("How bright something must be to glow (lower = more glow)");
                    slider(ui, &mut l.bloom_threshold, 0.0, 8.0);
                    ui.end_row();
                    ui.label("Ambient Occlusion").on_hover_text("Soft shadows in corners, creases and where objects meet.\nIt darkens the soft sky/ambient light (and a little of lamp light),\nso lit surfaces stay bright while hidden nooks go dark.");
                    slider(ui, &mut l.ambient_occlusion, 0.0, 2.0);
                    ui.end_row();
                    ui.label("AO Radius").on_hover_text("How far (m) ambient occlusion reaches");
                    slider(ui, &mut l.ao_radius, 0.1, 3.0);
                    ui.end_row();
                    ui.label("Bounce Light").on_hover_text("Light bounces off lit surfaces onto nearby ones and picks up their color\n(a green-lit wall tints the floor next to it green). 0 = off");
                    slider(ui, &mut l.bounce_light, 0.0, 2.0);
                    ui.end_row();
                    ui.label("Light Halos").on_hover_text("Point lights glow softly in the air around them, as if the air is a little dusty. 0 = off");
                    slider(ui, &mut l.light_halos, 0.0, 2.0);
                    ui.end_row();
                    ui.label("Fog Density").on_hover_text("Haze that fades distant things into the sky. 0 = off");
                    ui.add(egui::Slider::new(&mut l.fog_density, 0.0..=0.1).logarithmic(true).smallest_positive(0.0005));
                    ui.end_row();
                    ui.label("Fog Height").on_hover_text("The fog thins out above this height (m)");
                    slider(ui, &mut l.fog_height, 1.0, 200.0);
                    ui.end_row();
                    ui.label("Fog Color");
                    ui.horizontal(|ui| {
                        let mut own = l.fog_color.is_some();
                        ui.checkbox(&mut own, "Custom").on_hover_text("Off: the fog matches the sky's horizon");
                        let mut c = l.fog_color.unwrap_or(Color::rgb(0.75, 0.82, 0.9));
                        if own {
                            color_row(ui, &mut c);
                        }
                        l.fog_color = own.then_some(c);
                    });
                    ui.end_row();
                    ui.label("Vignette").on_hover_text("Darker corners, like a camera lens");
                    slider(ui, &mut l.vignette, 0.0, 1.0);
                    ui.end_row();
                });
            });
            if ui.small_button("Reset Lighting").clicked() {
                *l = crate::world::Lighting::default();
            }
        });
        section(ui, "Crosshair", false, |ui| {
            use crate::world::CrosshairStyle;
            let c = &mut self.world.settings.crosshair;
            grid("crosshair_grid", ui, |ui| {
                ui.label("Style");
                egui::ComboBox::from_id_salt("crosshair_style").selected_text(c.style.label()).show_ui(ui, |ui| {
                    for s in CrosshairStyle::ALL {
                        ui.selectable_value(&mut c.style, s, s.label());
                    }
                });
                ui.end_row();
                if c.style == CrosshairStyle::Texture {
                    ui.label("Image").on_hover_text("Any image in Textures/ (a PNG with a transparent background works best).\nDrag a PNG onto the editor window to import one.");
                    let shown = c.texture.as_deref().map_or("Choose...", crate::texture::display_name).to_string();
                    egui::ComboBox::from_id_salt("crosshair_tex").selected_text(shown).width(140.0).show_ui(ui, |ui| {
                        let found = crate::texture::available();
                        if found.is_empty() {
                            ui.label(RichText::new(format!("No images in {}/", crate::texture::TEXTURE_DIR)).weak());
                        }
                        for t in found {
                            let name = crate::texture::display_name(&t).to_string();
                            ui.selectable_value(&mut c.texture, Some(t), name);
                        }
                    });
                    ui.end_row();
                }
                if c.style != CrosshairStyle::None {
                    ui.label("Size");
                    ui.add(egui::Slider::new(&mut c.size, 1.0..=64.0).suffix(" px"));
                    ui.end_row();
                    ui.label("Color").on_hover_text("Tint. White keeps an image's own colors.");
                    color_row(ui, &mut c.color);
                    ui.end_row();
                    ui.label("Third Person Too").on_hover_text("Normally the crosshair only shows in first person.");
                    ui.checkbox(&mut c.always, "");
                    ui.end_row();
                }
            });
        });
        if fingerprint(&(self.world.name.clone(), self.world.settings.clone())) != fp {
            self.after_edit(|lvl| {
                lvl.name = before.0.clone();
                lvl.settings = before.1.clone();
            });
        }
        ui.add_space(8.0);
        ui.label(RichText::new("Tip: click an actor in the viewport or Outliner to edit it.").weak().small());
    }

    pub(super) fn after_edit(&mut self, undo_fix: impl FnOnce(&mut crate::world::Level)) {
        if self.playing() {
            return;
        }
        if !self.edit_gesture {
            let mut lvl = self.world.to_level();
            undo_fix(&mut lvl);
            self.push_undo(lvl);
        }
        self.edit_gesture = true;
        self.dirty = true;
    }

    fn actor_details(&mut self, ui: &mut egui::Ui, idx: usize) {
        let fp = fingerprint(&self.world.actors[idx]);
        super::animation::refresh_snapshot(&mut self.details_before, &self.world.actors[idx], fp);
        let scripts: Vec<String> = self.registry.script_names();
        let prefabs: Vec<String> = self.registry.prefab_list().map(|(n, _)| n.to_string()).collect();
        let mut duplicate = false;
        let mut new_script = false;
        let mut edit_script: Option<String> = None;
        let mut delete = false;
        let mut reload = false;
        let modeling_this = self.modeling.as_ref().is_some_and(|me| me.actor == self.world.actors[idx].id);
        let (mut toggle_modeling, mut save_model, mut revert) = (false, false, false);
        let sel_faces: Vec<usize> = if modeling_this { self.modeling.as_ref().unwrap().faces.iter().copied().collect() } else { Vec::new() };

        let ui_order: Vec<(crate::actor::ActorId, String, &'static str)> = crate::ui_actor::order(&self.world)
            .into_iter()
            .rev()
            .filter_map(|i| self.world.get(i).map(|a| (i, a.name.clone(), a.ui.as_ref().map_or("", |u| u.kind.name()))))
            .collect();
        let mut reorder: Option<(crate::actor::ActorId, usize)> = None;
        let mut select: Option<crate::actor::ActorId> = None;

        let a = &mut self.world.actors[idx];
        let id = a.id;

        grid(("hdr", id), ui, |ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut a.name);
            ui.end_row();
            ui.label("Tags").on_hover_text("Comma separated. The tag \"Player\" marks the player.");
            let key = ui.id().with(("tags", id));
            let mut buf = ui.data_mut(|d| d.get_temp::<String>(key)).unwrap_or_else(|| a.tags.join(", "));
            let r = ui.add(egui::TextEdit::singleline(&mut buf).hint_text("e.g. Player, Enemy"));
            if r.has_focus() {
                ui.data_mut(|d| d.insert_temp(key, buf.clone()));
            } else {
                ui.data_mut(|d| d.remove::<String>(key));
            }
            if r.lost_focus() || (r.changed() && buf.ends_with(|c: char| c.is_alphanumeric())) {
                a.tags = buf.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
            }
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.small_button("Duplicate").clicked() {
                duplicate = true;
            }
            if ui.small_button("Delete").clicked() {
                delete = true;
            }
            ui.label(RichText::new(format!("id {}", id.0)).weak().small());
        });

        if a.ui.is_none() {
        section(ui, "Transform", false, |ui| {
            grid(("tf", id), ui, |ui| {
                ui.label("Location");
                vec3_row(ui, &mut a.transform.position, 0.05);
                ui.end_row();
                ui.label("Rotation");
                vec3_row(ui, &mut a.transform.rotation, 1.0);
                ui.end_row();
                ui.label("Scale");
                vec3_row(ui, &mut a.transform.scale, 0.02);
                ui.end_row();
                ui.label("Pivot").on_hover_text(
                    "The point it rotates and scales around (the gizmo, scripts and behaviors all use it).\nIn the mesh's own units: 0,0,0 is its center.",
                );
                let mut pivot = a.transform.pivot;
                vec3_row(ui, &mut pivot, 0.01);
                if pivot != a.transform.pivot {
                    a.transform.set_pivot(pivot);
                }
                ui.end_row();
            });
            ui.horizontal(|ui| {
                if ui.small_button("Reset rotation").clicked() {
                    a.transform.rotation = Vec3::ZERO;
                }
                if ui.small_button("Reset scale").clicked() {
                    a.transform.scale = Vec3::ONE;
                }
                let (c, h) = a.local_bounds();
                ui.menu_button("Set pivot", |ui| {
                    let spots = [
                        ("Center", c),
                        ("Bottom", c - Vec3::Y * h.y),
                        ("Top", c + Vec3::Y * h.y),
                        ("Left side", c - Vec3::X * h.x),
                        ("Right side", c + Vec3::X * h.x),
                        ("Front side", c - Vec3::Z * h.z),
                        ("Back side", c + Vec3::Z * h.z),
                    ];
                    for (name, at) in spots {
                        if ui.button(name).clicked() {
                            a.transform.set_pivot(at);
                            ui.close();
                        }
                    }
                    ui.label(RichText::new("A door: pick its left or right side (the hinge).").weak().small());
                })
                .response
                .on_hover_text("Put the pivot at the center or on a side of the mesh. The actor stays where it is.");
            });
        });

        section(ui, "General", false, |ui| {
            grid(("gen", id), ui, |ui| {
                ui.label("Hidden in Game");
                ui.checkbox(&mut a.hidden_in_game, "");
                ui.end_row();
                ui.label("Collision").on_hover_text(
                    "Block: solid.  Overlap: trigger volume, things pass through.  None: ignored by physics.",
                );
                egui::ComboBox::from_id_salt(("collision", id)).selected_text(format!("{:?}", a.collision)).show_ui(
                    ui,
                    |ui| {
                        ui.selectable_value(&mut a.collision, Collision::Block, "Block");
                        ui.selectable_value(&mut a.collision, Collision::Overlap, "Overlap");
                        ui.selectable_value(&mut a.collision, Collision::None, "None");
                    },
                );
                ui.end_row();
            });
        });
        }

        if let Some(c) = &mut a.audio {
            let removed = section(ui, "Sound", true, |ui| {
                grid(("audio", id), ui, |ui| {
                    ui.label("Sound").on_hover_text("An .mp3, .ogg, .wav or .flac file in Sounds/. Drag sound files onto the window to import them.");
                    ui.horizontal(|ui| {
                        let shown = c.sound.as_deref().map_or("None", crate::audio::display_name).to_string();
                        egui::ComboBox::from_id_salt(("audio_file", id)).selected_text(shown).width(170.0).show_ui(ui, |ui| {
                            ui.selectable_value(&mut c.sound, None, "None");
                            for s in crate::audio::available() {
                                let name = crate::audio::display_name(&s).to_string();
                                ui.selectable_value(&mut c.sound, Some(s), name);
                            }
                        });
                        preview_button(ui, ("audio_preview", id), c.sound.as_deref(), c.volume, c.pitch);
                    });
                    ui.end_row();
                    ui.label("Volume");
                    ui.add(egui::Slider::new(&mut c.volume, 0.0..=2.0));
                    ui.end_row();
                    ui.label("Pitch").on_hover_text("Playback speed: 0.5 = lower and slower, 2 = higher and faster");
                    ui.add(egui::Slider::new(&mut c.pitch, 0.25..=3.0));
                    ui.end_row();
                    ui.label("Play on Start").on_hover_text("Start playing when the game starts (or the actor is spawned). Off: a script starts it with play_audio().");
                    ui.checkbox(&mut c.autoplay, "");
                    ui.end_row();
                    ui.label("Loop");
                    ui.checkbox(&mut c.looped, "");
                    ui.end_row();
                    ui.label("Fade In").on_hover_text("Seconds to fade in from silence when it starts");
                    ui.add(egui::DragValue::new(&mut c.fade_in).range(0.0..=60.0).speed(0.05).suffix(" s"));
                    ui.end_row();
                    ui.label("Music").on_hover_text(
                        "Play it as the music track: it keeps playing into the next level (load_level), and fades across from any music already playing.\nStop it from a script with stop_music(seconds).",
                    );
                    ui.checkbox(&mut c.music, "");
                    ui.end_row();
                    ui.add_enabled_ui(!c.music, |ui| {
                        ui.label("3D Range").on_hover_text("0: heard the same everywhere. Above 0: loud up close, fading to silence this many meters from the camera, and coming from its side (left or right speaker).")
                    });
                    ui.add_enabled_ui(!c.music, |ui| {
                        ui.add(egui::DragValue::new(&mut c.range).range(0.0..=10000.0).speed(0.2).suffix(" m"))
                    });
                    ui.end_row();
                });
            });
            if removed {
                a.audio = None;
            }
        }

        if let Some(p) = &mut a.particles {
            let removed = section(ui, "Particles", true, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Preset");
                    for pre in crate::particles::ParticlePreset::ALL {
                        if ui.small_button(pre.name()).clicked() {
                            *p = pre.make();
                        }
                    }
                });
                grid(("particles", id), ui, |ui| {
                    ui.label("On").on_hover_text("Scripts: set_particles(false) stops it, emit_particles(30) fires a burst.");
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut p.enabled, "Emitting");
                        ui.checkbox(&mut p.looping, "Keep going");
                        ui.checkbox(&mut p.glow, "Glow").on_hover_text("Bright, adds light where it overlaps (fire, sparks, magic)");
                    });
                    ui.end_row();
                    ui.label("Per Second");
                    drag(ui, &mut p.rate, 0.5, 0.0, 5000.0);
                    ui.end_row();
                    ui.label("Burst").on_hover_text("How many come out at once when play starts");
                    ui.add(egui::DragValue::new(&mut p.burst).range(0..=5000));
                    ui.end_row();
                    ui.label("Lifetime");
                    ui.add(egui::DragValue::new(&mut p.lifetime).range(0.05..=60.0).speed(0.05).suffix(" s"));
                    ui.end_row();
                    ui.label("Speed");
                    drag(ui, &mut p.speed, 0.05, 0.0, 200.0);
                    ui.end_row();
                    ui.label("Direction");
                    vec3_row(ui, &mut p.direction, 0.02);
                    ui.end_row();
                    ui.label("Spread").on_hover_text("0 = straight out, 180 = every direction");
                    ui.add(egui::Slider::new(&mut p.spread, 0.0..=180.0).suffix("°"));
                    ui.end_row();
                    ui.label("Gravity").on_hover_text("Negative floats up like smoke");
                    drag(ui, &mut p.gravity, 0.05, -50.0, 50.0);
                    ui.end_row();
                    ui.label("Drag");
                    drag(ui, &mut p.drag, 0.02, 0.0, 20.0);
                    ui.end_row();
                    ui.label("Wobble");
                    drag(ui, &mut p.wobble, 0.02, 0.0, 10.0);
                    ui.end_row();
                    ui.label("Size");
                    ui.horizontal(|ui| {
                        drag(ui, &mut p.size, 0.01, 0.0, 50.0);
                        ui.label(RichText::new("to").weak());
                        drag(ui, &mut p.end_size, 0.01, 0.0, 50.0);
                    });
                    ui.end_row();
                    ui.label("Streaks").on_hover_text("Stretches each one along its movement (rain)");
                    drag(ui, &mut p.stretch, 0.1, 0.0, 50.0);
                    ui.end_row();
                    ui.label("Color");
                    color_row(ui, &mut p.color);
                    ui.end_row();
                    ui.label("Fades To");
                    color_row(ui, &mut p.end_color);
                    ui.end_row();
                    ui.label("Opacity");
                    slider(ui, &mut p.opacity, 0.0, 1.0);
                    ui.end_row();
                    ui.label("Spawn Area").on_hover_text("Half size of the box they appear in");
                    vec3_row(ui, &mut p.area, 0.05);
                    ui.end_row();
                    ui.label("Max Alive");
                    ui.add(egui::DragValue::new(&mut p.max).range(1..=20000));
                    ui.end_row();
                    ui.label("Follow Actor").on_hover_text("On: they move with the actor. Off: they stay where they were made (a trail).");
                    ui.checkbox(&mut p.local, "");
                    ui.end_row();
                });
            });
            if removed {
                a.particles = None;
            }
        }

        if let Some(t) = &mut a.terrain {
            let brush = &mut self.brush;
            let (size, strength) = (&mut self.brush_size, &mut self.brush_strength);
            let removed = section(ui, "Terrain", true, |ui| {
                ui.label(RichText::new("Size it with Scale (X and Z). Pick a brush, then click and drag on the terrain in the viewport.").weak().small());
                ui.horizontal_wrapped(|ui| {
                    ui.label("Sculpt");
                    if ui.selectable_label(brush.is_none(), "Off").clicked() {
                        *brush = None;
                    }
                    for b in crate::terrain::Brush::ALL {
                        if ui.selectable_label(*brush == Some(b), b.name()).clicked() {
                            *brush = Some(b);
                        }
                    }
                });
                grid(("terrain", id), ui, |ui| {
                    ui.label("Brush Size");
                    ui.add(egui::DragValue::new(size).range(0.5..=200.0).speed(0.1).suffix(" m"));
                    ui.end_row();
                    ui.label("Brush Strength");
                    slider(ui, strength, 0.02, 2.0);
                    ui.end_row();
                    ui.label("Hills");
                    drag(ui, &mut t.hills, 0.1, 0.0, 200.0);
                    ui.end_row();
                    ui.label("Bumpiness");
                    slider(ui, &mut t.bumps, 0.0, 2.0);
                    ui.end_row();
                    ui.label("Flat Middle").on_hover_text("Keeps the center flat so there's room to build");
                    slider(ui, &mut t.flat_middle, 0.0, 0.5);
                    ui.end_row();
                    ui.label("Seed");
                    ui.add(egui::DragValue::new(&mut t.seed));
                    ui.end_row();
                    ui.label("Detail").on_hover_text("Grid points per side. More = smoother but slower. Changing it rebuilds the hills.");
                    let mut res = t.resolution;
                    if ui.add(egui::DragValue::new(&mut res).range(16..=256)).changed() {
                        t.resolution = res;
                        t.generate();
                    }
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    if ui.button("⟳ Make Hills").on_hover_text("Rebuilds the whole terrain from Hills, Bumpiness, Flat Middle and Seed. Sculpting is lost.").clicked() {
                        t.generate();
                    }
                    if ui.button("New Seed").clicked() {
                        t.seed = t.seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) % 100_000;
                        t.generate();
                    }
                    if ui.button("Flatten All").clicked() {
                        t.flatten();
                    }
                });
            });
            if removed {
                a.terrain = None;
                self.brush = None;
            }
        }

        if let Some(p) = &mut a.probe {
            let removed = section(ui, "Reflection Probe", true, |ui| {
                ui.label(RichText::new("Takes a 360° picture of the level here. Shiny and metal things nearby reflect it instead of the sky, when the camera is inside its radius.").weak().small());
                grid(("probe", id), ui, |ui| {
                    ui.label("Radius");
                    ui.add(egui::DragValue::new(&mut p.radius).range(0.5..=10000.0).speed(0.2).suffix(" m"));
                    ui.end_row();
                    ui.label("Quality");
                    egui::ComboBox::from_id_salt(("probe_res", id)).selected_text(format!("{} px", p.resolution)).show_ui(ui, |ui| {
                        for r in [64u32, 128, 256, 512] {
                            ui.selectable_value(&mut p.resolution, r, format!("{r} px"));
                        }
                    });
                    ui.end_row();
                    ui.label("Refresh").on_hover_text("0: takes the picture once (and again when moved). Above 0: retakes it this often, for things that move. Slower.");
                    ui.add(egui::DragValue::new(&mut p.refresh).range(0.0..=60.0).speed(0.05).suffix(" s"));
                    ui.end_row();
                });
            });
            if removed {
                a.probe = None;
            }
        }

        if let Some(u) = &mut a.ui {
            use crate::ui_actor::{Anchor, UiKind};
            let removed = section(ui, &format!("UI {}", u.kind.name()), true, |ui| {
                ui.label(RichText::new("Drag it in the viewport to move it. Sizes are pixels on a 1080p screen and scale with the window.").weak().small());
                grid(("ui", id), ui, |ui| {
                    ui.label("Type");
                    ui.horizontal(|ui| {
                        for k in UiKind::ALL {
                            ui.selectable_value(&mut u.kind, k, k.name());
                        }
                    });
                    ui.end_row();
                    if u.kind.has_text() {
                        ui.label("Text").on_hover_text("Scripts can change it: set_text(\"Score: \" + score())");
                        ui.add(egui::TextEdit::multiline(&mut u.text).desired_rows(2).desired_width(f32::INFINITY));
                        ui.end_row();
                        ui.label("Font Size");
                        drag(ui, &mut u.font_size, 0.5, 4.0, 400.0);
                        ui.end_row();
                        ui.label("Shadow");
                        ui.checkbox(&mut u.shadow, "");
                        ui.end_row();
                    }
                    if u.kind.is_widget() {
                        ui.label(if u.kind == UiKind::Checkbox { "Checked" } else { "Value" }).on_hover_text("Scripts read it with ui_value(find(\"Name\")) and change it with set_ui_value.");
                        if u.kind == UiKind::Checkbox {
                            let mut on = u.value >= 0.5;
                            if ui.checkbox(&mut on, "").changed() {
                                u.value = if on { 1.0 } else { 0.0 };
                            }
                        } else {
                            ui.add(egui::Slider::new(&mut u.value, 0.0..=1.0));
                        }
                        ui.end_row();
                    }
                    if u.kind == UiKind::Image {
                        ui.label("Image");
                        let shown = u.image.as_deref().map_or("Choose...", crate::texture::display_name).to_string();
                        egui::ComboBox::from_id_salt(("ui_image", id)).selected_text(shown).width(150.0).show_ui(ui, |ui| {
                            ui.selectable_value(&mut u.image, None, "None");
                            for t in crate::texture::available() {
                                let name = crate::texture::display_name(&t).to_string();
                                ui.selectable_value(&mut u.image, Some(t), name);
                            }
                        });
                        ui.end_row();
                        ui.label("Tiling").on_hover_text(
                            "Repeat the image instead of stretching it.\nX only: copies as tall as the box, repeated across. Y only: as wide as the box, repeated down.\nBoth: copies at the image's own size.",
                        );
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut u.tile_x, "X");
                            ui.checkbox(&mut u.tile_y, "Y");
                        });
                        ui.end_row();
                        ui.label("Flip").on_hover_text("X: mirror left-right. Y: upside down.");
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut u.flip_x, "X");
                            ui.checkbox(&mut u.flip_y, "Y");
                        });
                        ui.end_row();
                        ui.label("Blur").on_hover_text(
                            "Gaussian blur, in pixels. The blur spreads past the picture's edges.\nFor a glow: a copy of the picture behind it, tinted, blurred, with Blend: Add.",
                        );
                        ui.add(egui::Slider::new(&mut u.blur, 0.0..=100.0).suffix(" px").clamping(egui::SliderClamping::Never));
                        ui.end_row();
                        ui.label("Velocity").on_hover_text("Scrolls the image: pixels per second (x right, y down). Use with tiling for moving backgrounds.");
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("X").color(Color32::from_rgb(230, 90, 90)));
                            drag(ui, &mut u.velocity.x, 1.0, -10000.0, 10000.0);
                            ui.label(RichText::new("Y").color(Color32::from_rgb(110, 200, 90)));
                            drag(ui, &mut u.velocity.y, 1.0, -10000.0, 10000.0);
                        });
                        ui.end_row();
                    }
                    if u.kind != UiKind::Text {
                        ui.label("Size");
                        ui.horizontal(|ui| {
                            let (w0, h0) = (u.size.x, u.size.y);
                            ui.label(RichText::new("W").weak());
                            drag(ui, &mut u.size.x, 1.0, 1.0, 7680.0);
                            ui.label(RichText::new("H").weak());
                            drag(ui, &mut u.size.y, 1.0, 1.0, 4320.0);
                            if u.lock_aspect && w0 > 0.0 && h0 > 0.0 {
                                if u.size.x != w0 {
                                    u.size.y = (u.size.x * h0 / w0).max(1.0);
                                } else if u.size.y != h0 {
                                    u.size.x = (u.size.y * w0 / h0).max(1.0);
                                }
                            }
                            let (icon, tip) = if u.lock_aspect {
                                ("🔒", "Aspect ratio locked: W and H change together. Click to unlock.")
                            } else {
                                ("🔓", "Lock the aspect ratio, so W and H change together")
                            };
                            if ui.add(egui::Button::new(icon).selected(u.lock_aspect).small()).on_hover_text(tip).clicked() {
                                u.lock_aspect = !u.lock_aspect;
                            }
                            if u.kind == UiKind::Image {
                                let tex = u.image.as_deref().filter(|i| !i.trim().is_empty()).and_then(|i| crate::hud::image_texture(ui.ctx(), i));
                                if let Some(tex) = tex {
                                    let [tw, th] = tex.size();
                                    let (tw, th) = (tw as f32, th as f32);
                                    let r = ui.small_button("Fit").on_hover_text(format!(
                                        "Match the picture's shape ({tw}×{th}): keeps the width, sets the height.\nRight-click: use the picture's own size."
                                    ));
                                    if r.clicked() {
                                        u.size.y = (u.size.x * th / tw).max(1.0);
                                    }
                                    if r.secondary_clicked() {
                                        u.size = Vec2::new(tw, th);
                                    }
                                }
                            }
                        });
                        ui.end_row();
                    }
                    if matches!(u.kind, UiKind::Panel | UiKind::Button | UiKind::Slider) {
                        ui.label("Corner Radius");
                        drag(ui, &mut u.corner_radius, 0.5, 0.0, 500.0);
                        ui.end_row();
                    }
                    ui.label(if u.kind == UiKind::Image { "Tint" } else { "Color" });
                    color_row(ui, &mut u.color);
                    ui.end_row();
                    ui.label("Opacity");
                    slider(ui, &mut u.opacity, 0.0, 1.0);
                    ui.end_row();
                    if u.kind != UiKind::Text {
                        use crate::ui_blend::BlendMode;
                        ui.label("Blend").on_hover_text("How it mixes with what's behind it");
                        egui::ComboBox::from_id_salt(("ui_blend", id)).selected_text(u.blend.name()).show_ui(ui, |ui| {
                            for m in BlendMode::ALL {
                                ui.selectable_value(&mut u.blend, m, m.name()).on_hover_text(m.description());
                            }
                        })
                        .response
                        .on_hover_text(u.blend.description());
                        ui.end_row();
                    }
                    ui.label("Anchor").on_hover_text("The spot on the screen it's pinned to: it stays there at any window size");
                    egui::Grid::new(("ui_anchor", id)).spacing([2.0, 2.0]).show(ui, |ui| {
                        for (i, an) in Anchor::ALL.iter().enumerate() {
                            let on = u.anchor == *an;
                            let dot = if on { "⚫" } else { "○" };
                            if ui.add(egui::Button::new(dot).selected(on).min_size(egui::vec2(22.0, 18.0))).on_hover_text(an.name()).clicked() && !on {
                                u.anchor = *an;
                                u.offset = Vec2::ZERO;
                            }
                            if i % 3 == 2 {
                                ui.end_row();
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Offset").on_hover_text("Pixels from the anchor (x right, y down)");
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("X").color(Color32::from_rgb(230, 90, 90)));
                        drag(ui, &mut u.offset.x, 1.0, -7680.0, 7680.0);
                        ui.label(RichText::new("Y").color(Color32::from_rgb(110, 200, 90)));
                        drag(ui, &mut u.offset.y, 1.0, -4320.0, 4320.0);
                    });
                    ui.end_row();
                    ui.label("Angle").on_hover_text("Turns it clockwise around its center, in degrees");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut u.angle).speed(1.0).suffix("°"));
                        if u.angle != 0.0 && ui.small_button("Reset").clicked() {
                            u.angle = 0.0;
                        }
                    });
                    ui.end_row();
                    let n = ui_order.len();
                    let at = ui_order.iter().position(|(i, ..)| *i == id).unwrap_or(0);
                    let back = n.saturating_sub(1);
                    ui.label("Order").on_hover_text("What's drawn on top of what. Also: drag the names in the list below.");
                    ui.horizontal(|ui| {
                        let place = back - at.min(back);
                        if ui.add_enabled(at > 0, egui::Button::new("⏫").small()).on_hover_text("Bring to Front").clicked() {
                            reorder = Some((id, back));
                        }
                        if ui.add_enabled(at > 0, egui::Button::new("⬆").small()).on_hover_text("Bring Forward").clicked() {
                            reorder = Some((id, place + 1));
                        }
                        if ui.add_enabled(at < back, egui::Button::new("⬇").small()).on_hover_text("Send Backward").clicked() {
                            reorder = Some((id, place.saturating_sub(1)));
                        }
                        if ui.add_enabled(at < back, egui::Button::new("⏬").small()).on_hover_text("Send to Back").clicked() {
                            reorder = Some((id, 0));
                        }
                        ui.label(RichText::new(format!("{} of {n}", at + 1)).weak()).on_hover_text("1 = on top");
                    });
                    ui.end_row();
                    ui.label("Hidden at Start").on_hover_text("Hidden until a script calls show()");
                    ui.checkbox(&mut a.hidden_in_game, "");
                    ui.end_row();
                    ui.label("Show in Editor").on_hover_text("Off: only shows while playing (it's still in the Outliner)");
                    ui.checkbox(&mut u.show_in_editor, "");
                    ui.end_row();
                });
                if ui_order.len() > 1 {
                    egui::CollapsingHeader::new("Drawing Order").id_salt(("ui_order", id)).default_open(true).show(ui, |ui| {
                        ui.label(RichText::new("Top of the list is drawn on top. Drag names to reorder; click one to select it.").weak().small());
                        let n = ui_order.len();
                        for (row, (other, name, kind)) in ui_order.iter().enumerate() {
                            let icon = match *kind {
                                "Text" => "🔤",
                                "Image" => "🖼",
                                _ => "☐",
                            };
                            let r = ui
                                .dnd_drag_source(egui::Id::new(("ui_order_row", *other)), row, |ui| {
                                    ui.add(egui::Button::selectable(*other == id, format!("☰ {icon} {name}")).min_size(egui::vec2(ui.available_width(), 0.0)))
                                })
                                .response;
                            if let Some(from) = r.dnd_hover_payload::<usize>() {
                                let y = if *from > row { r.rect.top() } else { r.rect.bottom() };
                                ui.painter().hline(r.rect.x_range(), y, egui::Stroke::new(2.0f32, ui.visuals().selection.stroke.color));
                            }
                            if let Some(from) = r.dnd_release_payload::<usize>() {
                                if *from != row {
                                    reorder = Some((ui_order[*from].0, n - 1 - row));
                                }
                            }
                            if r.clicked() && *other != id {
                                select = Some(*other);
                            }
                        }
                    });
                }
            });
            if removed {
                a.ui = None;
            }
        }

        if let Some(m) = &mut a.mesh {
            let removed = section(ui, "Mesh", true, |ui| {
                grid(("mesh", id), ui, |ui| {
                    ui.label("Shape");
                    match &m.model {
                        Some(model) => {
                            ui.label(format!("Custom mesh · {} faces", model.faces.len()));
                        }
                        None => {
                            egui::ComboBox::from_id_salt(("shape", id)).selected_text(m.shape.name()).show_ui(ui, |ui| {
                                for s in Shape::ALL {
                                    ui.selectable_value(&mut m.shape, s, s.name());
                                }
                            });
                        }
                    }
                    ui.end_row();
                    ui.label("Texture").on_hover_text(format!(
                        "An image, or a folder of PBR maps (Color, Normal, Roughness, Metallic, AO).\n\
                         Put them in {}/ to see them here.",
                        crate::texture::TEXTURE_DIR
                    ));
                    ui.horizontal(|ui| {
                        let current = m.texture.as_deref().map_or("None", crate::texture::display_name).to_string();
                        let before = m.texture.clone();
                        egui::ComboBox::from_id_salt(("texture", id)).selected_text(current).width(130.0).show_ui(
                            ui,
                            |ui| {
                                ui.selectable_value(&mut m.texture, None, "None");
                                let found = crate::texture::available();
                                if found.is_empty() {
                                    ui.label(
                                        RichText::new(format!("No textures in {}/", crate::texture::TEXTURE_DIR)).weak(),
                                    );
                                }
                                for t in found {
                                    let name = crate::texture::display_name(&t).to_string();
                                    ui.selectable_value(&mut m.texture, Some(t), name);
                                }
                            },
                        );
                        if before.is_none() && m.texture.is_some() {
                            m.color = Color::WHITE;
                        }
                        if ui.small_button("⟳").on_hover_text("Reload textures from disk").clicked() {
                            reload = true;
                        }
                    });
                    ui.end_row();
                    let textured = m.texture.is_some() || m.model.as_ref().is_some_and(|md| md.faces.iter().any(|f| f.texture.is_some()));
                    if textured {
                        ui.label("Texture Strength").on_hover_text("How much the texture shows.\n1 = the full texture, 0 = just the plain Color, Metallic and Roughness below.\nAlso fades the texture's bumps and baked shadows.");
                        slider(ui, &mut m.texture_strength, 0.0, 1.0);
                        ui.end_row();
                    }
                    let maps = m.texture.as_deref().and_then(|t| crate::texture::find_maps(t).ok());
                    if m.texture.is_some() {
                        ui.label("Texture Size").on_hover_text("Meters covered by one copy of the texture");
                        ui.horizontal(|ui| {
                            drag(ui, &mut m.texture_size, 0.05, 0.05, 1000.0);
                            ui.label(RichText::new("m").weak());
                        });
                        ui.end_row();
                        ui.label("Texture Offset").on_hover_text("Slides the texture along X and Y, in copies of it (0.5 = half a copy)");
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("X").color(Color32::from_rgb(230, 90, 90)));
                            drag(ui, &mut m.texture_offset.x, 0.01, -1000.0, 1000.0);
                            ui.label(RichText::new("Y").color(Color32::from_rgb(110, 200, 90)));
                            drag(ui, &mut m.texture_offset.y, 0.01, -1000.0, 1000.0);
                            if m.texture_offset != Vec2::ZERO && ui.small_button("Reset").clicked() {
                                m.texture_offset = Vec2::ZERO;
                            }
                        });
                        ui.end_row();
                        if maps.is_none() {
                            ui.label("");
                            ui.label(RichText::new("⚠ Texture not found").color(Color32::from_rgb(255, 150, 80)));
                            ui.end_row();
                        }
                    }
                    let packed = maps.as_ref().is_some_and(|s| s.packed.is_some());
                    let metal_map = packed || maps.as_ref().is_some_and(|s| s.metallic.is_some());
                    let rough_map = packed || maps.as_ref().is_some_and(|s| s.roughness.is_some());
                    ui.label(if m.texture.is_some() { "Tint" } else { "Color" });
                    color_row(ui, &mut m.color);
                    ui.end_row();
                    ui.label("Metallic");
                    if metal_map && m.texture_strength >= 0.999 {
                        ui.label(RichText::new("from texture").weak());
                    } else {
                        slider(ui, &mut m.metallic, 0.0, 1.0);
                    }
                    ui.end_row();
                    ui.label("Roughness");
                    if rough_map && m.texture_strength >= 0.999 {
                        ui.label(RichText::new("from texture").weak());
                    } else {
                        slider(ui, &mut m.roughness, 0.0, 1.0);
                    }
                    ui.end_row();
                    ui.label("Glow");
                    slider(ui, &mut m.glow, 0.0, 1.0);
                    ui.end_row();
                    ui.label("Opacity").on_hover_text("Below 1 the mesh is see-through, like glass or water.\nSee-through meshes cast no shadows and show their inside walls.");
                    slider(ui, &mut m.opacity, 0.0, 1.0);
                    ui.end_row();
                    ui.label("Glass Shine").on_hover_text("Glass look: edges seen at a glancing angle turn bright and solid,\nand thin streaks of reflected light run along curved surfaces.\nBest with low Opacity and low Roughness. 0 = off.");
                    slider(ui, &mut m.glass, 0.0, 2.0);
                    ui.end_row();
                    ui.label("Inside Tint").on_hover_text("When the camera is inside this mesh, everything looks tinted\nby its color and murky, with a watery wobble (like being underwater).\nNeeds Post Processing (World Settings). 0 = off.");
                    slider(ui, &mut m.inside_tint, 0.0, 1.0);
                    ui.end_row();
                    ui.label("Liquid").on_hover_text("Fills this shape with realistic liquid instead of drawing a surface:\nlight bends through it, it gets deeper in color the thicker it is,\nthe top ripples and reflects, and light shafts and specks drift inside.\nColor = what the liquid lets through. Higher = murkier. Works for Cube, Cylinder and Sphere.\nNeeds Post Processing (World Settings); without it, it shows as a see-through mesh. 0 = off.");
                    slider(ui, &mut m.liquid, 0.0, 3.0);
                    ui.end_row();
                    ui.label("Draw Distance").on_hover_text("While playing, the mesh isn't drawn farther than this from the camera. Saves time in big levels. 0 = always drawn.\nRound shapes also switch to a simpler mesh by themselves when they're small on screen.");
                    ui.add(egui::DragValue::new(&mut m.draw_distance).range(0.0..=100000.0).speed(0.5).suffix(" m"));
                    ui.end_row();
                });
                ui.horizontal_wrapped(|ui| {
                    let label = if modeling_this { "✔ Done Modeling (Tab)" } else { "✏ Edit Mesh (Tab)" };
                    if ui.button(label).on_hover_text("Modeling mode: move points and faces, extrude, inset...").clicked() {
                        toggle_modeling = true;
                    }
                    if m.model.is_some() {
                        if ui.button("Save as Model").on_hover_text(format!("Save to {}/ to reuse it (Content tab)", crate::model::MODEL_DIR)).clicked() {
                            save_model = true;
                        }
                        if ui.button("Back to Shape").on_hover_text("Throw away the custom mesh").clicked() {
                            m.model = None;
                            revert = true;
                        }
                    }
                });
            });
            if removed {
                a.mesh = None;
            }
        }

        let mesh_offset = a.mesh.as_ref().map_or(Vec2::ZERO, |m| m.texture_offset);
        if let Some(model) = a.mesh.as_mut().and_then(|m| m.model.as_mut()) {
            let faces: Vec<usize> = sel_faces.iter().copied().filter(|f| *f < model.faces.len()).collect();
            if !faces.is_empty() {
                section(ui, &format!("Selected Faces ({})", faces.len()), false, |ui| {
                    let first = model.faces[faces[0]].clone();
                    grid(("faces", id), ui, |ui| {
                        ui.label("Texture").on_hover_text("Overrides the mesh's texture on these faces");
                        let mut tex = first.texture.clone();
                        let shown = tex.as_deref().map_or("Same as mesh", crate::texture::display_name).to_string();
                        egui::ComboBox::from_id_salt(("face_tex", id)).selected_text(shown).width(140.0).show_ui(ui, |ui| {
                            ui.selectable_value(&mut tex, None, "Same as mesh");
                            for t in crate::texture::available() {
                                let name = crate::texture::display_name(&t).to_string();
                                ui.selectable_value(&mut tex, Some(t), name);
                            }
                        });
                        if tex != first.texture {
                            for f in &faces {
                                model.faces[*f].texture = tex.clone();
                            }
                        }
                        ui.end_row();
                        ui.label("Own Color");
                        let mut own = first.color.is_some();
                        let mut c = first.color.unwrap_or(Color::WHITE);
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut own, "");
                            if own {
                                color_row(ui, &mut c);
                            }
                        });
                        let new = own.then_some(c);
                        if new != first.color {
                            for f in &faces {
                                model.faces[*f].color = new;
                            }
                        }
                        ui.end_row();
                        ui.label("Own Offset").on_hover_text(
                            "Slides the texture on these faces along X and Y, in copies of it (0.5 = half a copy).\nOff: they use the mesh's Texture Offset.",
                        );
                        let mut own = first.uv_offset.is_some();
                        let mut o = first.uv_offset.unwrap_or(mesh_offset);
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut own, "");
                            if own {
                                ui.label(RichText::new("X").color(Color32::from_rgb(230, 90, 90)));
                                drag(ui, &mut o.x, 0.01, -1000.0, 1000.0);
                                ui.label(RichText::new("Y").color(Color32::from_rgb(110, 200, 90)));
                                drag(ui, &mut o.y, 0.01, -1000.0, 1000.0);
                            }
                        });
                        let new = own.then_some(o);
                        if new != first.uv_offset {
                            for f in &faces {
                                model.faces[*f].uv_offset = new;
                            }
                        }
                        ui.end_row();
                    });
                });
            }
        }

        if let Some(l) = &mut a.light {
            let removed = section(ui, "Light", true, |ui| {
                grid(("light", id), ui, |ui| {
                    ui.label("Type");
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut l.kind, LightKind::Sun, "☀ Sun");
                        ui.selectable_value(&mut l.kind, LightKind::Point, "💡 Point");
                    });
                    ui.end_row();
                    ui.label("Color");
                    color_row(ui, &mut l.color);
                    ui.end_row();
                    ui.label("Intensity");
                    slider(ui, &mut l.intensity, 0.0, 10.0);
                    ui.end_row();
                    if l.kind == LightKind::Point {
                        ui.label("Range (m)");
                        drag(ui, &mut l.range, 0.1, 0.1, 500.0);
                        ui.end_row();
                    }
                    ui.label("Shadows").on_hover_text(if l.kind == LightKind::Point {
                        "Things block this light and cast shadows in every direction.\nUp to 4 point lights cast shadows at once; each costs some speed.\nA mesh the light sits inside (like a bulb) is ignored."
                    } else {
                        "Things block the sun and cast shadows."
                    });
                    ui.checkbox(&mut l.shadows, "");
                    ui.end_row();
                });
                if l.kind == LightKind::Sun {
                    ui.label(RichText::new("Aim the sun with Rotation (pitch -90 = straight down).").weak().small());
                }
            });
            if removed {
                a.light = None;
            }
        }

        if let Some(p) = &mut a.physics {
            let removed = section(ui, "Physics", true, |ui| {
                grid(("phys", id), ui, |ui| {
                    ui.label("Simulate").on_hover_text("Off = only moves when behaviors or scripts move it.");
                    ui.checkbox(&mut p.simulate, "");
                    ui.end_row();
                    ui.label("Mass");
                    drag(ui, &mut p.mass, 0.05, 0.01, 10000.0);
                    ui.end_row();
                    ui.label("Gravity Scale");
                    drag(ui, &mut p.gravity_scale, 0.02, -10.0, 10.0);
                    ui.end_row();
                    ui.label("Bounciness");
                    slider(ui, &mut p.bounciness, 0.0, 1.0);
                    ui.end_row();
                    ui.label("Friction");
                    slider(ui, &mut p.friction, 0.0, 1.0);
                    ui.end_row();
                    ui.label("Start Velocity");
                    vec3_row(ui, &mut p.velocity, 0.1);
                    ui.end_row();
                });
            });
            if removed {
                a.physics = None;
            }
        }

        super::animation::rig_ui(ui, a, &mut self.anim);
        super::animation::animation_ui(ui, a, &mut self.anim);

        if let Some(c) = &mut a.camera {
            let removed = section(ui, "Camera", true, |ui| {
                grid(("cam", id), ui, |ui| {
                    ui.label("Mode");
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut c.mode, CameraMode::ThirdPerson, "Third Person");
                        ui.selectable_value(&mut c.mode, CameraMode::Attached, "Attached");
                    });
                    ui.end_row();
                    ui.label("Field of View");
                    slider(ui, &mut c.fov, 20.0, 120.0);
                    ui.end_row();
                    ui.label("Lock Camera");
                    ui.checkbox(&mut c.locked, "Player can't move the camera or walk")
                        .on_hover_text("Turns off mouse look, zoom and Player Movement (walk, jump, crouch, sprint) while playing.\nThe view follows the actor's own rotation, so scripts and animations can still turn and move it.");
                    ui.end_row();
                    ui.label("Hide Crosshair");
                    ui.checkbox(&mut c.hide_crosshair, "No crosshair for this camera")
                        .on_hover_text("Hides the crosshair from World Settings while looking through this camera.");
                    ui.end_row();
                    if c.mode == CameraMode::ThirdPerson {
                        ui.label("Distance");
                        drag(ui, &mut c.distance, 0.05, 0.5, 100.0);
                        ui.end_row();
                        ui.label("Height");
                        drag(ui, &mut c.height, 0.05, -10.0, 10.0);
                        ui.end_row();
                    } else {
                        ui.label("");
                        ui.label(RichText::new("First person: sees from eye level (near the top of the actor). The mouse looks around; walking never turns the view.").weak().small());
                        ui.end_row();
                    }
                });
                if c.mode == CameraMode::Attached {
                    head_bob_ui(ui, &mut c.head_bob, id);
                }
                ui.label(RichText::new("While playing, the game looks through this camera.").weak().small());
            });
            if removed {
                a.camera = None;
            }
        }

        let mut remove_behavior = None;
        for (i, b) in a.behaviors.iter_mut().enumerate() {
            let title = format!("⚙ {}", b.name());
            let removed = section(ui, &title, true, |ui| {
                ui.label(RichText::new(b.description()).weak().small());
                grid(("beh", id, i), ui, |ui| behavior_ui(ui, b, &prefabs, (id, i)));
            });
            if removed {
                remove_behavior = Some(i);
            }
        }
        if let Some(i) = remove_behavior {
            a.behaviors.remove(i);
        }

        let mut remove_script = None;
        for (i, name) in a.scripts.iter().enumerate() {
            let known = scripts.contains(name);
            let removed = section(ui, &format!("📜 Script: {name}"), true, |ui| {
                ui.horizontal(|ui| {
                    if ui.small_button("✏ Edit").on_hover_text("Open it in the Script Editor").clicked() {
                        edit_script = Some(name.clone());
                    }
                    if !known {
                        ui.label(RichText::new(format!("Missing: no file {}", crate::rhai_script::file(name).display())).color(Color32::from_rgb(255, 180, 80)).small());
                    } else {
                        ui.label(RichText::new(if crate::rhai_script::file(name).is_file() { "Scripts/ file" } else { "Rust script (built in)" }).weak().small());
                    }
                });
            });
            if removed {
                remove_script = Some(i);
            }
        }
        if let Some(i) = remove_script {
            a.scripts.remove(i);
        }

        if !a.vars.is_empty() {
            let mut remove_var = None;
            section(ui, "Variables", false, |ui| {
                ui.label(RichText::new("Read in scripts with ctx.var(\"name\", default).").weak().small());
                grid(("vars", id), ui, |ui| {
                    for (k, v) in a.vars.iter_mut() {
                        ui.label(k);
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(v).speed(0.05).max_decimals(3));
                            if ui.small_button("✖").clicked() {
                                remove_var = Some(k.clone());
                            }
                        });
                        ui.end_row();
                    }
                });
            });
            if let Some(k) = remove_var {
                a.vars.remove(&k);
            }
        }

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.menu_button("➕ Component", |ui| {
                if a.mesh.is_none() && ui.button("Mesh").clicked() {
                    a.mesh = Some(MeshComponent::default());
                    ui.close();
                }
                if a.light.is_none() && ui.button("Light").clicked() {
                    a.light = Some(LightComponent::default());
                    ui.close();
                }
                if a.physics.is_none() && ui.button("Physics").clicked() {
                    a.physics = Some(PhysicsComponent::default());
                    ui.close();
                }
                if a.audio.is_none() && ui.button("Sound").clicked() {
                    a.audio = Some(crate::audio::AudioComponent::default());
                    ui.close();
                }
                if a.particles.is_none() && ui.button("Particles").on_hover_text("Smoke, fire, sparks, rain...").clicked() {
                    a.particles = Some(Default::default());
                    ui.close();
                }
                if a.probe.is_none() && ui.button("Reflection Probe").clicked() {
                    a.probe = Some(Default::default());
                    ui.close();
                }
                if a.camera.is_none() && ui.button("Camera").clicked() {
                    a.camera = Some(CameraComponent::default());
                    ui.close();
                }
                if a.animation.is_none() && ui.button("Animation").on_hover_text("Keyframed clips for this actor").clicked() {
                    a.animation = Some(Default::default());
                    self.anim.open = true;
                    ui.close();
                }
                if a.mesh.is_some() && super::animation::rig_of(a).is_none() && ui.button("Rig (Bones)").on_hover_text("Bones that bend this mesh. A basic shape becomes an editable mesh.").clicked() {
                    super::animation::add_rig(a);
                    ui.close();
                }
            });
            ui.menu_button("➕ Behavior", |ui| {
                for b in Behavior::all_defaults() {
                    if ui.button(b.name()).on_hover_text(b.description()).clicked() {
                        a.behaviors.push(b);
                        ui.close();
                    }
                }
            });
            ui.menu_button("➕ Script", |ui| {
                if ui.button("📝 New Script...").on_hover_text("Name it, and RustEZ makes the script file and attaches it").clicked() {
                    new_script = true;
                    ui.close();
                }
                if !scripts.is_empty() {
                    ui.separator();
                }
                for s in &scripts {
                    if ui.button(s).clicked() {
                        a.scripts.push(s.clone());
                        ui.close();
                    }
                }
            });
            ui.menu_button("➕ Variable", |ui| {
                let key = ui.id().with("new_var");
                let mut name = ui.data_mut(|d| d.get_temp::<String>(key)).unwrap_or_default();
                ui.text_edit_singleline(&mut name);
                ui.data_mut(|d| d.insert_temp(key, name.clone()));
                if ui.button("Add").clicked() && !name.trim().is_empty() {
                    a.vars.insert(name.trim().to_string(), 0.0);
                    ui.data_mut(|d| d.remove::<String>(key));
                    ui.close();
                }
            });
        });

        if fingerprint(&self.world.actors[idx]) != fp {
            let before = self.details_before.take().unwrap().2;
            self.after_edit(|lvl| {
                if let Some(slot) = lvl.actors.iter_mut().find(|x| x.id == before.id) {
                    *slot = before.clone();
                }
            });
        }
        if let Some((which, to)) = reorder {
            self.checkpoint();
            crate::ui_actor::move_to(&mut self.world, which, to);
            self.dirty = true;
        }
        if let Some(other) = select {
            self.selected = Some(other);
        }
        if reload {
            self.reload_textures = true;
        }
        if revert {
            self.modeling = None;
        }
        if toggle_modeling {
            if modeling_this { self.stop_modeling() } else { self.selected = Some(id); self.start_modeling() }
        }
        if save_model {
            self.save_model(id);
        }
        if let Some(n) = edit_script {
            self.edit_script(Some(&n));
        }
        if new_script {
            self.new_script = Some((String::new(), Some(id)));
        }
        if duplicate && !self.playing() {
            self.duplicate_selected();
        }
        if delete && !self.playing() {
            self.delete_selected();
        }
    }
}

fn behavior_ui(ui: &mut egui::Ui, b: &mut Behavior, prefabs: &[String], salt: (ActorId, usize)) {
    match b {
        Behavior::Rotate { speed } => {
            ui.label("Speed (°/s)");
            vec3_row(ui, speed, 1.0);
            ui.end_row();
        }
        Behavior::Bob { height, speed } => {
            ui.label("Height");
            drag(ui, height, 0.01, 0.0, 100.0);
            ui.end_row();
            ui.label("Speed");
            drag(ui, speed, 0.05, 0.0, 100.0);
            ui.end_row();
        }
        Behavior::MoveBackAndForth { offset, seconds } => {
            ui.label("Offset");
            vec3_row(ui, offset, 0.05);
            ui.end_row();
            ui.label("Seconds");
            drag(ui, seconds, 0.05, 0.05, 600.0);
            ui.end_row();
        }
        Behavior::PlayerMovement { speed, jump, sprint, crouch } => {
            ui.label("Speed");
            drag(ui, speed, 0.05, 0.0, 100.0);
            ui.end_row();
            ui.label("Jump");
            drag(ui, jump, 0.05, 0.0, 100.0);
            ui.end_row();
            ui.label("Sprint (Shift)").on_hover_text("Speed multiplier while holding Shift.");
            ui.add(egui::DragValue::new(sprint).speed(0.01).range(1.0..=5.0).prefix("x "));
            ui.end_row();
            ui.label("Crouch (Ctrl/C)").on_hover_text("Speed multiplier while crouching.");
            ui.add(egui::DragValue::new(crouch).speed(0.01).range(0.05..=1.0).prefix("x "));
            ui.end_row();
        }
        Behavior::FollowPlayer { speed, range, pathfind } => {
            ui.label("Speed");
            drag(ui, speed, 0.05, 0.0, 100.0);
            ui.end_row();
            ui.label("Range");
            drag(ui, range, 0.1, 0.0, 1000.0);
            ui.end_row();
            ui.label("Find Path").on_hover_text("Walks around walls and up small steps instead of straight at the player.");
            ui.checkbox(pathfind, "Walk around walls");
            ui.end_row();
        }
        Behavior::Pickup { points } => {
            ui.label("Points");
            ui.add(egui::DragValue::new(points).speed(0.1));
            ui.end_row();
        }
        Behavior::Hazard => {}
        Behavior::Goal { message, next_level } => {
            ui.label("Message");
            ui.text_edit_singleline(message);
            ui.end_row();
            ui.label("Next Level");
            let shown = if next_level.is_empty() { "(none: stay here)".to_string() } else { next_level.clone() };
            egui::ComboBox::from_id_salt(("next_level", salt))
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    ui.selectable_value(next_level, String::new(), "(none: stay here)");
                    for l in super::find_levels() {
                        let label = l.clone();
                        ui.selectable_value(next_level, l, label);
                    }
                });
            ui.end_row();
        }
        Behavior::JumpPad { strength } => {
            ui.label("Strength");
            drag(ui, strength, 0.1, 0.0, 200.0);
            ui.end_row();
        }
        Behavior::Spawner { prefab, interval, max } => {
            ui.label("Prefab / Actor");
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt(("spawn_prefab", salt)).width(110.0).selected_text(prefab.as_str()).show_ui(
                    ui,
                    |ui| {
                        for p in prefabs {
                            ui.selectable_value(prefab, p.clone(), p);
                        }
                    },
                );
            });
            ui.end_row();
            ui.label("");
            ui.add(egui::TextEdit::singleline(prefab).hint_text("or an actor's name"));
            ui.end_row();
            ui.label("Interval (s)");
            drag(ui, interval, 0.05, 0.05, 600.0);
            ui.end_row();
            ui.label("Max");
            ui.add(egui::DragValue::new(max).speed(0.2).range(0..=10000));
            ui.end_row();
        }
        Behavior::Lifetime { seconds } => {
            ui.label("Seconds");
            drag(ui, seconds, 0.05, 0.0, 6000.0);
            ui.end_row();
        }
        Behavior::HoldInView { offset } => {
            ui.label("Offset");
            vec3_row(ui, offset, 0.01);
            ui.end_row();
        }
    }
}

fn head_bob_ui(ui: &mut egui::Ui, bob: &mut HeadBob, id: ActorId) {
    ui.add_space(4.0);
    ui.checkbox(&mut bob.enabled, "Head Bob").on_hover_text("The view moves with your steps while walking, sprinting and crouching.");
    ui.add_enabled_ui(bob.enabled, |ui| {
        egui::Grid::new(("head_bob", id)).num_columns(4).spacing([8.0, 4.0]).show(ui, |ui| {
            ui.label("");
            ui.label(RichText::new("Height").small()).on_hover_text("Up and down on each step, meters.");
            ui.label(RichText::new("Sway").small()).on_hover_text("Side to side, meters.");
            ui.label(RichText::new("Steps/s").small()).on_hover_text("Steps per second at full speed.");
            ui.end_row();
            for (name, s) in [("Walk", &mut bob.walk), ("Sprint", &mut bob.sprint), ("Crouch", &mut bob.crouch)] {
                ui.label(name);
                ui.add(egui::DragValue::new(&mut s.height).speed(0.001).range(0.0..=0.5).max_decimals(3));
                ui.add(egui::DragValue::new(&mut s.sway).speed(0.001).range(0.0..=0.5).max_decimals(3));
                ui.add(egui::DragValue::new(&mut s.steps).speed(0.01).range(0.2..=6.0).max_decimals(2));
                ui.end_row();
            }
        });
    });
    egui::Grid::new(("head_bob2", id)).num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        ui.label("Landing Dip").on_hover_text("How much the view dips when you land (0 = none, 1 = normal).");
        ui.add(egui::Slider::new(&mut bob.landing, 0.0..=3.0));
        ui.end_row();
        ui.label("Crouch Height").on_hover_text("How far the eyes drop when crouching, as a part of standing eye height.");
        ui.add(egui::Slider::new(&mut bob.crouch_drop, 0.0..=0.8));
        ui.end_row();
    });
    if ui.small_button("Reset Head Bob").clicked() {
        *bob = HeadBob::default();
    }
}
