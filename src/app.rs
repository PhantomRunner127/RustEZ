
use std::path::PathBuf;
use std::rc::Rc;

use three_d as td;
use three_d::egui;

use crate::actor::*;
use crate::editor::Editor;
use crate::game::Game;
use crate::input::{Bind, Input, Key};
use crate::math::*;
use crate::prefabs;
use crate::render::Renderer;
use crate::export::GameSettings;
use crate::window::{AppWindow, WindowOptions, center_cursor, set_cursor_captured, toggle_fullscreen};
use crate::script::{Registry, Script};
use crate::world::{Level, World};

pub struct RustEZ {
    title: String,
    registry: Registry,
    input: Input,
    level_path: Option<PathBuf>,
    setup: Option<Box<dyn FnOnce(&mut World)>>,
}

impl RustEZ {
    pub fn new(title: impl Into<String>) -> Self {
        RustEZ {
            title: title.into(),
            registry: Registry::default(),
            input: Input::default(),
            level_path: None,
            setup: None,
        }
    }

    pub fn script<S: Script + Default>(mut self, name: &str) -> Self {
        self.registry.add_script(name, || Box::new(S::default()));
        self
    }

    pub fn script_with<S: Script>(mut self, name: &str, make: impl Fn() -> S + 'static) -> Self {
        self.registry.add_script(name, move || Box::new(make()));
        self
    }

    pub fn prefab(mut self, name: &str, make: impl Fn() -> Actor + 'static) -> Self {
        self.registry.add_prefab(name, "My Prefabs", make);
        self
    }

    pub fn bind(mut self, action: &str, bind: Bind) -> Self {
        self.input.bind(action, bind);
        self
    }

    pub fn level(mut self, path: impl Into<PathBuf>) -> Self {
        self.level_path = Some(path.into());
        self
    }

    pub fn setup(mut self, f: impl FnOnce(&mut World) + 'static) -> Self {
        self.setup = Some(Box::new(f));
        self
    }

    fn load_world(&mut self) -> World {
        if let Some(path) = &self.level_path {
            if crate::pack::is_file(path) {
                match Level::load(path) {
                    Ok(level) => return World::from_level(level),
                    Err(e) => eprintln!("{e}"),
                }
            }
        }
        if let Some(setup) = self.setup.take() {
            let mut world = World::new();
            world.name = self.title.clone();
            setup(&mut world);
            return world;
        }
        starter_world()
    }

    pub fn run(mut self) {
        if self.run_exported_game() {
            return;
        }
        let settings = GameSettings::load(crate::export::SETTINGS_FILE)
            .unwrap_or_else(|_| GameSettings { title: self.title.clone(), window_width: 1600, window_height: 900, ..Default::default() });
        let world = self.load_world();
        run_game(settings, world, Rc::new(self.registry), self.input);
    }

    fn run_exported_game(&mut self) -> bool {
        let Some((dir, settings)) = crate::export::exported_game() else { return false };
        crate::window::hide_own_console();
        let _ = std::env::set_current_dir(&dir);
        for e in crate::pack::mount_dir(std::path::Path::new(crate::export::DATA_DIR)) {
            eprintln!("{e}");
        }
        self.level_path = Some(settings.start_level.clone().into());
        self.title = settings.title.clone();
        let world = self.load_world();
        let registry = Rc::new(std::mem::take(&mut self.registry));
        run_game(settings, world, registry, self.input.clone());
        true
    }

