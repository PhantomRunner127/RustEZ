
use crate::actor::*;
use crate::behavior::Behavior;
use crate::math::*;
use crate::prefabs;
use crate::world::World;

pub struct Demo {
    pub name: &'static str,
    pub description: &'static str,
    pub file: &'static str,
    pub build: fn(&mut World),
}

impl Demo {
    pub fn world(&self) -> World {
        let mut w = World::new();
        (self.build)(&mut w);
        w.name = self.name.to_string();
        w
    }
}

pub fn list() -> Vec<Demo> {
    vec![
        Demo {
            name: "Coin Run",
            description: "Collect coins, cross the lava and reach the goal.",
            file: "Levels/coin_run.ron",
            build: crate::app::demo_level,
        },
        Demo {
            name: "Sky Tower",
            description: "Spiral platforming up to a goal in the sunset.",
            file: "Levels/sky_tower.ron",
            build: sky_tower,
        },
        Demo {
            name: "Physics Playground",
            description: "Crate stacks, bouncing balls, jump pads and a pusher wall.",
            file: "Levels/physics_playground.ron",
            build: physics_playground,
        },
        Demo {
            name: "Night Arena",
            description: "Dodge chasers in the dark and jump to the center goal.",
            file: "Levels/night_arena.ron",
            build: night_arena,
        },
        Demo {
            name: "Starter Level",
            description: "A floor, a player and a few things to play with.",
            file: "Levels/starter.ron",
            build: |w| *w = crate::app::starter_world(),
        },
    ]
}

fn floor(w: &mut World, size: f32, texture: &str, texture_size: f32, color: Color) {
    w.spawn(Actor::cube("Floor").at(0.0, -0.5, 0.0).scaled(size, 1.0, size).texture(texture, texture_size).color(color));
}

pub fn sky_tower(w: &mut World) {
    w.settings.sky_color = Color::rgb(0.98, 0.66, 0.48);
    w.settings.ambient_color = Color::rgb(1.0, 0.8, 0.7);
    w.settings.ambient_intensity = 0.4;
    floor(w, 40.0, "Textures/grass", 3.0, Color::WHITE);
    w.spawn(
        Actor::sun("Sun")
            .at(0.0, 25.0, 0.0)
            .rotated(-28.0, 120.0, 0.0)
            .tap(|a| a.light.as_mut().unwrap().color = Color::rgb(1.0, 0.82, 0.6)),
    );
    w.spawn(prefabs::player().at(11.0, 0.9, 0.0).rotated(0.0, 90.0, 0.0));

    w.spawn(Actor::cylinder("Pillar").at(0.0, 9.5, 0.0).scaled(3.0, 19.0, 3.0).texture("Textures/bricks", 1.5));

    let colors = [Color::hex(0x4FA3E0), Color::hex(0x6CC26C), Color::hex(0xE0A84F), Color::hex(0xD9667A)];
    let count = 13;
    for i in 0..count {
        let angle = (i as f32 * 40.0).to_radians();
        let (x, z) = (angle.cos() * 6.0, angle.sin() * 6.0);
        let y = 0.75 + 1.5 * i as f32;
        let mut p = Actor::cube(format!("Step {}", i + 1))
            .at(x, y, z)
            .scaled(3.0, 0.5, 3.0)
            .color(colors[i % colors.len()]);
        if i == 4 || i == 9 {
            p = p
                .color(Color::rgb(0.2, 0.7, 0.7))
                .behavior(Behavior::MoveBackAndForth { offset: Vec3::new(0.0, 1.2, 0.0), seconds: 2.0 });
        }
        w.spawn(p);
        if i % 2 == 1 {
            w.spawn(prefabs::coin().at(x, y + 1.2, z));
        }
    }

    w.spawn(Actor::cube("Summit").at(0.0, 19.25, 0.0).scaled(5.0, 0.5, 5.0).color(Color::rgb(0.95, 0.92, 0.85)));
    w.spawn(prefabs::goal().at(0.0, 19.65, 0.0).tap(|a| {
        a.behaviors = vec![Behavior::Goal { message: "Top of the tower!".into(), next_level: String::new() }];
    }));
    w.spawn(Actor::point_light("Summit Light", Color::rgb(0.5, 1.0, 0.6), 3.0, 8.0).at(0.0, 22.0, 0.0));

    w.editor_camera.position = Vec3::new(22.0, 14.0, 22.0);
    w.editor_camera.look_at(Vec3::new(0.0, 9.0, 0.0));
}

