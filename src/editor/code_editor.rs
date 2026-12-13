
use std::path::{Path, PathBuf};

use three_d::egui::{self, Color32, FontId, RichText, text::LayoutJob};

#[derive(Default)]
pub struct ScriptEditor {
    pub open: bool,
    pub file: Option<PathBuf>,
    text: String,
    saved: String,
    message: Option<(String, bool)>,
    goto_line: Option<usize>,
    pub want_new: bool,
    error_line: Option<usize>,
}

#[derive(PartialEq)]
pub enum Action {
    None,
    Play,
}

impl ScriptEditor {
    pub fn open_file(&mut self, path: &Path) {
        self.save_if_changed();
        match std::fs::read_to_string(path) {
            Ok(t) => {
                self.text = t.replace("\r\n", "\n");
                self.saved = self.text.clone();
                self.file = Some(path.to_path_buf());
                self.message = None;
            }
            Err(e) => self.message = Some((format!("Could not open {}: {e}", path.display()), true)),
        }
        self.open = true;
    }

    pub fn has_changes(&self) -> bool {
        self.file.is_some() && self.text != self.saved
    }

    pub fn save_if_changed(&mut self) {
        if self.has_changes() {
            self.save();
        }
    }

    fn save(&mut self) {
        self.error_line = None;
        let Some(f) = &self.file else { return };
        match std::fs::write(f, &self.text) {
            Ok(()) => {
                self.saved = self.text.clone();
                let name = f.file_name().unwrap_or_default().to_string_lossy().to_string();
                self.message = Some(match crate::rhai_script::check(&self.text) {
                    Ok(()) => (format!("Saved {name}"), false),
                    Err((e, line)) => {
                        self.error_line = line;
                        (format!("Saved, but there's a mistake: {e}"), true)
                    }
                });
            }
            Err(e) => self.message = Some((format!("Could not save: {e}"), true)),
        }
        let name = f.file_name().unwrap_or_default().to_string_lossy().to_string();
        match &self.message {
            Some((_, false)) => super::toast::ok(format!("Saved {}/{name}", crate::rhai_script::SCRIPT_DIR)),
            Some((m, true)) => super::toast::error(format!("{name}: {m}")),
            None => {}
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context) -> Action {
        let mut action = Action::None;
        if !self.open {
            return action;
        }
        let mut open = true;
        let title = match &self.file {
            Some(f) => format!("Script Editor - {}{}", f.file_name().unwrap_or_default().to_string_lossy(), if self.has_changes() { " *" } else { "" }),
            None => "Script Editor".into(),
        };
        egui::Window::new(title)
            .id(egui::Id::new("rustez_script_editor"))
            .open(&mut open)
            .default_size([900.0, 620.0])
            .min_size([520.0, 300.0])
            .resizable(true)
            .collapsible(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let save = ui.add_enabled(self.has_changes(), egui::Button::new("💾 Save")).on_hover_text("Ctrl+S");
                    if save.clicked() {
                        self.save();
                    }
                    if ui.add_enabled(self.has_changes(), egui::Button::new("↺ Revert")).on_hover_text("Throw away unsaved changes").clicked() {
                        self.text = self.saved.clone();
                    }
                    let play = egui::Button::new(RichText::new("▶ Save & Play").strong()).fill(Color32::from_rgb(45, 110, 60));
                    if ui.add(play).on_hover_text("Saves and plays the level").clicked() {
                        self.save_if_changed();
                        action = Action::Play;
                    }
                    if ui.button("📝 New Script...").clicked() {
                        self.want_new = true;
                    }
                    if let Some(line) = self.error_line {
                        if ui.small_button(format!("Go to line {line}")).clicked() {
                            self.goto_line = Some(line);
                        }
                    }
                    if let Some((m, err)) = &self.message {
                        ui.label(RichText::new(m).color(if *err { Color32::LIGHT_RED } else { Color32::from_gray(160) }).small());
                    }
                });
                ui.separator();
                let files = script_files();
                egui::Panel::left("script_files").resizable(true).default_size(170.0).show_inside(ui, |ui| {
                    ui.label(RichText::new("Scripts/").weak().small());
                    if files.is_empty() {
                        ui.label(RichText::new("No scripts yet.\nClick New Script.").weak());
                    }
                    let mut pick = None;
                    for f in &files {
                        let name = f.file_name().unwrap_or_default().to_string_lossy().to_string();
                        let current = self.file.as_deref() == Some(f.as_path());
                        if ui.selectable_label(current, name).clicked() && !current {
                            pick = Some(f.clone());
                        }
                    }
                    if let Some(f) = pick {
                        self.open_file(&f);
                    }
                    ui.add_space(8.0);
                    ui.label(RichText::new("F2: everything a script can do").weak().small());
                });
                if self.file.is_none() {
                    ui.centered_and_justified(|ui| ui.label(RichText::new("Pick a script on the left").weak()));
                    return;
                }
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S)) {
                    self.save();
                }
                self.code(ui);
            });
        if !open {
            self.save_if_changed();
            self.open = false;
        }
        action
    }

    fn code(&mut self, ui: &mut egui::Ui) {
        let font = FontId::monospace(14.0);
        let row = ui.fonts_mut(|f| f.row_height(&font));
        let lines = self.text.lines().count().max(1) + usize::from(self.text.ends_with('\n'));
        let goto = self.goto_line.take();
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let numbers: String = (1..=lines).map(|n| format!("{n:>4}\n")).collect();
                ui.add(egui::Label::new(RichText::new(numbers).font(font.clone()).color(Color32::from_gray(95))).selectable(false));
                let font2 = font.clone();
                let mut layouter = move |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap: f32| {
                    let mut job = highlight(text.as_str(), &font2);
                    job.wrap.max_width = wrap;
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                let out = egui::TextEdit::multiline(&mut self.text)
                    .id(egui::Id::new("rustez_code"))
                    .code_editor()
                    .font(font.clone())
                    .desired_width(f32::INFINITY)
                    .desired_rows(30)
                    .lock_focus(true)
                    .layouter(&mut layouter)
                    .show(ui);
                if let Some(line) = goto {
                    let index: usize = self.text.lines().take(line.saturating_sub(1)).map(|l| l.chars().count() + 1).sum();
                    let mut state = out.state;
                    let c = egui::text::CCursor::new(index);
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(c)));
                    state.store(ui.ctx(), out.response.id);
                    out.response.request_focus();
                    let y = out.response.rect.top() + row * (line.saturating_sub(1)) as f32;
                    ui.scroll_to_rect(egui::Rect::from_min_size(egui::pos2(out.response.rect.left(), y), egui::vec2(10.0, row)), Some(egui::Align::Center));
                }
            });
        });
    }
}