    pub fn run_editor(mut self) {
        if self.run_exported_game() {
            return;
        }
        let args: Vec<String> = std::env::args().collect();
        let arg_path = |p: &String| crate::paths::absolute(p);
        if let Some(i) = args.iter().position(|a| a == "--play") {
            if let Some(path) = args.get(i + 1) {
                self.level_path = Some(arg_path(path));
            }
            return self.run();
        }
        if let Some(path) = args.get(1).filter(|a| a.ends_with(".ron")) {
            self.level_path = Some(arg_path(path));
        }
        crate::paths::enter_root();
        crate::paths::enter_root();
        if args.get(1).is_none_or(|a| !a.ends_with(".ron")) {
            if let Some(last) = crate::paths::last_level() {
                self.level_path = Some(last.into());
            }
        }
        if let Some(p) = &self.level_path {
            self.level_path = Some(crate::paths::relative(p).into());
        }
        let world = self.load_world();
        let path = self
            .level_path
            .clone()
            .unwrap_or_else(|| "Levels/untitled.ron".into())
            .to_string_lossy()
            .replace('\\', "/");
        let title = format!("{} — RustEZ Editor", self.title);
        crate::update::clean_old_updaters();
        let presence = crate::presence::Presence::start();
        let mut editor = Editor::new(world, path, Rc::new(self.registry), self.input);
        editor.presence = Some(presence);

        let window = AppWindow::open(&title).ask_before_close();
        let context = window.context();
        let mut gui = td::GUI::new(&context);
        let mut renderer = Renderer::new(&context);
        let mut remembered = String::new();
        window.run(move |frame| {
            if editor.level_path != remembered && std::path::Path::new(&editor.level_path).is_file() {
                crate::paths::remember_level(&editor.level_path);
                remembered = editor.level_path.clone();
            }
            editor.files_hovering = frame.files_hovering;
            if frame.close_requested {
                editor.request_close();
            }
            if !frame.dropped.is_empty() {
                editor.import_files(frame.dropped);
            }
            let mut fi = frame.input;
            let dt = (fi.elapsed_time / 1000.0) as f32;
            for e in fi.events.iter_mut() {
                if let td::Event::KeyPress { kind: td::Key::Tab, handled, modifiers } = e {
                    if !*handled && !editor.typing && !modifiers.ctrl && !modifiers.alt {
                        *handled = true;
                        editor.tab_pressed = true;
                    }
                }
            }
            gui.update(&mut fi.events, fi.accumulated_time, fi.viewport, fi.device_pixel_ratio, |ui| {
                crate::clipboard::begin(ui.ctx());
                editor.ui(ui, dt);
                crate::clipboard::end(ui.ctx());
            });
            let screen = fi.screen();
            screen.clear(td::ClearState::color_and_depth(0.08, 0.08, 0.09, 1.0, 1.0));
            let viewport = physical_viewport(editor.view_rect, &fi);
            let cam = editor.view_camera();
            renderer.quick = editor.headset_active();
            renderer.render(&screen, viewport, &cam, &editor.world, editor.playing(), !editor.playing());
            editor.headset_frame(&mut renderer, &context);
            if std::mem::take(&mut editor.reload_textures) {
                renderer.reload_textures();
                editor.world.log("Reloaded textures");
            }
            for m in renderer.messages.drain(..) {
                editor.world.log(m);
            }
            screen.write(|| gui.render()).expect("GUI render failed");
            editor.exit
        });
    }
}

fn physical_viewport(rect: egui::Rect, frame: &td::FrameInput) -> td::Viewport {
    if !rect.is_positive() {
        return td::Viewport { x: 0, y: 0, width: 0, height: 0 };
    }
    let s = frame.device_pixel_ratio;
    let h = frame.viewport.height as f32;
    td::Viewport {
        x: (rect.min.x * s).round() as i32,
        y: (h - rect.max.y * s).round() as i32,
        width: (rect.width() * s).round().max(0.0) as u32,
        height: (rect.height() * s).round().max(0.0) as u32,
    }
}

