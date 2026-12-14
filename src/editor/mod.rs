
mod animation;
mod vr_record;
mod content;
mod export_ui;
mod import;
mod details;
mod modeling;
mod code_editor;
mod new_level;
pub(crate) mod toast;
mod new_script;
mod panels;
mod script_help;
mod updates;
mod viewport;

use std::path::Path;
use std::rc::Rc;

use three_d::egui;

use crate::actor::*;
use crate::camera::ViewCamera;
use crate::game::Game;
use crate::input::Input;
use crate::math::*;
use crate::script::Registry;
use crate::world::{Level, World};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoMode {
    Move,
    Rotate,
    Scale,
    Pivot,
}

#[derive(Clone, Debug)]
struct GizmoDrag {
    axis: usize,
    start_mouse: egui::Pos2,
    start: Transform,
    group: Vec<(ActorId, Transform)>,
    dir2d: egui::Vec2,
    px_per_unit: f32,
    length: f32,
    axis_dir: Vec3,
    ring: Option<(Vec3, f32)>,
}

#[derive(Clone, Debug, PartialEq)]
enum FileDialog {
    Open,
    SaveAs,
}

pub struct Editor {
    pub registry: Rc<Registry>,
    pub world: World,
    pub level_path: String,
    pub cam: ViewCamera,
    pub(crate) game: Option<Game>,
    paused: bool,
    pub(super) brush: Option<crate::terrain::Brush>,
    pub(super) brush_size: f32,
    pub(super) brush_strength: f32,
    snapshot: Option<Level>,
    cam_speed: f32,
    selected: Option<ActorId>,
    details_before: Option<(ActorId, u64, Actor)>,
    extra: Vec<ActorId>,
    extra_owner: Option<ActorId>,
    gizmo: GizmoMode,
    snap: Snap,
    clipboard: Vec<Actor>,
    pastes: u32,
    drag: Option<GizmoDrag>,
    ui_drag: Option<(ActorId, crate::math::Vec2, egui::Pos2)>,
    undo: Vec<Level>,
    redo: Vec<Level>,
    edit_gesture: bool,
    dirty: bool,
    input: Input,
    pub view_rect: egui::Rect,
    outliner_filter: String,
    show_help: bool,
    export: export_ui::ExportUi,
    show_script_help: bool,
    script_help: script_help::ScriptHelp,
    file_dialog: Option<FileDialog>,
    file_text: String,
    named: bool,
    naming: Option<String>,
    new_script: Option<(String, Option<crate::actor::ActorId>)>,
    script_editor: code_editor::ScriptEditor,
    new_level_window: Option<new_level::NewLevel>,
    toasts: toast::Toasts,
    launch_after_naming: bool,
    confirm_delete: Option<String>,
    styled: bool,
    pub exit: bool,
    close_prompt: bool,
    quit_after_save: bool,
    updates: updates::Updates,
    pub presence: Option<crate::presence::Presence>,
    pub reload_textures: bool,
    pub files_hovering: bool,
    pub tab_pressed: bool,
    pub typing: bool,
    modeling: Option<modeling::ModelEdit>,
    anim: animation::AnimEditor,
    vr: vr_record::VrPanel,
    content_tab: bool,
    thumbs: content::Thumbs,
}

impl Editor {
    pub fn new(world: World, level_path: String, registry: Rc<Registry>, input: Input) -> Self {
        let named = !level_path.ends_with("untitled.ron") || std::path::Path::new(&level_path).exists();
        let cam = world.editor_camera.clone();
        let export = export_ui::ExportUi::new(&level_path, &world.name);
        let mut e = Editor {
            registry,
            world,
            level_path,
            cam,
            game: None,
            paused: false,
            brush: None,
            brush_size: 6.0,
            brush_strength: 0.5,
            snapshot: None,
            cam_speed: 10.0,
            selected: None,
            details_before: None,
            extra: Vec::new(),
            extra_owner: None,
            gizmo: GizmoMode::Move,
            snap: Snap::default(),
            clipboard: Vec::new(),
            pastes: 0,
            drag: None,
            ui_drag: None,
            undo: Vec::new(),
            redo: Vec::new(),
            edit_gesture: false,
            dirty: false,
            input,
            view_rect: egui::Rect::NOTHING,
            outliner_filter: String::new(),
            show_help: false,
            export,
            show_script_help: false,
            script_help: Default::default(),
            file_dialog: None,
            file_text: String::new(),
            named,
            naming: None,
            new_script: None,
            script_editor: Default::default(),
            new_level_window: None,
            toasts: Default::default(),
            launch_after_naming: false,
            confirm_delete: None,
            styled: false,
            exit: false,
            close_prompt: false,
            quit_after_save: false,
            updates: Default::default(),
            presence: None,
            reload_textures: false,
            files_hovering: false,
            tab_pressed: false,
            typing: false,
            modeling: None,
            anim: Default::default(),
            vr: Default::default(),
            content_tab: true,
            thumbs: Default::default(),
        };
        e.world.log("Welcome to RustEZ! Press F1 for controls.");
        e
    }

    pub fn playing(&self) -> bool {
        self.game.is_some()
    }

    pub fn view_camera(&self) -> ViewCamera {
        match &self.game {
            Some(g) => g.camera(&self.world),
            None => self.cam.clone(),
        }
    }