pub fn physics_playground(w: &mut World) {
    floor(w, 36.0, "Textures/floor_tiles", 4.0, Color::WHITE);
    w.spawn(Actor::sun("Sun").at(0.0, 12.0, 0.0));
    w.spawn(prefabs::player().at(0.0, 0.9, 12.0));

    let mut row_y = 0.5;
    for (row, n) in [4, 3, 2, 1].iter().enumerate() {
        for i in 0..*n {
            let x = -8.0 + (i as f32 - (*n as f32 - 1.0) / 2.0) * 1.05;
            let c = if (i + row) % 2 == 0 { Color::WHITE } else { Color::rgb(0.85, 0.78, 0.7) };
            w.spawn(Actor::cube("Crate").at(x, row_y, 0.0).texture("Textures/wood_crate", 1.0).color(c).with_physics());
        }
        row_y += 1.0;
    }

    for (i, color) in [Color::ORANGE, Color::CYAN, Color::PINK].into_iter().enumerate() {
        let x = 2.0 + i as f32 * 3.0;
        let name = format!("Ball {}", i + 1);
        w.spawn(
            Actor::sphere(name.as_str())
                .at(x, 10.0, -2.0)
                .scaled(0.7, 0.7, 0.7)
                .color(color)
                .with_physics()
                .bouncy(0.75)
                .tag("Template"),
        );
        let mut s = prefabs::ball_spawner().at(x, 9.0, -2.0);
        s.behaviors = vec![Behavior::Spawner { prefab: name, interval: 1.0 + i as f32 * 0.3, max: 12 }];
        w.spawn(s);
    }

    w.spawn(
        Actor::cube("Pusher")
            .at(-14.0, 1.0, 6.0)
            .scaled(0.6, 2.0, 6.0)
            .texture("Textures/metal_plate", 1.5)
            .color(Color::rgb(0.55, 0.65, 1.0))
            .behavior(Behavior::MoveBackAndForth { offset: Vec3::new(10.0, 0.0, 0.0), seconds: 4.0 }),
    );
    for i in 0..6 {
        w.spawn(
            Actor::cube("Box").at(-6.0, 0.4, 4.0 + i as f32 * 0.9).scaled(0.8, 0.8, 0.8).color(Color::YELLOW).with_physics(),
        );
    }

    for i in 0..3 {
        w.spawn(prefabs::jump_pad().at(8.0, 0.1, 6.0 + i as f32 * 3.0).tap(|a| {
            a.behaviors = vec![Behavior::JumpPad { strength: 10.0 + i as f32 * 4.0 }];
        }));
    }

    w.spawn(Actor::sphere("Big Ball").at(0.0, 6.0, 3.0).scaled(2.0, 2.0, 2.0).color(Color::GREEN).with_physics().bouncy(0.9));

    w.editor_camera.position = Vec3::new(4.0, 12.0, 22.0);
    w.editor_camera.look_at(Vec3::new(0.0, 1.0, 0.0));
}

pub fn night_arena(w: &mut World) {
    w.settings.sky_color = Color::rgb(0.04, 0.05, 0.12);
    w.settings.ambient_color = Color::rgb(0.4, 0.45, 0.8);
    w.settings.ambient_intensity = 0.18;
    floor(w, 30.0, "Textures/metal_plate", 2.0, Color::rgb(0.42, 0.45, 0.6));
    w.spawn(
        Actor::sun("Moon")
            .at(0.0, 15.0, 0.0)
            .rotated(-60.0, -30.0, 0.0)
            .tap(|a| {
                let l = a.light.as_mut().unwrap();
                l.color = Color::rgb(0.6, 0.7, 1.0);
                l.intensity = 0.8;
            }),
    );
    w.spawn(prefabs::player().at(0.0, 0.9, 11.0));

    for (x, z, sx, sz) in [(0.0, -15.0, 30.0, 1.0), (0.0, 15.0, 30.0, 1.0), (-15.0, 0.0, 1.0, 30.0), (15.0, 0.0, 1.0, 30.0)] {
        w.spawn(Actor::cube("Wall").at(x, 1.0, z).scaled(sx, 2.0, sz).texture("Textures/bricks", 1.5).color(Color::rgb(0.5, 0.5, 0.68)));
    }

    let lights = [Color::hex(0xFF5577), Color::hex(0x55AAFF), Color::hex(0x77FF88), Color::hex(0xFFBB44)];
    for (i, (x, z)) in [(-7.0, -7.0), (7.0, -7.0), (-7.0, 7.0), (7.0, 7.0)].into_iter().enumerate() {
        w.spawn(Actor::cylinder("Pillar").at(x, 1.5, z).scaled(1.5, 3.0, 1.5).color(Color::rgb(0.5, 0.5, 0.58)));
        w.spawn(Actor::sphere("Lamp").at(x, 3.3, z).scaled(0.6, 0.6, 0.6).color(lights[i]).glow(1.0).collision(Collision::None));
        w.spawn(Actor::point_light("Lamp Light", lights[i], 4.0, 9.0).at(x, 3.3, z));
    }

    for (x, z) in [(-12.0, -12.0), (12.0, -12.0), (-12.0, 2.0), (12.0, 2.0)] {
        w.spawn(prefabs::enemy().at(x, 0.5, z).tap(|a| {
            a.behaviors = vec![Behavior::FollowPlayer { speed: 2.5, range: 9.0, pathfind: false }, Behavior::Hazard];
        }));
    }

    for i in 0..12 {
        let a = (i as f32 * 30.0).to_radians();
        w.spawn(prefabs::coin().at(a.cos() * 10.5, 1.0, a.sin() * 10.5));
    }

    w.spawn(Actor::cube("Goal Platform").at(0.0, 4.0, 0.0).scaled(4.0, 0.5, 4.0).color(Color::rgb(0.35, 0.35, 0.5)));
    w.spawn(prefabs::goal().at(0.0, 4.4, 0.0).tap(|a| {
        a.behaviors = vec![Behavior::Goal { message: "Survived the night!".into(), next_level: String::new() }];
    }));
    w.spawn(Actor::point_light("Goal Light", Color::rgb(0.4, 1.0, 0.5), 3.0, 7.0).at(0.0, 6.0, 0.0));
    w.spawn(prefabs::jump_pad().at(0.0, 0.1, 4.5).tap(|a| {
        a.behaviors = vec![Behavior::JumpPad { strength: 15.0 }];
    }));

    w.editor_camera.position = Vec3::new(0.0, 20.0, 24.0);
    w.editor_camera.look_at(Vec3::new(0.0, 0.0, 0.0));
}

trait Tap: Sized {
    fn tap(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}
impl Tap for Actor {}