fn run_game(settings: GameSettings, mut world: World, registry: Rc<Registry>, mut input: Input) {
    let mut initial = world.to_level();
    let mut game = Game::start(&mut world, registry.clone());
    let window = AppWindow::open_with(WindowOptions::game(&settings));
    let mut fps = (0.0f32, 0u32, 0.0f32);
    let context = window.context();
    let mut gui = td::GUI::new(&context);
    let mut renderer = Renderer::new(&context);
    let mut view_rect = egui::Rect::NOTHING;
    let mut captured = false;
    let mut menu = false;
    let mut first_frame = true;
    let mut cursor_was_shown = world.cursor_shown();
    window.run(move |frame| {
        let mut fi = frame.input;
        let dt = (fi.elapsed_time / 1000.0) as f32;
        let mut exit = false;
        let mut want_capture = None;
        if first_frame {
            first_frame = false;
            want_capture = Some(!world.cursor_shown());
        }
        if !frame.focused && captured {
            want_capture = Some(false);
            menu = world.settings.pause_menu;
        }
        gui.update(&mut fi.events, fi.accumulated_time, fi.viewport, fi.device_pixel_ratio, |ui| {
            egui::CentralPanel::no_frame().show_inside(ui, |ui| {
                let rect = ui.max_rect();
                view_rect = rect;
                let resp = ui.allocate_rect(rect, egui::Sense::click());
                ui.input(|i| input.update(i, !menu, !menu, Vec2::new(rect.left(), rect.top())));
                input.captured = captured && !menu;
                input.look = if input.captured { frame.raw_mouse * settings.mouse_sensitivity } else { Vec2::ZERO };
                if ui.input(|i| i.key_pressed(Key::F11) || (i.modifiers.alt && i.key_pressed(Key::Enter))) {
                    toggle_fullscreen(frame.window);
                }

                let esc = input.key_pressed(Key::Escape) || input.pad_pressed(crate::gamepad::Pad::Start) || (menu && ui.input(|i| i.key_pressed(Key::Escape)));
                if esc && (world.settings.pause_menu || menu) {
                    menu = !menu;
                    want_capture = Some(!menu && !world.cursor_shown());
                }
                if !menu && !captured && !world.cursor_shown() && resp.clicked() {
                    want_capture = Some(!world.cursor_shown());
                }

                let mut switched = false;
                if let Some(next) = world.take_level_request() {
                    switched = true;
                    match game.switch_level(&mut world, &next) {
                        Ok(level) => initial = level,
                        Err(e) => {
                            world.log(e.clone());
                            world.print(e);
                        }
                    }
                }
                if !menu {
                    game.tick(&mut world, &input, if switched { 0.0 } else { dt });
                }
                if world.restart_requested {
                    game.stop(&mut world);
                    let log = std::mem::take(&mut world.log);
                    world = World::from_level(initial.clone());
                    world.log = log;
                    game = Game::start(&mut world, registry.clone());
                }
                let painter = ui.painter();
                let hits = crate::hud::draw(painter, rect, &world);
                crate::ui_actor::record_hits(&mut world, rect, hits);
                if !menu && frame.focused && world.cursor_shown() != cursor_was_shown {
                    want_capture = Some(!world.cursor_shown());
                }
                cursor_was_shown = world.cursor_shown();
                fps.1 += 1;
                fps.2 += dt;
                if fps.2 >= 0.5 {
                    fps.0 = fps.1 as f32 / fps.2;
                    fps.1 = 0;
                    fps.2 = 0.0;
                }
                if settings.show_fps {
                    painter.text(
                        rect.right_top() + egui::vec2(-10.0, 8.0),
                        egui::Align2::RIGHT_TOP,
                        format!("{:.0} FPS", fps.0),
                        egui::FontId::monospace(13.0),
                        egui::Color32::from_white_alpha(170),
                    );
                }
                if menu {
                    painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(150));
                } else if world.settings.pause_menu {
                    painter.text(
                        rect.right_bottom() - egui::vec2(12.0, 10.0),
                        egui::Align2::RIGHT_BOTTOM,
                        "Esc: menu",
                        egui::FontId::proportional(13.0),
                        egui::Color32::from_white_alpha(110),
                    );
                }
            });
            if menu {
                egui::Window::new(format!("{} (paused)", settings.title))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ui.ctx(), |ui| {
                        ui.set_min_width(240.0);
                        let button = |ui: &mut egui::Ui, text: &str| {
                            ui.add_sized([ui.available_width(), 36.0], egui::Button::new(egui::RichText::new(text).size(17.0)))
                                .clicked()
                        };
                        if button(ui, "▶ Resume") {
                            menu = false;
                            want_capture = Some(!world.cursor_shown());
                        }
                        if button(ui, "⟳ Restart") {
                            world.restart_requested = true;
                            menu = false;
                            want_capture = Some(!world.cursor_shown());
                        }
                        if button(ui, "Quit") {
                            exit = true;
                        }
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new("Mouse: look · WASD: move · Space: jump · Shift: sprint · Ctrl/C: crouch · F11: fullscreen").weak().small());
                        let version = settings.version.trim();
                        let credit: Vec<String> = [(!version.is_empty()).then(|| format!("v{version}")), Some(settings.author.trim().to_string()).filter(|a| !a.is_empty())].into_iter().flatten().collect();
                        if !credit.is_empty() {
                            ui.label(egui::RichText::new(credit.join(" · ")).weak().small());
                        }
                    });
            }
        });
        if let Some(c) = want_capture {
            captured = c && frame.focused;
            set_cursor_captured(frame.window, captured);
        } else if captured {
            center_cursor(frame.window);
        }

        let screen = fi.screen();
        screen.clear(td::ClearState::color_and_depth(0.0, 0.0, 0.0, 1.0, 1.0));
        let cam = game.camera(&world);
        renderer.render(&screen, physical_viewport(view_rect, &fi), &cam, &world, true, false);
        for m in renderer.messages.drain(..) {
            eprintln!("{m}");
            world.log(m);
        }
        screen.write(|| gui.render()).expect("GUI render failed");
        if exit {
            game.stop(&mut world);
        }
        exit
    });
}