    fn push_undo(&mut self, level: Level) {
        self.undo.push(level);
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
    }

    fn checkpoint(&mut self) {
        if !self.playing() {
            let lvl = self.world.to_level();
            self.push_undo(lvl);
        }
    }

    fn restore(&mut self, level: Level) {
        let log = std::mem::take(&mut self.world.log);
        self.world = World::from_level(level);
        self.world.log = log;
        self.anim.invalidate();
        if let Some(id) = self.selected {
            if self.world.get(id).is_none() {
                self.selected = None;
            }
        }
    }

    pub fn undo(&mut self) {
        if self.playing() {
            return;
        }
        if let Some(lvl) = self.undo.pop() {
            self.redo.push(self.world.to_level());
            self.restore(lvl);
            self.dirty = true;
        }
    }

    pub fn redo(&mut self) {
        if self.playing() {
            return;
        }
        if let Some(lvl) = self.redo.pop() {
            self.undo.push(self.world.to_level());
            self.restore(lvl);
            self.dirty = true;
        }
    }

    fn drop_point(&self) -> Vec3 {
        let aspect = self.view_rect.aspect_ratio().max(0.1);
        let (o, d) = self.cam.ray_from_ndc(Vec2::ZERO, aspect);
        if d.y < -0.05 {
            let t = -o.y / d.y;
            if t < 60.0 {
                return o + d * t;
            }
        }
        let p = o + d * 10.0;
        Vec3::new(p.x, 0.0, p.z)
    }

    pub fn spawn_prefab(&mut self, name: &str) {
        self.spawn_prefab_at(name, None);
    }

    pub fn spawn_prefab_at(&mut self, name: &str, at: Option<Vec3>) {
        let Some(mut actor) = self.registry.make_prefab(name) else { return };
        self.checkpoint();
        let ground = at.unwrap_or_else(|| self.drop_point());
        let half_h = physics_half_height(&actor);
        let p = actor.transform.position;
        actor.transform.position = Vec3::new(ground.x + p.x, ground.y + p.y + half_h, ground.z + p.z);
        if self.snap.on {
            actor.transform.position.x = Snap::round(actor.transform.position.x, self.snap.grid);
            actor.transform.position.z = Snap::round(actor.transform.position.z, self.snap.grid);
        }
        actor.name = self.world.unique_name(&actor.name);
        let msg = format!("Placed {}", actor.name);
        let id = self.world.spawn(actor);
        self.world.log(msg);
        self.selected = Some(id);
    }

    pub(super) fn selection(&self) -> Vec<ActorId> {
        let Some(main) = self.selected.filter(|id| self.world.get(*id).is_some()) else { return Vec::new() };
        let mut out = vec![main];
        if self.extra_owner == Some(main) {
            out.extend(self.extra.iter().copied().filter(|id| *id != main && self.world.get(*id).is_some()));
        }
        out
    }

    pub(super) fn select_many(&mut self, ids: Vec<ActorId>) {
        self.selected = ids.first().copied();
        self.extra = ids.into_iter().skip(1).collect();
        self.extra_owner = self.selected;
    }

    pub(super) fn toggle_select(&mut self, id: ActorId) {
        let mut ids = self.selection();
        if let Some(i) = ids.iter().position(|x| *x == id) {
            ids.remove(i);
            if i == 0 {
                if let Some(last) = ids.pop() {
                    ids.insert(0, last);
                }
            }
        } else {
            ids.insert(0, id);
        }
        self.select_many(ids);
    }

    pub fn delete_selected(&mut self) {
        let ids = self.selection();
        if ids.is_empty() {
            return;
        }
        self.checkpoint();
        let mut names = Vec::new();
        for id in ids {
            if let Some(a) = self.world.remove_now(id) {
                names.push(a.name);
            }
        }
        self.world.log(format!("Deleted {}", names.join(", ")));
        self.select_many(Vec::new());
    }

    pub fn duplicate_selected(&mut self) {
        let actors: Vec<Actor> = self.selection().into_iter().filter_map(|id| self.world.get(id).map(|a| a.fresh_copy())).collect();
        if actors.is_empty() {
            return;
        }
        self.checkpoint();
        let mut ids = Vec::new();
        for mut copy in actors {
            copy.name = self.world.unique_name(&copy.name);
            copy.transform.position.x += 1.0;
            ids.push(self.world.spawn(copy));
        }
        self.select_many(ids);
    }

