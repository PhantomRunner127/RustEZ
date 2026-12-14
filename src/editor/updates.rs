use std::sync::mpsc::{Receiver, channel};

use three_d::egui::{self, Color32, RichText};

use super::Editor;
use super::toast;
use crate::update::{self, Release};

#[derive(Default)]
pub struct Updates {
    pub about: bool,
    state: State,
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Checking(Receiver<Result<Option<Release>, String>>),
    UpToDate(Option<Release>),
    Available(Release),
    Failed(String),
}

const WARN: Color32 = Color32::from_rgb(255, 196, 80);

impl Updates {
    pub fn check(&mut self) {
        if matches!(self.state, State::Checking(_)) {
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(update::newest_release());
        });
        self.state = State::Checking(rx);
    }

    fn poll(&mut self) {
        let State::Checking(rx) = &self.state else { return };
        let Ok(result) = rx.try_recv() else { return };
        self.state = match result {
            Ok(Some(r)) if r.version > update::current() => State::Available(r),
            Ok(newest) => State::UpToDate(newest),
            Err(e) => State::Failed(e),
        };
    }
}

impl Editor {
    pub(super) fn updates_ui(&mut self, ctx: &egui::Context) {
        self.updates.poll();
        if matches!(self.updates.state, State::Checking(_)) {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.about_window(ctx);
        self.update_window(ctx);
    }

    fn about_window(&mut self, ctx: &egui::Context) {
        if !self.updates.about {
            return;
        }
        let mut open = true;
        let mut check = false;
        egui::Window::new("About RustEZ").open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(4.0);
                ui.label(RichText::new("RustEZ").size(28.0).strong());
                ui.label(RichText::new(format!("Version {}", update::current())).size(16.0));
                ui.add_space(6.0);
                ui.label("A lightweight, easy to use game engine built in Rust.");
                ui.add_space(6.0);
                if ui.link(update::repo_url()).clicked() {
                    super::script_help::open_url(&update::repo_url());
                }
                ui.add_space(8.0);
                let checking = matches!(self.updates.state, State::Checking(_));
                if ui.add_enabled(!checking, egui::Button::new(if checking { "Checking…" } else { "Check for Updates" })).clicked() {
                    check = true;
                }
                ui.add_space(4.0);
            });
        });
        if check {
            self.updates.check();
        }
        if !open {
            self.updates.about = false;
        }
    }

    fn update_window(&mut self, ctx: &egui::Context) {
        let mut close = false;
        let mut install = None;
        let mut save_all = false;
        let unsaved_level = self.dirty;
        let unsaved_script = self.script_editor.has_changes();
        let title = match &self.updates.state {
            State::Idle => return,
            State::Checking(_) => "Checking for Updates",
            State::UpToDate(_) => "No Updates",
            State::Available(_) => "Update Available",
            State::Failed(_) => "Couldn't Check for Updates",
        };
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(420.0)
            .show(ctx, |ui| match &self.updates.state {
                State::Idle => {}
                State::Checking(_) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Looking for a newer version on GitHub…");
                    });
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                }
                State::UpToDate(newest) => {
                    ui.label(RichText::new(format!("You're up to date! RustEZ {} is the newest version.", update::current())).strong());
                    if let Some(n) = newest.as_ref().filter(|n| n.version < update::current()) {
                        ui.label(RichText::new(format!("(The newest release on GitHub is {}.)", n.version)).weak());
                    }
                    if ui.button("OK").clicked() {
                        close = true;
                    }
                }
                State::Failed(e) => {
                    ui.label(e);
                    ui.label(RichText::new("Check your internet connection, or look at the Releases page yourself.").weak());
                    ui.horizontal(|ui| {
                        if ui.button("Try Again").clicked() {
                            install = Some(None);
                        }
                        if ui.button("Open Releases Page").clicked() {
                            super::script_help::open_url(&format!("{}/releases", update::repo_url()));
                        }
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                }
                State::Available(r) => {
                    ui.label(RichText::new(format!("RustEZ {} is out!", r.version)).size(18.0).strong());
                    ui.label(format!("You have {}.", update::current()));
                    if r.name != r.tag && r.name != r.version.to_string() {
                        ui.label(RichText::new(&r.name).weak());
                    }
                    if !r.notes.is_empty() {
                        ui.add_space(4.0);
                        ui.label(RichText::new("What's new").strong());
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(&r.notes);
                            });
                        });
                    }
                    ui.add_space(6.0);
                    egui::Frame::new().fill(Color32::from_rgb(70, 52, 20)).inner_margin(8.0).corner_radius(4.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("⚠ Save your work first!").strong().color(WARN));
                        ui.label("Installing closes the editor. Anything you haven't saved will be lost.");
                        if unsaved_level || unsaved_script {
                            let mut what = Vec::new();
                            if unsaved_level {
                                what.push("this level");
                            }
                            if unsaved_script {
                                what.push("the open script");
                            }
                            ui.label(RichText::new(format!("You have unsaved changes in {}.", what.join(" and "))).color(WARN));
                            if ui.button("💾 Save Everything").clicked() {
                                save_all = true;
                            }
                        } else {
                            ui.label(RichText::new("✔ Everything is saved.").color(Color32::from_rgb(120, 210, 120)));
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let label = if unsaved_level || unsaved_script { "Install Without Saving" } else { "Download & Install" };
                        if r.zip.is_some() {
                            if ui.button(RichText::new(label).strong()).on_hover_text("Closes the editor, downloads the update, installs it and opens RustEZ again").clicked() {
                                install = Some(Some(r.clone()));
                            }
                        } else {
                            ui.label(RichText::new("This release has no download attached.").weak());
                        }
                        if ui.button("View on GitHub").clicked() {
                            super::script_help::open_url(&r.page);
                        }
                        if ui.button("Later").clicked() {
                            close = true;
                        }
                    });
                }
            });
        if save_all {
            self.script_editor.save_if_changed();
            self.save();
        }
        match install {
            Some(None) => {
                self.updates.state = State::Idle;
                self.updates.check();
            }
            Some(Some(r)) => match update::launch_updater(&r) {
                Ok(()) => {
                    self.world.log(format!("Closing to install RustEZ {}", r.version));
                    self.exit = true;
                }
                Err(e) => toast::error(e),
            },
            None => {}
        }
        if close {
            self.updates.state = State::Idle;
        }
    }
}
