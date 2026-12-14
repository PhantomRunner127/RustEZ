use std::cell::RefCell;
use std::collections::HashSet;

use crate::math::Vec2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pad {
    South,
    East,
    West,
    North,
    LeftBumper,
    RightBumper,
    LeftTrigger,
    RightTrigger,
    Select,
    Start,
    LeftStick,
    RightStick,
    Up,
    Down,
    Left,
    Right,
}

impl Pad {
    pub const ALL: [Pad; 16] = [
        Pad::South,
        Pad::East,
        Pad::West,
        Pad::North,
        Pad::LeftBumper,
        Pad::RightBumper,
        Pad::LeftTrigger,
        Pad::RightTrigger,
        Pad::Select,
        Pad::Start,
        Pad::LeftStick,
        Pad::RightStick,
        Pad::Up,
        Pad::Down,
        Pad::Left,
        Pad::Right,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Pad::South => "A",
            Pad::East => "B",
            Pad::West => "X",
            Pad::North => "Y",
            Pad::LeftBumper => "LB",
            Pad::RightBumper => "RB",
            Pad::LeftTrigger => "LT",
            Pad::RightTrigger => "RT",
            Pad::Select => "Back",
            Pad::Start => "Start",
            Pad::LeftStick => "LS",
            Pad::RightStick => "RS",
            Pad::Up => "DpadUp",
            Pad::Down => "DpadDown",
            Pad::Left => "DpadLeft",
            Pad::Right => "DpadRight",
        }
    }

    pub fn from_name(name: &str) -> Option<Pad> {
        let n = name.trim().to_lowercase().replace([' ', '_', '-'], "");
        let alias = match n.as_str() {
            "cross" | "south" => Some(Pad::South),
            "circle" | "east" => Some(Pad::East),
            "square" | "west" => Some(Pad::West),
            "triangle" | "north" => Some(Pad::North),
            "l1" | "leftbumper" => Some(Pad::LeftBumper),
            "r1" | "rightbumper" => Some(Pad::RightBumper),
            "l2" | "lefttrigger" => Some(Pad::LeftTrigger),
            "r2" | "righttrigger" => Some(Pad::RightTrigger),
            "select" | "share" | "view" => Some(Pad::Select),
            "options" | "menu" => Some(Pad::Start),
            "l3" => Some(Pad::LeftStick),
            "r3" => Some(Pad::RightStick),
            "up" => Some(Pad::Up),
            "down" => Some(Pad::Down),
            "left" => Some(Pad::Left),
            "right" => Some(Pad::Right),
            _ => None,
        };
        alias.or_else(|| Pad::ALL.into_iter().find(|p| p.name().to_lowercase() == n))
    }
}

#[derive(Clone, Debug, Default)]
pub struct PadState {
    pub connected: bool,
    pub name: String,
    pub down: HashSet<Pad>,
    pub left: Vec2,
    pub right: Vec2,
    pub left_trigger: f32,
    pub right_trigger: f32,
}

struct Pads {
    gilrs: Option<gilrs::Gilrs>,
    tried: bool,
    rumble: Vec<gilrs::ff::Effect>,
}

thread_local! {
    static PADS: RefCell<Pads> = const { RefCell::new(Pads { gilrs: None, tried: false, rumble: Vec::new() }) };
}

fn dead(v: Vec2) -> Vec2 {
    let len = v.length();
    if len < 0.18 { Vec2::ZERO } else { v / len * ((len - 0.18) / 0.82).min(1.0) }
}

pub fn poll() -> PadState {
    PADS.with(|p| {
        let mut p = p.borrow_mut();
        if !p.tried {
            p.tried = true;
            p.gilrs = gilrs::Gilrs::new().ok();
        }
        let Some(g) = p.gilrs.as_mut() else { return PadState::default() };
        while g.next_event().is_some() {}
        let Some((_, pad)) = g.gamepads().find(|(_, pad)| pad.is_connected()) else { return PadState::default() };
        use gilrs::{Axis, Button};
        let map = [
            (Button::South, Pad::South),
            (Button::East, Pad::East),
            (Button::West, Pad::West),
            (Button::North, Pad::North),
            (Button::LeftTrigger, Pad::LeftBumper),
            (Button::RightTrigger, Pad::RightBumper),
            (Button::Select, Pad::Select),
            (Button::Start, Pad::Start),
            (Button::LeftThumb, Pad::LeftStick),
            (Button::RightThumb, Pad::RightStick),
            (Button::DPadUp, Pad::Up),
            (Button::DPadDown, Pad::Down),
            (Button::DPadLeft, Pad::Left),
            (Button::DPadRight, Pad::Right),
        ];
        let mut s = PadState { connected: true, name: pad.name().to_string(), ..Default::default() };
        for (b, k) in map {
            if pad.is_pressed(b) {
                s.down.insert(k);
            }
        }
        let trig = |b: Button| pad.button_data(b).map_or(0.0, |d| d.value());
        s.left_trigger = trig(Button::LeftTrigger2);
        s.right_trigger = trig(Button::RightTrigger2);
        if s.left_trigger > 0.4 {
            s.down.insert(Pad::LeftTrigger);
        }
        if s.right_trigger > 0.4 {
            s.down.insert(Pad::RightTrigger);
        }
        s.left = dead(Vec2::new(pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY)));
        s.right = dead(Vec2::new(pad.value(Axis::RightStickX), pad.value(Axis::RightStickY)));
        s
    })
}

pub fn rumble(strength: f32, seconds: f32) {
    PADS.with(|p| {
        let mut p = p.borrow_mut();
        let Some(g) = p.gilrs.as_mut() else { return };
        let ids: Vec<gilrs::GamepadId> = g.gamepads().filter(|(_, pad)| pad.is_connected() && pad.is_ff_supported()).map(|(id, _)| id).collect();
        if ids.is_empty() {
            return;
        }
        use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder, Replay, Ticks};
        let mag = (strength.clamp(0.0, 1.0) * u16::MAX as f32) as u16;
        let ms = (seconds.clamp(0.0, 5.0) * 1000.0) as u32;
        let effect = EffectBuilder::new()
            .add_effect(BaseEffect { kind: BaseEffectType::Strong { magnitude: mag }, scheduling: Replay { play_for: Ticks::from_ms(ms), ..Default::default() }, ..Default::default() })
            .add_effect(BaseEffect { kind: BaseEffectType::Weak { magnitude: mag }, scheduling: Replay { play_for: Ticks::from_ms(ms), ..Default::default() }, ..Default::default() })
            .gamepads(&ids)
            .finish(g);
        if let Ok(e) = effect {
            let _ = e.play();
            p.rumble.push(e);
            if p.rumble.len() > 4 {
                p.rumble.remove(0);
            }
        }
    })
}