    pub fn copy_selected(&mut self) {
        let actors: Vec<Actor> = self.selection().into_iter().filter_map(|id| self.world.get(id).map(|a| a.fresh_copy())).collect();
        if actors.is_empty() {
            return;
        }
        let msg = format!("Copied {}", actors.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "));
        self.clipboard = actors;
        self.pastes = 0;
        self.world.log(msg);
    }

    pub fn cut_selected(&mut self) {
        if self.selected.is_none() {
            return;
        }
        self.copy_selected();
        self.pastes = 0;
        self.delete_selected();
    }

    pub fn paste(&mut self, at: Option<Vec3>) {
        if self.clipboard.is_empty() {
            self.world.log("Nothing to paste: select an actor and press Ctrl+C first");
            return;
        }
        let mut actors = self.clipboard.clone();
        self.checkpoint();
        let first = actors[0].transform.position;
        let offset = match at {
            Some(p) => {
                let mut pos = Vec3::new(p.x, p.y + physics_half_height(&actors[0]), p.z);
                if self.snap.on {
                    pos.x = Snap::round(pos.x, self.snap.grid);
                    pos.z = Snap::round(pos.z, self.snap.grid);
                }
                pos - first
            }
            None => {
                self.pastes += 1;
                Vec3::X * self.pastes as f32
            }
        };
        let mut ids = Vec::new();
        let mut names = Vec::new();
        for a in &mut actors {
            a.transform.position += offset;
            a.name = self.world.unique_name(&a.name);
            names.push(a.name.clone());
            ids.push(self.world.spawn(a.clone()));
        }
        self.world.log(format!("Pasted {}", names.join(", ")));
        self.select_many(ids);
    }

    fn mouse_point(&self, ctx: &egui::Context) -> Option<Vec3> {
        let pos = ctx.input(|i| i.pointer.hover_pos())?;
        if !self.view_rect.contains(pos) {
            return None;
        }
        let cam = self.cam.clone();
        let proj = viewport::Projector { cam: &cam, rect: self.view_rect };
        Some(self.drop_target(&proj, pos).1)
    }

    pub fn focus_selected(&mut self) {
        let Some(a) = self.selected.and_then(|id| self.world.get(id)) else { return };
        let size = (a.local_half_extents() * a.transform.scale.abs()).length();
        let dist = (size * 3.0).max(4.0);
        let target = a.transform.point(a.local_bounds().0);
        self.cam.position = target - self.cam.forward() * dist;
    }

    pub fn play(&mut self) {
        if self.playing() {
            return;
        }
        self.script_editor.save_if_changed();
        self.modeling = None;
        self.anim.reset();
        self.world.editor_camera = self.cam.clone();
        self.snapshot = Some(self.world.to_level());
        self.drag = None;
        self.paused = false;
        self.world.log("▶ Play — press Esc to stop");
        self.game = Some(Game::start(&mut self.world, self.registry.clone()));
    }

    pub fn stop(&mut self) {
        let Some(mut game) = self.game.take() else { return };
        game.stop(&mut self.world);
        crate::audio::stop_all();
        if let Some(lvl) = self.snapshot.take() {
            self.restore(lvl);
        }
        self.world.log("■ Stopped");
    }

    pub(super) fn switch_play_level(&mut self, name: &str) {
        let Some(game) = self.game.as_mut() else { return };
        if let Err(e) = game.switch_level(&mut self.world, name) {
            self.world.log(e.clone());
            self.world.print(e);
        }
        if self.selected.is_some_and(|id| self.world.get(id).is_none()) {
            self.selected = None;
        }
    }

    fn restart(&mut self) {
        self.stop();
        self.play();
    }

    pub fn save(&mut self) {
        if self.playing() {
            self.world.log("Stop playing before saving.");
            return;
        }
        if !self.named {
            self.ask_for_name();
            return;
        }
        self.world.editor_camera = self.cam.clone();
        let path = self.level_path.clone();
        match self.world.to_level().save(&path) {
            Ok(()) => {
                self.dirty = false;
                self.world.log(format!("Saved {path}"));
                toast::ok(format!("Saved {path}"));
            }
            Err(e) => {
                toast::error(format!("Couldn't save: {e}"));
                self.world.log(format!("ERROR: {e}"));
            }
        }
    }

    pub fn open(&mut self, path: &str) {
        self.stop();
        self.modeling = None;
        self.anim.reset();
        match Level::load(path) {
            Ok(level) => {
                let log = std::mem::take(&mut self.world.log);
                self.world = World::from_level(level);
                self.world.log = log;
                self.cam = self.world.editor_camera.clone();
                self.level_path = path.to_string();
                self.selected = None;
                self.named = true;
                self.undo.clear();
                self.redo.clear();
                self.dirty = false;
                self.world.log(format!("Opened {path}"));
                toast::info(format!("Opened {path}"));
            }
            Err(e) => {
                toast::error(format!("Couldn't open {path}: {e}"));
                self.world.log(format!("ERROR: {e}"));
            }
        }
    }

    pub fn open_demo(&mut self, demo: &crate::demos::Demo) {
        self.stop();
        self.modeling = None;
        self.anim.reset();
        let log = std::mem::take(&mut self.world.log);
        self.world = demo.world();
        self.world.log = log;
        self.anim.invalidate();
        self.cam = self.world.editor_camera.clone();
        self.level_path = demo.file.to_string();
        self.named = false;
        self.selected = None;
        self.undo.clear();
        self.redo.clear();
        self.dirty = false;
        self.world.log(format!("Opened demo \"{}\" (Save writes {})", demo.name, demo.file));
    }

    pub(super) fn note(&mut self, kind: toast::Kind, text: impl Into<String>) {
        let text = text.into();
        toast::push(text.clone(), kind);
        self.world.log(if kind == toast::Kind::Error { format!("ERROR: {text}") } else { text });
    }

    pub fn new_level(&mut self) {
        if self.new_level_window.is_none() {
            self.new_level_window = Some(new_level::NewLevel::default());
        }
    }

    fn new_level_ui(&mut self, ctx: &egui::Context) {
        let Some(w) = self.new_level_window.as_mut() else { return };
        match w.ui(ctx, |file| std::path::Path::new(file).exists()) {
            Some(true) => {
                let opts = self.new_level_window.take().unwrap();
                self.create_level(&opts);
            }
            Some(false) => self.new_level_window = None,
            None => {}
        }
    }

    fn create_level(&mut self, opts: &new_level::NewLevel) {
        self.modeling = None;
        self.anim.reset();
        self.stop();
        self.checkpoint();
        let log = std::mem::take(&mut self.world.log);
        self.world = opts.build();
        self.world.log = log;
        self.anim.invalidate();
        self.cam = self.world.editor_camera.clone();
        self.selected = None;
        let name = opts.name.trim();
        if name.is_empty() {
            self.level_path = "Levels/untitled.ron".into();
            self.named = false;
            self.dirty = false;
            self.note(toast::Kind::Info, "New level (you'll name it when you save)");
        } else {
            self.level_path = level_file_for(name);
            self.named = true;
            self.dirty = true;
            self.save();
            self.world.log(format!("New level: {}", self.level_path));
        }
    }

    fn ask_for_name(&mut self) {
        if self.playing() {
            self.world.log("Stop playing before saving.");
            return;
        }
        let name = self.world.name.trim();
        let suggested = if name.is_empty() || name == "Starter Level" || name == "Untitled" { String::new() } else { name.to_string() };
        self.naming = Some(suggested);
    }

    fn save_named(&mut self, name: &str) {
        self.level_path = level_file_for(name);
        self.world.name = name.trim().to_string();
        self.named = true;
        self.save();
        if self.dirty {
            return;
        }
        if std::mem::take(&mut self.launch_after_naming) {
            self.launch_standalone();
        }
    }

    fn naming_windows(&mut self, ctx: &egui::Context) {
        if let Some((mut name, actor)) = self.new_script.take() {
            let mut keep = true;
            let mut create = false;
            let existing = self.registry.script_names();
            egui::Window::new("Name Your Script")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label("What should the script be called?");
                    let edit = ui.add(egui::TextEdit::singleline(&mut name).hint_text("e.g. Door, Spinning Coin").desired_width(280.0));
                    if !edit.has_focus() && name.is_empty() {
                        edit.request_focus();
                    }
                    let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let mut valid = false;
                    match new_script::type_name(&name) {
                        Some(ty) => {
                            let file = crate::rhai_script::file(&ty);
                            if file.exists() || existing.iter().any(|s| s.eq_ignore_ascii_case(&ty)) {
                                ui.label(egui::RichText::new(format!("There's already a script called {ty}.")).color(egui::Color32::from_rgb(255, 180, 80)).small());
                            } else {
                                valid = true;
                                ui.label(egui::RichText::new(format!("Creates {}", file.display().to_string().replace('\\', "/"))).weak().small());
                            }
                        }
                        None if !name.trim().is_empty() => {
                            ui.label(egui::RichText::new("Start with a letter; use letters, numbers and spaces.").color(egui::Color32::from_rgb(255, 180, 80)).small());
                        }
                        None => {}
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(valid, egui::Button::new("Create")).clicked() || (entered && valid) {
                            create = true;
                        }
                        if ui.button("Cancel").clicked() {
                            keep = false;
                        }
                    });
                });
            if create {
                let ty = new_script::type_name(&name).unwrap();
                match new_script::create(&ty) {
                    Ok(file) => {
                        if let Some(id) = actor {
                            self.checkpoint();
                            if let Some(a) = self.world.get_mut(id) {
                                a.scripts.push(ty.clone());
                            }
                            self.dirty = true;
                        }
                        self.note(toast::Kind::Ok, format!("Created the script {ty} ({})", file.display()));
                        self.world.log("Write what it does in the Script Editor, then press Play to try it.");
                        self.script_editor.open_file(&file);
                    }
                    Err(e) => self.note(toast::Kind::Error, format!("Couldn't create the script: {e}")),
                }
            } else if keep {
                self.new_script = Some((name, actor));
            }
        }

        if let Some(mut name) = self.naming.take() {
            let mut keep = true;
            let mut save = false;
            egui::Window::new("Name Your Level")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label("Give your level a name before saving it:");
                    let edit = ui.add(egui::TextEdit::singleline(&mut name).hint_text("e.g. Castle Escape").desired_width(280.0));
                    if !edit.has_focus() && name.is_empty() {
                        edit.request_focus();
                    }
                    let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let valid = !crate::export::safe_name(&name).is_empty() && !name.trim().is_empty();
                    let file = level_file_for(&name);
                    if valid {
                        ui.label(egui::RichText::new(format!("Saves as {file}")).weak().small());
                        if Path::new(&file).exists() {
                            ui.label(
                                egui::RichText::new("A level with this name already exists: saving replaces it.")
                                    .color(egui::Color32::from_rgb(255, 180, 80))
                                    .small(),
                            );
                        }
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(valid, egui::Button::new("Save")).clicked() || (entered && valid) {
                            save = true;
                        }
                        if ui.button("Cancel").clicked() {
                            keep = false;
                        }
                    });
                });
            if save {
                self.save_named(&name);
            } else if keep {
                self.naming = Some(name);
            } else {
                self.launch_after_naming = false;
            }
        }

        if let Some(file) = self.confirm_delete.clone() {
            let mut keep = true;
            egui::Window::new("Delete Level?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(format!("Delete {file}?"));
                    ui.label(
                        egui::RichText::new("The file is deleted for good: this can't be undone.")
                            .color(egui::Color32::from_rgb(255, 180, 80)),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let delete = egui::Button::new(egui::RichText::new("Delete").strong().color(egui::Color32::WHITE))
                            .fill(egui::Color32::from_rgb(170, 45, 45));
                        if ui.add(delete).clicked() {
                            match std::fs::remove_file(&file) {
                                Ok(()) => {
                                    self.world.log(format!("Deleted {file}"));
                                    toast::ok(format!("Deleted {file}"));
                                    if same_level(&file, &self.level_path) {
                                        self.named = false;
                                        self.dirty = true;
                                    }
                                    if self.file_text == file {
                                        self.file_text.clear();
                                    }
                                }
                                Err(e) => {
                                    toast::error(format!("Couldn't delete {file}: {e}"));
                                    self.world.log(format!("ERROR: could not delete {file}: {e}"));
                                }
                            }
                            keep = false;
                        }
                        if ui.button("Cancel").clicked() {
                            keep = false;
                        }
                    });
                });
            if !keep {
                self.confirm_delete = None;
            }
        }
    }

    fn script_editor_window(&mut self, ctx: &egui::Context) {
        let action = self.script_editor.ui(ctx);
        if std::mem::take(&mut self.script_editor.want_new) {
            self.new_script = Some((String::new(), None));
        }
        if action == code_editor::Action::Play {
            if self.playing() {
                self.stop();
            }
            self.play();
        }
    }

    pub(super) fn edit_script(&mut self, name: Option<&str>) {
        match name.map(crate::rhai_script::file) {
            Some(f) if f.is_file() => self.script_editor.open_file(&f),
            _ => self.script_editor.open = true,
        }
    }

    fn launch_standalone(&mut self) {
        if !self.named {
            self.launch_after_naming = true;
            self.ask_for_name();
            return;
        }
        self.script_editor.save_if_changed();
        self.save();
        if self.dirty {
            return;
        }
        match std::env::current_exe() {
            Ok(exe) => match std::process::Command::new(exe).arg("--play").arg(&self.level_path).spawn() {
                Ok(_) => self.world.log("Launched standalone game"),
                Err(e) => {
                    toast::error(format!("Couldn't launch the game: {e}"));
                    self.world.log(format!("ERROR: could not launch: {e}"));
                }
            },
            Err(e) => {
                toast::error(format!("Couldn't launch the game: {e}"));
                self.world.log(format!("ERROR: {e}"));
            }
        }
    }


    fn setup_style(&mut self, ctx: &egui::Context) {
        if self.styled {
            return;
        }
        self.styled = true;
        ctx.set_visuals(egui::Visuals::dark());
        ctx.all_styles_mut(|s| {
            s.spacing.item_spacing = egui::vec2(6.0, 5.0);
            s.spacing.button_padding = egui::vec2(8.0, 3.0);
        });
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, dt: f32) {
        let ctx = ui.ctx().clone();
        self.setup_style(&ctx);
        self.shortcuts(&ctx);
        self.sync_rest_pose();
        if self.presence.is_some() {
            let status = self.presence_status();
            if let Some(p) = self.presence.as_mut() {
                p.set(status);
            }
        }
        if self.files_hovering {
            egui::Area::new(egui::Id::new("rustez_file_drop"))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(&ctx, |ui| {
                    egui::Frame::popup(ui.style()).inner_margin(24.0).show(ui, |ui| {
                        ui.heading("Drop to import");
                        ui.label("Images and texture folders go to Textures/");
                        ui.label("Models go to Models/, levels go to Levels/ (and open)");
                    });
                });
        }

        egui::Panel::top("rustez_top").show_inside(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("rustez_log")
            .resizable(true)
            .default_size(240.0)
            .show_inside(ui, |ui| self.bottom_panel(ui));
        egui::Panel::left("rustez_place")
            .resizable(true)
            .default_size(190.0)
            .show_inside(ui, |ui| self.place_actors(ui));
        egui::Panel::right("rustez_right")
            .resizable(true)
            .default_size(330.0)
            .show_inside(ui, |ui| {
                egui::Panel::top("rustez_outliner")
                    .resizable(true)
                    .default_size(230.0)
                    .show_inside(ui, |ui| self.outliner(ui));
                egui::CentralPanel::default_margins().show_inside(ui, |ui| self.details(ui));
            });
        egui::CentralPanel::no_frame().show_inside(ui, |ui| self.viewport(ui, dt));

        self.windows(&ctx);

        self.typing = ctx.egui_wants_keyboard_input();
        if !ctx.input(|i| i.pointer.any_down()) && !ctx.egui_wants_keyboard_input() {
            self.edit_gesture = false;
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        use egui::Key;
        let (cmd, pressed, special, events) = ctx.input(|i| {
            let keys = [Key::Z, Key::Y, Key::S, Key::D, Key::Delete, Key::F5, Key::Escape, Key::F1, Key::O, Key::N, Key::C, Key::X, Key::V];
            let special = [Key::Copy, Key::Cut, Key::Paste].map(|k| i.key_pressed(k));
            let copy_events = [
                i.events.iter().any(|e| matches!(e, egui::Event::Copy)),
                i.events.iter().any(|e| matches!(e, egui::Event::Cut)),
                i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))),
            ];
            (i.modifiers.command, keys.map(|k| i.key_pressed(k)), special, copy_events)
        });
        let [z, y, s, d, del, f5, esc, f1, o, n, c, x, v] = pressed;
        let tab = std::mem::take(&mut self.tab_pressed);
        let copy = (cmd && c) || special[0] || events[0];
        let cut = (cmd && x) || special[1] || events[1];
        let paste = (cmd && v) || special[2] || events[2];
        if f5 {
            if self.playing() { self.stop() } else { self.play() }
        }
        if esc && self.playing() {
            self.stop();
            return;
        }
        if f1 {
            self.show_help = !self.show_help;
        }
        if ctx.input(|i| i.key_pressed(Key::F2)) {
            self.show_script_help = !self.show_script_help;
        }
        if self.playing() {
            return;
        }
        if tab {
            self.anim.pose_mode = false;
            if self.modeling.is_some() { self.stop_modeling() } else { self.start_modeling() }
        }
        let dialog = self.new_level_window.is_some() || self.new_script.is_some() || self.confirm_delete.is_some();
        if esc && !dialog {
            if let Some(m) = self.modeling.as_mut().filter(|m| !m.faces.is_empty()) {
                m.faces.clear();
            } else if self.modeling.is_some() {
                self.stop_modeling();
            } else if self.anim.open && self.anim.key.is_some() {
                self.anim.key = None;
            } else if self.anim.pose_mode {
                self.anim.pose_mode = false;
            } else {
                self.selected = None;
                self.ui_drag = None;
            }
        }
        if cmd && z {
            self.undo();
        }
        if cmd && y {
            self.redo();
        }
        if cmd && s {
            self.save();
        }
        if cmd && d && self.modeling.is_none() {
            self.duplicate_selected();
        }
        if cmd && o {
            self.file_dialog = Some(FileDialog::Open);
        }
        if cmd && n {
            self.new_level();
        }
        let key_selected = self.modeling.is_none() && self.anim_key_shortcut(del, copy, paste);
        if del && self.modeling.is_none() && !key_selected {
            self.delete_selected();
        }
        if self.modeling.is_none() && !key_selected {
            if copy {
                self.copy_selected();
            }
            if cut {
                self.cut_selected();
            }
            if paste {
                let at = self.mouse_point(ctx);
                self.paste(at);
            }
        }
    }

    fn windows(&mut self, ctx: &egui::Context) {
        self.export_window(ctx);
        self.naming_windows(ctx);
        self.new_level_ui(ctx);
        self.updates_ui(ctx);
        self.close_ui(ctx);
        self.toasts.ui(ctx, self.view_rect);
        self.script_editor_window(ctx);
        self.animation_window(ctx);
        self.vr_window(ctx);
        let mut open = self.show_help;
        egui::Window::new("RustEZ Controls").open(&mut open).collapsible(false).default_width(420.0).show(ctx, |ui| {
            help_text(ui);
        });
        self.show_help = open;

        let mut open = self.show_script_help;
        egui::Window::new("Scripting Help")
            .open(&mut open)
            .default_size([760.0, 520.0])
            .min_width(560.0)
            .max_width(1100.0)
            .resizable(true)
            .show(ctx, |ui| self.script_help.ui(ui));
        self.show_script_help = open;

        if let Some(kind) = self.file_dialog.clone() {
            let mut keep = true;
            let title = if kind == FileDialog::Open { "Open Level" } else { "Save Level As" };
            let mut open_demo = None;
            egui::Window::new(title).collapsible(false).default_width(420.0).show(ctx, |ui| {
                if kind == FileDialog::Open {
                    ui.label(egui::RichText::new("Demo Levels").strong().size(15.0));
                    ui.label(egui::RichText::new("Built-in examples. Saving one writes a copy to Levels/.").weak().small());
                    ui.add_space(2.0);
                    for (i, demo) in crate::demos::list().iter().enumerate() {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let open = egui::Button::new(egui::RichText::new("▶ Open").strong())
                                    .fill(egui::Color32::from_rgb(45, 110, 60));
                                if ui.add(open).clicked() {
                                    open_demo = Some(i);
                                }
                                ui.vertical(|ui| {
                                    ui.label(egui::RichText::new(demo.name).strong());
                                    ui.label(egui::RichText::new(demo.description).weak());
                                });
                            });
                        });
                    }
                    ui.add_space(4.0);
                    ui.separator();
                    ui.label(egui::RichText::new("Your Levels").strong().size(15.0));
                    let found = find_levels();
                    if found.is_empty() {
                        ui.label(egui::RichText::new("No saved levels yet. Use File > Save to make one.").weak());
                    }
                    for f in found {
                        ui.horizontal(|ui| {
                            let del = ui.small_button("🗑").on_hover_text("Delete this level (asks first)");
                            if ui.selectable_label(self.file_text == f, &f).clicked() {
                                self.file_text = f.clone();
                            }
                            if del.clicked() {
                                self.confirm_delete = Some(f.clone());
                            }
                        });
                    }
                    ui.separator();
                }
                ui.label("Level file path:");
                ui.text_edit_singleline(&mut self.file_text);
                if kind == FileDialog::Open && self.dirty {
                    ui.label(
                        egui::RichText::new("You have unsaved changes; opening a level discards them.")
                            .color(egui::Color32::from_rgb(255, 180, 80))
                            .small(),
                    );
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let ok = if kind == FileDialog::Open { "Open" } else { "Save" };
                    if ui.button(ok).clicked() {
                        let path = self.file_text.trim().to_string();
                        if !path.is_empty() {
                            if kind == FileDialog::Open {
                                self.open(&path);
                            } else {
                                self.level_path = path;
                                self.named = true;
                                self.save();
                            }
                            keep = false;
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                });
            });
            if let Some(i) = open_demo {
                self.open_demo(&crate::demos::list()[i]);
                keep = false;
            }
            if !keep {
                self.file_dialog = None;
            }
        }
    }
}

