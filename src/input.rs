
use std::collections::{HashMap, HashSet};

pub use three_d::egui::Key;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

impl MouseButton {
    fn to_egui(self) -> three_d::egui::PointerButton {
        match self {
            MouseButton::Left => three_d::egui::PointerButton::Primary,
            MouseButton::Right => three_d::egui::PointerButton::Secondary,
            MouseButton::Middle => three_d::egui::PointerButton::Middle,
        }
    }
}

use crate::math::Vec2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bind {
    Key(Key),
    Mouse(MouseButton),
}

#[derive(Clone, Debug)]
pub struct Input {
    down: HashSet<Key>,
    pressed: HashSet<Key>,
    released: HashSet<Key>,
    mouse_down: HashSet<MouseButton>,
    mouse_pressed: HashSet<MouseButton>,
    pub mouse_delta: Vec2,
    pub mouse_pos: Vec2,
    pub scroll: f32,
    pub shift: bool,
    pub ctrl: bool,
    pub captured: bool,
    pub look: Vec2,
    actions: HashMap<String, Vec<Bind>>,
}

impl Default for Input {
    fn default() -> Self {
        let mut i = Input {
            down: HashSet::new(),
            pressed: HashSet::new(),
            released: HashSet::new(),
            mouse_down: HashSet::new(),
            mouse_pressed: HashSet::new(),
            mouse_delta: Vec2::ZERO,
            mouse_pos: Vec2::ZERO,
            scroll: 0.0,
            shift: false,
            ctrl: false,
            captured: false,
            look: Vec2::ZERO,
            actions: HashMap::new(),
        };
        use Bind::*;
        i.bind("MoveForward", Key(self::Key::W));
        i.bind("MoveForward", Key(self::Key::ArrowUp));
        i.bind("MoveBack", Key(self::Key::S));
        i.bind("MoveBack", Key(self::Key::ArrowDown));
        i.bind("MoveLeft", Key(self::Key::A));
        i.bind("MoveLeft", Key(self::Key::ArrowLeft));
        i.bind("MoveRight", Key(self::Key::D));
        i.bind("MoveRight", Key(self::Key::ArrowRight));
        i.bind("Jump", Key(self::Key::Space));
        i.bind("Fire", Mouse(MouseButton::Left));
        i.bind("Fire", Key(self::Key::F));
        i.bind("Interact", Key(self::Key::E));
        i
    }
}

impl Input {
    pub fn bind(&mut self, action: &str, bind: Bind) {
        let list = self.actions.entry(action.to_string()).or_default();
        if !list.contains(&bind) {
            list.push(bind);
        }
    }

    pub fn hold(&mut self, key: Key) {
        self.down.insert(key);
    }

    pub fn click(&mut self, button: MouseButton) {
        self.mouse_down.insert(button);
        self.mouse_pressed.insert(button);
    }

    pub fn release(&mut self, key: Key) {
        self.down.remove(&key);
    }

    pub fn key_down(&self, key: Key) -> bool {
        self.down.contains(&key)
    }

    pub fn key_pressed(&self, key: Key) -> bool {
        self.pressed.contains(&key)
    }

    pub fn key_released(&self, key: Key) -> bool {
        self.released.contains(&key)
    }

    pub fn mouse_down(&self, button: MouseButton) -> bool {
        self.mouse_down.contains(&button)
    }

    pub fn mouse_pressed(&self, button: MouseButton) -> bool {
        self.mouse_pressed.contains(&button)
    }

    pub fn action_down(&self, action: &str) -> bool {
        self.actions.get(action).is_some_and(|binds| {
            binds.iter().any(|b| match b {
                Bind::Key(k) => self.key_down(*k),
                Bind::Mouse(m) => self.mouse_down(*m),
            })
        })
    }

    pub fn action_pressed(&self, action: &str) -> bool {
        self.actions.get(action).is_some_and(|binds| {
            binds.iter().any(|b| match b {
                Bind::Key(k) => self.key_pressed(*k),
                Bind::Mouse(m) => self.mouse_pressed(*m),
            })
        })
    }

    pub fn axis(&self, negative: &str, positive: &str) -> f32 {
        (self.action_down(positive) as i32 - self.action_down(negative) as i32) as f32
    }

    pub fn actions(&self) -> &HashMap<String, Vec<Bind>> {
        &self.actions
    }

    pub(crate) fn update(&mut self, i: &three_d::egui::InputState, keyboard: bool, mouse: bool, origin: Vec2) {
        use three_d::egui::Event;
        self.pressed.clear();
        self.released.clear();
        self.mouse_pressed.clear();
        self.mouse_delta = Vec2::ZERO;
        self.scroll = 0.0;
        if keyboard {
            for e in &i.events {
                if let Event::Key { key, pressed, repeat, .. } = e {
                    if *pressed {
                        if !repeat {
                            self.pressed.insert(*key);
                        }
                        self.down.insert(*key);
                    } else {
                        self.down.remove(key);
                        self.released.insert(*key);
                    }
                }
            }
            self.shift = i.modifiers.shift;
            self.ctrl = i.modifiers.command;
        } else {
            self.down.clear();
            self.shift = false;
            self.ctrl = false;
        }
        if !i.focused {
            self.down.clear();
        }
        let buttons = [MouseButton::Left, MouseButton::Right, MouseButton::Middle];
        for b in buttons {
            let is_down = mouse && i.pointer.button_down(b.to_egui());
            if is_down && !self.mouse_down.contains(&b) && i.pointer.button_pressed(b.to_egui()) {
                self.mouse_pressed.insert(b);
            }
            if is_down {
                self.mouse_down.insert(b);
            } else {
                self.mouse_down.remove(&b);
            }
        }
        if mouse {
            let d = i.pointer.delta();
            self.mouse_delta = Vec2::new(d.x, d.y);
            if let Some(p) = i.pointer.hover_pos() {
                self.mouse_pos = Vec2::new(p.x, p.y) - origin;
            }
            self.scroll = i.smooth_scroll_delta.y;
        }
    }
}
