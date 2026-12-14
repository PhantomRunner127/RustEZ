
use three_d::egui::{self, Color32, RichText};

use super::{Editor, FileDialog, GizmoMode};

const ACCENT: Color32 = Color32::from_rgb(255, 160, 40);

pub(super) fn actor_icon(a: &crate::actor::Actor) -> &'static str {
    match a.kind_label() {
        "Sun" => "☀",
        "Light" => "💡",
        "Camera" => "🎥",
        "Player" => "🚶",
        "Empty" => "◇",
        "Text" => "🔤",
        "Image" => "🖼",
        "Panel" => "☐",
        "Sound" => "🔊",
        "Terrain" => "⏶",
        "Particles" => "♦",
        "Reflection Probe" => "⚫",
        _ => "■",
    }
}

impl Editor {
    pub(super) fn top_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.label(RichText::new("RustEZ").strong().color(ACCENT));
            ui.separator();
            ui.menu_button("File", |ui| {
                if ui.button("New Level        Ctrl+N").clicked() {
                    self.new_level();
                    ui.close();
                }
                if ui.button("Open...          Ctrl+O").clicked() {
                    self.file_text = self.level_path.clone();
                    self.file_dialog = Some(FileDialog::Open);
                    ui.close();
                }
                if ui.button("Save             Ctrl+S").clicked() {
                    self.save();
                    ui.close();
                }
                if ui.button("Save As...").clicked() {
                    self.file_text = self.level_path.clone();
                    self.file_dialog = Some(FileDialog::SaveAs);
                    ui.close();
                }
                ui.separator();
                if ui.button("Launch Standalone Game").clicked() {
                    self.launch_standalone();
                    ui.close();
                }
                if ui.button("Script Editor...").on_hover_text("Write and edit your scripts (src/scripts/)").clicked() {
                    self.edit_script(None);
                    ui.close();
                }
                if ui.button("Export Game...").on_hover_text("Make a Windows game folder with your title and icon").clicked() {
                    self.export.open = true;
                    ui.close();
                }
                ui.separator();
                if ui.button("Exit").clicked() {
                    self.exit = true;
                }
            });
            ui.menu_button("Edit", |ui| {
                if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo     Ctrl+Z")).clicked() {
                    self.undo();
                    ui.close();
                }
                if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Redo     Ctrl+Y")).clicked() {
                    self.redo();
                    ui.close();
                }
                ui.separator();
                let has_sel = self.selected.is_some();
                if ui.add_enabled(has_sel, egui::Button::new("Cut        Ctrl+X")).clicked() {
                    self.cut_selected();
                    ui.close();
                }
                if ui.add_enabled(has_sel, egui::Button::new("Copy       Ctrl+C")).clicked() {
                    self.copy_selected();
                    ui.close();
                }
                let paste_label = match self.clipboard.as_slice() {
                    [] => "Paste      Ctrl+V".to_string(),
                    [a] => format!("Paste {}  Ctrl+V", a.name),
                    many => format!("Paste {} actors  Ctrl+V", many.len()),
                };
                if ui.add_enabled(!self.clipboard.is_empty(), egui::Button::new(paste_label))
                    .on_hover_text("Ctrl+V with the mouse over the viewport pastes right under the mouse")
                    .clicked()
                {
                    self.paste(None);
                    ui.close();
                }
                if ui.add_enabled(has_sel, egui::Button::new("Duplicate  Ctrl+D")).clicked() {
                    self.duplicate_selected();
                    ui.close();
                }
                if ui.add_enabled(has_sel, egui::Button::new("Delete     Del")).clicked() {
                    self.delete_selected();
                    ui.close();
                }
                if ui.add_enabled(has_sel, egui::Button::new("Focus      F")).clicked() {
                    self.focus_selected();
                    ui.close();
                }
            });
            ui.menu_button("Add", |ui| {
                let prefabs: Vec<(String, String)> =
                    self.registry.prefab_list().map(|(n, c)| (n.to_string(), c.to_string())).collect();
                let mut cats: Vec<String> = Vec::new();
                for (_, c) in &prefabs {
                    if !cats.contains(c) {
                        cats.push(c.clone());
                    }
                }
                for cat in cats {
                    ui.menu_button(&cat, |ui| {
                        for (name, c) in &prefabs {
                            if *c == cat && ui.button(name).clicked() {
                                self.spawn_prefab(name);
                                ui.close();
                            }
                        }
                    });
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.button("Controls  F1").clicked() {
                    self.show_help = true;
                    ui.close();
                }
                if ui.button("Scripting Help  F2").clicked() {
                    self.show_script_help = true;
                    ui.close();
                }
                if ui.button("🎬 Animation Editor").on_hover_text("Keyframe clips for the selected actor").clicked() {
                    self.anim.open = true;
                    ui.close();
                }
                if ui.button("⏺ Record from VR").on_hover_text("Record your SteamVR headset and controllers onto the selected actor").clicked() {
                    self.anim.vr_open = true;
                    ui.close();
                }
                ui.separator();
                if ui.button("Check for Updates").clicked() {
                    self.updates.check();
                    ui.close();
                }
                if ui.button("About RustEZ").clicked() {
                    self.updates.about = true;
                    ui.close();
                }
            });

            ui.separator();
            ui.add_enabled_ui(!self.playing(), |ui| {
                for (mode, label, key) in
                    [(GizmoMode::Move, "Move", "W"), (GizmoMode::Rotate, "Rotate", "E"), (GizmoMode::Scale, "Scale", "R")]
                {
                    if ui.selectable_label(self.gizmo == mode, label).on_hover_text(format!("Shortcut: {key}")).clicked() {
                        self.gizmo = mode;
                    }
                }
                if ui
                    .selectable_label(self.gizmo == GizmoMode::Pivot, "Pivot")
                    .on_hover_text("Move the pivot (the point the actor rotates and scales around). The actor stays put.\nShortcut: T")
                    .clicked()
                {
                    self.gizmo = GizmoMode::Pivot;
                }
                if self.gizmo == GizmoMode::Pivot {
                    ui.checkbox(&mut self.snap.edges, "Snap to Edges").on_hover_text(
                        "Snap the pivot to the mesh's corners, edge middles and face centers (the dots).\nHold Ctrl while dragging to flip it.",
                    );
                } else {
                    self.snap.ui(ui);
                }
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let title = format!(
                    "{}{}",
                    self.level_path,
                    if self.dirty { " *" } else { "" }
                );
                if self.playing() {
                    let stop = egui::Button::new(RichText::new("■ Stop").strong().color(Color32::WHITE))
                        .fill(Color32::from_rgb(190, 50, 50));
                    if ui.add(stop).on_hover_text("Esc").clicked() {
                        self.stop();
                    }
                    let label = if self.paused { "▶ Resume" } else { "⏸ Pause" };
                    if ui.button(label).clicked() {
                        self.paused = !self.paused;
                    }
                    if ui.button("⟳ Restart").clicked() {
                        self.restart();
                    }
                    let t = self.world.time.max(0.0);
                    let clock = format!("⏱ {}:{:05.2}", (t / 60.0) as u32, t % 60.0);
                    ui.label(RichText::new(clock).monospace().strong())
                        .on_hover_text(format!("Time since Play: {t:.2} s (pauses with the game)"));
                } else {
                    let play = egui::Button::new(RichText::new("▶ Play").strong().color(Color32::WHITE))
                        .fill(Color32::from_rgb(40, 140, 60));
                    if ui.add(play).on_hover_text("F5").clicked() {
                        self.play();
                    }
                    if ui.button("Export").on_hover_text("Export Game: make a Windows game with your title and icon (also in File)").clicked() {
                        self.export.open = true;
                    }
                }
                ui.separator();
                ui.label(RichText::new(title).weak());
            });
        });
    }

    pub(super) fn place_actors(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.heading("Place Actors");
        ui.label(RichText::new("Click to add, or drag into the level").weak().small());
        ui.add_space(2.0);
        let prefabs: Vec<(String, String)> =
            self.registry.prefab_list().map(|(n, c)| (n.to_string(), c.to_string())).collect();
        let mut cats: Vec<String> = Vec::new();
        for (_, c) in &prefabs {
            if !cats.contains(c) {
                cats.push(c.clone());
            }
        }
        egui::ScrollArea::vertical().id_salt("place_scroll").show(ui, |ui| {
            for cat in cats {
                egui::CollapsingHeader::new(RichText::new(&cat).strong()).default_open(true).show(ui, |ui| {
                    for (name, c) in &prefabs {
                        if *c != cat {
                            continue;
                        }
                        let icon = self.registry.make_prefab(name).map(|a| actor_icon(&a)).unwrap_or("■");
                        let button = egui::Button::new(format!("{icon}  {name}"))
                            .min_size(egui::vec2(ui.available_width(), 24.0))
                            .sense(egui::Sense::click_and_drag());
                        let enabled = !self.playing();
                        let resp = ui.add_enabled(enabled, button);
                        if resp.clicked() {
                            self.spawn_prefab(name);
                        }
                        super::content::drag_source(ui, &resp, super::content::Payload::Prefab(name.clone()));
                    }
                });
            }
        });
    }

    pub(super) fn outliner(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.heading("Outliner");
            ui.label(RichText::new(format!("{} actors", self.world.actors.len())).weak());
        });
        ui.add(egui::TextEdit::singleline(&mut self.outliner_filter).hint_text("🔍 Search..."));
        let filter = self.outliner_filter.to_lowercase();
        let mut action: Option<(&str, crate::actor::ActorId)> = None;
        let selection = self.selection();
        egui::ScrollArea::vertical().id_salt("outliner_scroll").auto_shrink([false, false]).show(ui, |ui| {
            for a in &self.world.actors {
                if !filter.is_empty() && !a.name.to_lowercase().contains(&filter) {
                    continue;
                }
                let selected = selection.contains(&a.id);
                let text = format!("{}  {}", actor_icon(a), a.name);
                let r = ui
                    .horizontal(|ui| {
                        let r = ui.selectable_label(selected, text);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(a.kind_label()).weak().small());
                        });
                        r
                    })
                    .inner;
                if r.clicked() {
                    let shift = ui.input(|i| i.modifiers.shift);
                    action = Some((if shift { "toggle" } else { "select" }, a.id));
                }
                if r.double_clicked() {
                    action = Some(("focus", a.id));
                }
                r.context_menu(|ui| {
                    if ui.button("Focus").clicked() {
                        action = Some(("focus", a.id));
                        ui.close();
                    }
                    if ui.button("Duplicate").clicked() {
                        action = Some(("duplicate", a.id));
                        ui.close();
                    }
                    if ui.button("Delete").clicked() {
                        action = Some(("delete", a.id));
                        ui.close();
                    }
                });
            }
        });
        if let Some((what, id)) = action {
            if what == "toggle" {
                self.toggle_select(id);
                return;
            }
            let keep = what != "select" && selection.contains(&id);
            if !keep {
                self.select_many(vec![id]);
            }
            match what {
                "focus" => self.focus_selected(),
                "duplicate" if !self.playing() => self.duplicate_selected(),
                "delete" if !self.playing() => self.delete_selected(),
                _ => {}
            }
        }
    }

    pub(super) fn output_log(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("log_scroll")
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for line in &self.world.log {
                    let color = if line.starts_with("ERROR") {
                        Color32::from_rgb(255, 110, 110)
                    } else if line.starts_with('▶') || line.starts_with('■') {
                        Color32::from_rgb(140, 220, 140)
                    } else {
                        Color32::from_gray(200)
                    };
                    ui.label(RichText::new(line).monospace().color(color));
                }
            });
    }
}