fn physics_half_height(a: &Actor) -> f32 {
    match crate::physics::bounds_of(a) {
        Some(crate::physics::Bounds::Box { half, .. }) => half.y,
        Some(crate::physics::Bounds::Sphere { radius, .. }) => radius,
        None => 0.0,
    }
}

pub(super) fn find_levels() -> Vec<String> {
    let mut out = Vec::new();
    for dir in [crate::paths::LEVEL_DIR, "."] {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "ron") && !(dir == "." && p.file_name().is_some_and(|n| n == crate::export::SETTINGS_FILE)) {
                    let s = if dir == "." {
                        p.file_name().unwrap().to_string_lossy().to_string()
                    } else {
                        Path::new(dir).join(p.file_name().unwrap()).to_string_lossy().replace('\\', "/")
                    };
                    out.push(s);
                }
            }
        }
    }
    out.sort();
    out
}

fn help_text(ui: &mut egui::Ui) {
    let rows = [
        ("Viewport", ""),
        ("Right mouse + drag", "Look around"),
        ("Right mouse + W A S D", "Fly (Q/E down/up, scroll = speed)"),
        ("Middle mouse + drag", "Pan"),
        ("Scroll wheel", "Move forward / back"),
        ("Left click", "Select actor"),
        ("Drag gizmo arrows", "Move / rotate / scale (Shift = uniform scale)"),
        ("W / E / R", "Move / Rotate / Scale gizmo"),
        ("T", "Pivot mode: drag the pivot (snaps to the orange dots)"),
        ("Ctrl while dragging", "Flip snapping on/off for that drag"),
        ("F", "Focus selected actor"),
        ("F2", "Scripting help (callbacks, Ctx, examples)"),
        ("Drag from Content Browser", "Texture onto an actor; model or prefab into the level"),
        ("Modeling (Tab)", ""),
        ("Tab / Esc", "Start / stop modeling the selected mesh"),
        ("1 / 2", "Pick points / faces (Shift+click adds)"),
        ("W / Q / R", "Move / Rotate / Scale the selection"),
        ("E / I / D", "Extrude / Inset / Subdivide faces"),
        ("M / N / X", "Merge points / Flip faces / Delete"),
        ("S / B", "Smooth the whole mesh (rounder) / Round its edges"),
        ("O / L", "Spherize (push onto a ball) / Relax (even out bumps)"),
        ("A", "Select all / none"),
        ("Animation & Rigs", ""),
        ("Details > ➕ Component", "Add Animation (clips) or Rig (bones) to an actor"),
        ("🔗 Pose Mode", "Click a bone; E rotates it, W moves it (the mesh follows); Esc exits"),
        ("Shift+W / ✏ Edit Bones", "In Pose Mode: drag a bone tip to place the bone (rest pose only)"),
        ("Animation Editor", "🔑 Key records the actor or selected bone at the playhead"),
        ("⏺ Record from VR", "With SteamVR running: headset drives the body and Head bone, controllers drive Hand.L and Hand.R"),
        ("Timeline", "Drag ♦ keys (Shift = no snap); Delete / Ctrl+C / Ctrl+V on the selected key"),
        ("Editing", ""),
        ("Shift+click", "Add to / remove from the selection (viewport or Outliner)"),
        ("Delete", "Delete selected"),
        ("Ctrl+D", "Duplicate"),
        ("Ctrl+C / Ctrl+X / Ctrl+V", "Copy / Cut / Paste (pastes under the mouse)"),
        ("Ctrl+Z / Ctrl+Y", "Undo / Redo"),
        ("Ctrl+S / Ctrl+O / Ctrl+N", "Save / Open / New level"),
        ("Playing", ""),
        ("F5", "Play / Stop"),
        ("Esc", "Stop playing"),
        ("W A S D + Space", "Move and jump (Player Movement)"),
        ("Right mouse + drag", "Orbit the camera (Play in editor)"),
        ("Mouse", "Look around (standalone game, cursor hidden)"),
        ("Esc", "Pause menu (standalone game)"),
    ];
    egui::Grid::new("help_grid").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
        for (k, v) in rows {
            if v.is_empty() {
                ui.strong(k);
                ui.label("");
            } else {
                ui.monospace(k);
                ui.label(v);
            }
            ui.end_row();
        }
    });
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Snap {
    pub on: bool,
    pub grid: f32,
    pub angle: f32,
    pub scale: f32,
    pub edges: bool,
}