pub fn demo_level(w: &mut World) {
    use crate::behavior::Behavior;
    w.name = "Demo".into();
    w.spawn(Actor::cube("Floor").at(0.0, -0.5, 0.0).scaled(30.0, 1.0, 34.0).texture("Textures/floor_tiles", 4.0));
    w.spawn(Actor::sun("Sun").at(0.0, 12.0, 0.0));
    w.spawn(prefabs::player().at(0.0, 0.9, 12.0));

    for i in 0..4 {
        w.spawn(prefabs::coin().at(0.0, 1.0, 8.0 - i as f32 * 2.0).tag("Coin"));
    }

    w.spawn(prefabs::lava().at(0.0, 0.1, -4.0).scaled(30.0, 0.2, 4.0));
    w.spawn(Actor::point_light("Lava Glow", Color::rgb(1.0, 0.45, 0.1), 4.0, 10.0).at(0.0, 2.0, -4.0));
    let mut platform = prefabs::moving_platform().at(-9.0, 1.0, 1.5);
    platform.behaviors = vec![Behavior::MoveBackAndForth { offset: Vec3::new(0.0, 0.0, -11.0), seconds: 4.0 }];
    w.spawn(platform);
    for i in 0..3 {
        w.spawn(prefabs::coin().at(-9.0, 2.4, -1.5 - i as f32 * 3.0));
    }

    w.spawn(prefabs::jump_pad().at(6.0, 0.1, 6.0));
    w.spawn(Actor::cube("Ledge").at(10.0, 5.0, 1.0).scaled(6.0, 0.6, 6.0).color(Color::rgb(0.55, 0.5, 0.65)));
    for i in 0..3 {
        w.spawn(prefabs::coin().at(8.5 + i as f32 * 1.5, 6.3, 1.0));
    }

    for (i, y) in [0.5f32, 1.5, 0.5].iter().enumerate() {
        let x = if i == 2 { -5.0 } else { -6.1 };
        w.spawn(Actor::cube("Crate").at(x, *y, 10.0).texture("Textures/wood_crate", 1.0).with_physics());
    }

    w.spawn(prefabs::enemy().at(-5.0, 0.5, -11.0));
    let mut spawner = prefabs::ball_spawner().at(6.0, 9.0, -10.0);
    spawner.behaviors = vec![Behavior::Spawner { prefab: "Ball".into(), interval: 1.2, max: 15 }];
    w.spawn(spawner);
    w.spawn(prefabs::goal().at(0.0, 0.15, -13.5));
    w.spawn(Actor::point_light("Goal Light", Color::rgb(0.4, 1.0, 0.5), 4.0, 8.0).at(0.0, 2.5, -13.5));
    w.spawn(Actor::cylinder("Pillar").at(-3.0, 2.0, -13.5).scaled(0.8, 4.0, 0.8).color(Color::LIGHT_GRAY).metallic(0.2, 0.4));
    w.spawn(Actor::cylinder("Pillar").at(3.0, 2.0, -13.5).scaled(0.8, 4.0, 0.8).color(Color::LIGHT_GRAY).metallic(0.2, 0.4));

    w.editor_camera.position = Vec3::new(14.0, 14.0, 22.0);
    w.editor_camera.look_at(Vec3::new(0.0, 0.0, 0.0));
}

pub fn starter_world() -> World {
    let mut w = World::new();
    w.name = "Starter Level".into();
    w.spawn(Actor::cube("Floor").at(0.0, -0.5, 0.0).scaled(40.0, 1.0, 40.0).texture("Textures/floor_tiles", 4.0));
    w.spawn(Actor::sun("Sun").at(0.0, 10.0, 0.0));
    w.spawn(prefabs::player().at(0.0, 0.9, 6.0));
    w.spawn(Actor::cube("Box").at(-4.0, 1.0, 0.0).scaled(2.0, 2.0, 2.0).color(Color::rgb(0.85, 0.35, 0.25)));
    w.spawn(Actor::sphere("Ball").at(3.0, 0.75, -1.0).scaled(1.5, 1.5, 1.5).color(Color::rgb(0.3, 0.6, 0.95)).metallic(0.6, 0.25));
    for i in 0..3 {
        w.spawn(prefabs::coin().at(-2.0 + i as f32 * 2.0, 1.0, -4.0));
    }
    w.editor_camera.position = Vec3::new(0.0, 9.0, 18.0);
    w.editor_camera.look_at(Vec3::new(0.0, 0.0, 0.0));
    w
}