pub fn script_files() -> Vec<PathBuf> {
    crate::rhai_script::names().iter().map(|n| crate::rhai_script::file(n)).collect()
}

const KEYWORDS: &[&str] = &[
    "as", "break", "const", "continue", "crate", "do", "else", "enum", "false", "fn", "for", "if", "impl", "import", "in", "let", "loop",
    "match", "mod", "move", "mut", "private", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "switch", "this",
    "throw", "trait", "true", "try", "catch", "type", "until", "use", "where", "while",
];

pub fn highlight(code: &str, font: &FontId) -> LayoutJob {
    let plain = Color32::from_rgb(212, 212, 212);
    let keyword = Color32::from_rgb(86, 156, 214);
    let ty = Color32::from_rgb(78, 201, 176);
    let string = Color32::from_rgb(206, 145, 120);
    let number = Color32::from_rgb(181, 206, 168);
    let comment = Color32::from_rgb(106, 153, 85);
    let func = Color32::from_rgb(220, 220, 170);
    let attr = Color32::from_rgb(155, 155, 155);
    let mut job = LayoutJob::default();
    let add = |job: &mut LayoutJob, s: &str, c: Color32| job.append(s, 0.0, egui::TextFormat::simple(font.clone(), c));
    let b = code.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let rest = &code[i..];
        let c = b[i] as char;
        let (len, color) = if rest.starts_with("//") {
            (rest.find('\n').unwrap_or(rest.len()), comment)
        } else if c == '"' {
            let mut j = 1;
            while j < rest.len() {
                match rest.as_bytes()[j] {
                    b'\\' => j += 2,
                    b'"' => {
                        j += 1;
                        break;
                    }
                    _ => j += 1,
                }
            }
            (j.min(rest.len()), string)
        } else if rest.starts_with("#[") || rest.starts_with("#![") {
            (rest.find(']').map_or(rest.len(), |e| e + 1), attr)
        } else if c.is_ascii_digit() {
            (rest.find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '.' || ch == '_')).unwrap_or(rest.len()), number)
        } else if c.is_alphabetic() || c == '_' {
            let n = rest.find(|ch: char| !(ch.is_alphanumeric() || ch == '_')).unwrap_or(rest.len());
            let word = &rest[..n];
            let next = rest[n..].chars().next();
            let color = if KEYWORDS.contains(&word) {
                keyword
            } else if next == Some('!') {
                func
            } else if word.starts_with(|ch: char| ch.is_uppercase()) {
                ty
            } else if next == Some('(') {
                func
            } else {
                plain
            };
            (n, color)
        } else {
            (rest.chars().next().map_or(1, char::len_utf8), plain)
        };
        let mut len = len.max(1).min(code.len() - i);
        while !code.is_char_boundary(i + len) {
            len += 1;
        }
        add(&mut job, &code[i..i + len], color);
        i += len;
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlighting_keeps_all_the_text() {
        let code = "// hi\nfn tick(&mut self) { let s = \"a\\\"b\"; x += 1.5; println!(\"{}\", Vec3::ZERO); }\n#[derive(Default)]\n";
        let job = highlight(code, &FontId::monospace(14.0));
        assert_eq!(job.text, code);
    }
}