impl Default for Snap {
    fn default() -> Self {
        Self { on: true, grid: 0.5, angle: 15.0, scale: 0.25, edges: true }
    }
}

impl Snap {
    pub fn active(self, ctx: &egui::Context) -> bool {
        self.on != ctx.input(|i| i.modifiers.ctrl)
    }

    pub fn round(v: f32, step: f32) -> f32 {
        if step > 0.0 { (v / step).round() * step } else { v }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.on, "Snap")
            .on_hover_text("Snap moves, turns and scaling to steps.\nTurn off for free movement, or hold Ctrl while dragging to flip it.");
        let label = if self.on { format!("{} m · {}°", trim(self.grid), trim(self.angle)) } else { "Off".to_string() };
        ui.menu_button(label, |ui| {
            ui.set_min_width(150.0);
            ui.strong("Move");
            for g in [0.05, 0.1, 0.25, 0.5, 1.0, 2.0, 5.0] {
                if ui.selectable_label(self.on && self.grid == g, format!("{} m", trim(g))).clicked() {
                    self.grid = g;
                    self.on = true;
                }
            }
            ui.separator();
            ui.strong("Rotate");
            for a in [1.0, 5.0, 15.0, 45.0, 90.0] {
                if ui.selectable_label(self.on && self.angle == a, format!("{}°", trim(a))).clicked() {
                    self.angle = a;
                    self.on = true;
                }
            }
            ui.separator();
            ui.strong("Scale");
            for s in [0.05, 0.1, 0.25, 0.5, 1.0] {
                if ui.selectable_label(self.on && self.scale == s, trim(s)).clicked() {
                    self.scale = s;
                    self.on = true;
                }
            }
            ui.separator();
            if ui.selectable_label(!self.on, "No snapping (free)").clicked() {
                self.on = false;
            }
        })
        .response
        .on_hover_text("Snap step sizes");
    }
}

