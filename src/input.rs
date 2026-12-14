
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
    Pad(crate::gamepad::Pad),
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
    pub pad: crate::gamepad::PadState,
    pad_prev: HashSet<crate::gamepad::Pad>,
    pub pad_look: Vec2,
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
            pad: Default::default(),
            pad_prev: HashSet::new(),
            pad_look: Vec2::ZERO,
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
        use crate::gamepad::Pad as P;
        i.bind("Jump", Pad(P::South));
        i.bind("Fire", Pad(P::RightTrigger));
        i.bind("Interact", Pad(P::West));
        i.bind("MoveForward", Pad(P::Up));
        i.bind("MoveBack", Pad(P::Down));
        i.bind("MoveLeft", Pad(P::Left));
        i.bind("MoveRight", Pad(P::Right));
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
                Bind::Pad(p) => self.pad.down.contains(p),
            })
        })
    }

    pub fn action_pressed(&self, action: &str) -> bool {
        self.actions.get(action).is_some_and(|binds| {
            binds.iter().any(|b| match b {
                Bind::Key(k) => self.key_pressed(*k),
                Bind::Mouse(m) => self.mouse_pressed(*m),
                Bind::Pad(p) => self.pad_pressed(*p),
            })
        })
    }

    pub fn axis(&self, negative: &str, positive: &str) -> f32 {
        let keys = (self.action_down(positive) as i32 - self.action_down(negative) as i32) as f32;
        (keys + self.analog(positive) - self.analog(negative)).clamp(-1.0, 1.0)
    }

    pub fn analog(&self, action: &str) -> f32 {
        let s = self.pad.left;
        match action {
            "MoveForward" => s.y.max(0.0),
            "MoveBack" => (-s.y).max(0.0),
            "MoveRight" => s.x.max(0.0),
            "MoveLeft" => (-s.x).max(0.0),
            _ => 0.0,
        }
    }

    pub fn pad_down(&self, p: crate::gamepad::Pad) -> bool {
        self.pad.down.contains(&p)
    }

    pub fn pad_pressed(&self, p: crate::gamepad::Pad) -> bool {
        self.pad.down.contains(&p) && !self.pad_prev.contains(&p)
    }

    pub fn poll_gamepad(&mut self, dt: f32) {
        use crate::gamepad::Pad;
        self.pad_prev = std::mem::take(&mut self.pad.down);
        self.pad = crate::gamepad::poll();
        let r = self.pad.right;
        let rate = 200.0 * dt.clamp(0.0, 0.1);
        self.pad_look = Vec2::new(r.x * rate * r.length().max(0.4), -r.y * rate * 0.75 * r.length().max(0.4));
        if self.pad.down.contains(&Pad::LeftStick) {
            self.shift = true;
        }
        if self.pad.down.contains(&Pad::East) {
            self.ctrl = true;
        }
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
        if keyboard && i.focused {
            self.poll_gamepad(i.stable_dt);
        } else {
            self.pad = Default::default();
            self.pad_prev.clear();
            self.pad_look = Vec2::ZERO;
        }
    }
}
