
use std::path::PathBuf;

use three_d::egui::{self, Color32, RichText};

use super::Editor;
use crate::export::{GameSettings, SETTINGS_FILE, export_game, safe_name};

pub struct ExportUi {
    pub open: bool,
    pub settings: GameSettings,
    icon_preview: Option<(String, egui::TextureHandle)>,
    result: Option<Result<(PathBuf, String, Vec<String>), String>>,
}

impl ExportUi {
    pub fn new(level_path: &str, level_name: &str) -> Self {
        let settings = GameSettings::load(SETTINGS_FILE).unwrap_or_else(|_| GameSettings {
            title: if level_name.trim().is_empty() || level_name == "Untitled" { "My Game".into() } else { level_name.to_string() },
            start_level: level_path.to_string(),
            ..Default::default()
        });
        Self { open: false, settings, icon_preview: None, result: None }
    }
}

impl Editor {
    pub(super) fn export_window(&mut self, ctx: &egui::Context) {
        if !self.export.open {
            return;
        }
        let mut open = true;
        let mut do_export = false;
        let levels = super::find_levels();
        egui::Window::new("Export Game (Windows)")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .show(ctx, |ui| {
                let ex = &mut self.export;
                let s = &mut ex.settings;
                egui::Grid::new("export_grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    ui.strong("Game");
                    ui.label("");
                    ui.end_row();

                    ui.label("Title");
                    ui.add(egui::TextEdit::singleline(&mut s.title).desired_width(260.0))
                        .on_hover_text("Window title and the name of the .exe");
                    ui.end_row();
                    ui.label("Version");
                    ui.add(egui::TextEdit::singleline(&mut s.version).desired_width(80.0));
                    ui.end_row();
                    ui.label("Author / Studio");
                    ui.add(egui::TextEdit::singleline(&mut s.author).desired_width(260.0).hint_text("optional"));
                    ui.end_row();

                    ui.label("Icon");
                    ui.horizontal(|ui| {
                        let path = s.icon.clone().unwrap_or_default();
                        let preview = icon_preview(ui.ctx(), &mut ex.icon_preview, &path);
                        match preview {
                            Some(tex) => {
                                ui.image((tex.id(), egui::vec2(40.0, 40.0)));
                            }
                            None if !path.is_empty() => {
                                ui.label(RichText::new("⚠ can't load").color(Color32::from_rgb(255, 170, 60)));
                            }
                            None => {
                                ui.label(RichText::new("RustEZ icon").weak());
                            }
                        }
                        if ui.button("Choose image...").clicked() {
                            if let Some(p) = rfd::FileDialog::new()
                                .set_title("Game icon (square PNG, 256×256 or bigger works best)")
                                .add_filter("Images", &["png", "jpg", "jpeg"])
                                .pick_file()
                            {
                                s.icon = Some(crate::paths::relative(&p));
                            }
                        }
                        if s.icon.is_some() && ui.small_button("Reset").clicked() {
                            s.icon = None;
                        }
                    });
                    ui.end_row();

                    ui.label("Start level");
                    egui::ComboBox::from_id_salt("export_level").selected_text(s.start_level.clone()).width(260.0).show_ui(ui, |ui| {
                        for l in &levels {
                            ui.selectable_value(&mut s.start_level, l.clone(), l);
                        }
                    });
                    ui.end_row();

                    ui.label("Levels");
                    ui.checkbox(&mut s.include_all_levels, "Include all levels")
                        .on_hover_text("Off: the start level plus every level it leads to (Goal > Next Level, and ctx.load_level(\"...\") in your scripts).\nOn: every level in Levels/. Use this if a script builds level names in code.");
                    ui.end_row();

                    ui.label("Files");
                    ui.checkbox(&mut s.pack_files, "Pack and encrypt game files")
                        .on_hover_text("On: levels and textures go into Data/levels.pak and Data/textures.pak, compressed and encrypted, so players can't just open or copy them.\nOff: loose Levels/ and Textures/ folders (easy for players to mod).");
                    ui.end_row();

                    ui.strong("Window");
                    ui.label("");
                    ui.end_row();
                    ui.label("Size");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut s.window_width).range(320..=7680).suffix(" px"));
                        ui.label("×");
                        ui.add(egui::DragValue::new(&mut s.window_height).range(240..=4320).suffix(" px"));
                        for (w, h) in [(1280, 720), (1600, 900), (1920, 1080)] {
                            if ui.small_button(format!("{h}p")).clicked() {
                                s.window_width = w;
                                s.window_height = h;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Start fullscreen");
                    ui.checkbox(&mut s.fullscreen, "").on_hover_text("Players can switch any time with F11");
                    ui.end_row();
                    ui.label("Start maximized");
                    ui.add_enabled(!s.fullscreen, egui::Checkbox::without_text(&mut s.maximized))
                        .on_hover_text("The window fills the screen, keeping its title bar and the taskbar")
                        .on_disabled_hover_text("Starts fullscreen instead (Start fullscreen is on)");
                    ui.end_row();
                    ui.label("Resizable");
                    ui.checkbox(&mut s.resizable, "");
                    ui.end_row();
                    ui.label("VSync");
                    ui.checkbox(&mut s.vsync, "").on_hover_text("Match the monitor's refresh rate (smooth, no tearing)");
                    ui.end_row();
                    ui.label("Show FPS");
                    ui.checkbox(&mut s.show_fps, "");
                    ui.end_row();
                    ui.label("Mouse sensitivity");
                    ui.add(egui::Slider::new(&mut s.mouse_sensitivity, 0.1..=3.0).step_by(0.05));
                    ui.end_row();

                    ui.strong("Output");
                    ui.label("");
                    ui.end_row();
                    ui.label("Folder");
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut s.output_dir).desired_width(200.0));
                        if ui.button("Browse...").clicked() {
                            if let Some(p) = rfd::FileDialog::new().set_title("Export games into...").pick_folder() {
                                s.output_dir = crate::paths::relative(&p);
                            }
                        }
                    });
                    ui.end_row();
                });
                let exports = std::path::Path::new(if s.output_dir.trim().is_empty() { "Exports" } else { s.output_dir.trim() });
                let exports = std::path::absolute(exports).unwrap_or_else(|_| exports.to_path_buf());
                let out = exports.join(safe_name(&s.title));
                ui.add_space(4.0);
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("📁 Your game will be exported to:").strong());
                        if ui.small_button("Open Exports Folder").on_hover_text(exports.display().to_string()).clicked() {
                            let _ = std::fs::create_dir_all(&exports);
                            open_in_explorer(&exports);
                        }
                    });
                    ui.add(egui::Label::new(RichText::new(out.display().to_string()).monospace()).wrap());
                    ui.label(
                        RichText::new(format!(
                            "Zip that folder to share your game: players run {}.exe, nothing to install. Change where exports go with Folder above.",
                            safe_name(&s.title)
                        ))
                        .weak()
                        .small(),
                    );
                });
                ui.label(
                    RichText::new("Settings are saved with the project. Launch Standalone Game uses them too, so you can try them first.")
                        .weak()
                        .small(),
                );
                if cfg!(debug_assertions) {
                    ui.label(
                        RichText::new("Note: this is a debug build of RustEZ. For the fastest game, export from a release build (cargo run --release).")
                            .color(Color32::from_rgb(255, 170, 60))
                            .small(),
                    );
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let ok = !s.title.trim().is_empty() && !s.start_level.is_empty();
                    if ui.add_enabled(ok, egui::Button::new(RichText::new("Export").strong())).clicked() {
                        do_export = true;
                    }
                    if let Some(Ok((folder, _, _))) = &ex.result {
                        if ui.button("Open Folder").clicked() {
                            open_in_explorer(folder);
                        }
                    }
                });
                match &ex.result {
                    Some(Ok((_, summary, warnings))) => {
                        ui.label(RichText::new(summary).color(Color32::from_rgb(120, 220, 120)));
                        for w in warnings {
                            ui.label(RichText::new(format!("⚠ {w}")).color(Color32::from_rgb(255, 170, 60)).small());
                        }
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(e).color(Color32::from_rgb(255, 110, 110)));
                    }
                    None => {}
                }
            });
        if do_export {
            self.run_export();
        }
        if !open {
            self.export.open = false;
            let _ = self.export.settings.save(SETTINGS_FILE);
        }
    }

    fn run_export(&mut self) {
        let _ = self.export.settings.save(SETTINGS_FILE);
        let start = self.export.settings.start_level.clone();
        let open = self.snapshot.clone().unwrap_or_else(|| self.world.to_level());
        let stem = std::path::Path::new(&start).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        let level = if same_file(&start, &self.level_path) && crate::export::safe_name(&open.name).to_lowercase() == stem {
            Ok(open)
        } else {
            crate::world::Level::load(&start)
        };
        let result = level.and_then(|level| export_game(&self.export.settings, &level, &self.registry));
        self.export.result = Some(match result {
            Ok(r) => {
                let summary = format!(
                    "Exported to {} ({} level{}: {}; {} texture files)",
                    r.exe.display(),
                    r.levels.len(),
                    if r.levels.len() == 1 { "" } else { "s" },
                    r.levels.join(", "),
                    r.textures
                );
                self.world.log(summary.clone());
                if r.warnings.is_empty() {
                    super::toast::ok(format!("Exported {}", r.folder.display()));
                } else {
                    super::toast::info(format!("Exported {} with {} warning(s): see the Output Log", r.folder.display(), r.warnings.len()));
                }
                for w in &r.warnings {
                    self.world.log(format!("WARNING: {w}"));
                }
                Ok((r.folder, summary, r.warnings))
            }
            Err(e) => {
                self.world.log(format!("ERROR: Export failed: {e}"));
                super::toast::error(format!("Export failed: {e}"));
                Err(e)
            }
        });
    }
}

fn same_file(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.replace('\\', "/").to_lowercase();
    norm(a) == norm(b)
}

fn icon_preview(ctx: &egui::Context, cache: &mut Option<(String, egui::TextureHandle)>, path: &str) -> Option<egui::TextureHandle> {
    if path.is_empty() {
        return None;
    }
    if let Some((p, t)) = cache {
        if p == path {
            return Some(t.clone());
        }
    }
    let img = image::open(path).ok()?.thumbnail(64, 64).to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let tex = ctx.load_texture("export_icon", egui::ColorImage::from_rgba_unmultiplied(size, &img), Default::default());
    *cache = Some((path.to_string(), tex.clone()));
    Some(tex)
}

pub(super) fn open_in_explorer(dir: &std::path::Path) {
    let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    #[cfg(windows)]
    let opener = "explorer";
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    let opener = "xdg-open";
    let _ = std::process::Command::new(opener).arg(dir).spawn();
}