fn trim(v: f32) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod snap_tests {
    use super::Snap;

    #[test]
    fn snap_steps() {
        assert_eq!(Snap::round(1.3, 0.5), 1.5);
        assert_eq!(Snap::round(1.3, 0.25), 1.25);
        assert_eq!(Snap::round(22.0, 15.0), 15.0);
        assert_eq!(Snap::round(1.37, 0.0), 1.37);
        assert_eq!(super::trim(0.25), "0.25");
        assert_eq!(super::trim(2.0), "2");
    }
}

fn level_file_for(name: &str) -> String {
    format!("{}/{}.ron", crate::paths::LEVEL_DIR, crate::export::safe_name(name))
}

fn same_level(a: &str, b: &str) -> bool {
    let norm = |p: &str| {
        let p = Path::new(p);
        p.canonicalize().unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().replace('\\', "/").to_lowercase()
    };
    norm(a) == norm(b)
}

impl Editor {
    fn presence_status(&self) -> crate::presence::Status {
        let name = self.world.name.trim();
        let level = if !self.named || name.is_empty() { "an untitled level".to_string() } else { name.to_string() };
        let status = |details: String, state: String| crate::presence::Status { details, state };
        if self.playing() {
            return status(format!("Playtesting {level}"), "Pressed Play in the editor".into());
        }
        if let Some(me) = &self.modeling {
            let actor = self.world.get(me.actor).map(|a| a.name.clone()).unwrap_or_else(|| "a mesh".into());
            return status(format!("Modeling {actor}"), format!("In {level}"));
        }
        if self.script_editor.open {
            if let Some(file) = self.script_editor.file.as_ref().and_then(|f| f.file_stem()) {
                return status(format!("Scripting {}", file.to_string_lossy()), format!("In {level}"));
            }
        }
        let n = self.world.actors.len();
        status(format!("Editing {level}"), format!("{n} actor{}", if n == 1 { "" } else { "s" }))
    }
}

impl Editor {
    fn unsaved(&self) -> bool {
        self.dirty || self.script_editor.has_changes()
    }

    pub fn request_close(&mut self) {
        if self.unsaved() {
            self.close_prompt = true;
        } else {
            self.exit = true;
        }
    }

    fn close_ui(&mut self, ctx: &egui::Context) {
        if self.quit_after_save {
            if !self.unsaved() {
                self.exit = true;
            } else if self.naming.is_none() {
                self.quit_after_save = false;
            }
        }
        if !self.close_prompt {
            return;
        }
        let mut what = Vec::new();
        if self.dirty {
            what.push(format!("the level ({})", self.world.name));
        }
        if self.script_editor.has_changes() {
            what.push("a script".to_string());
        }
        egui::Window::new("Are you sure?")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(format!("You have unsaved changes in {}.", what.join(" and ")));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("💾 Save and Exit").clicked() {
                        self.close_prompt = false;
                        self.stop();
                        self.script_editor.save_if_changed();
                        if self.dirty {
                            self.save();
                        }
                        self.quit_after_save = true;
                    }
                    if ui.button("Exit").clicked() {
                        self.exit = true;
                    }
                    if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.close_prompt = false;
                    }
                });
            });
    }
}
