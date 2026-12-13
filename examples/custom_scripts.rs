
#![windows_subsystem = "windows"]

use rustez::prelude::*;

#[derive(Default)]
struct Turret {
    cooldown: f32,
}

impl Script for Turret {
    fn tick(&mut self, ctx: &mut Ctx) {
        let Some(player) = ctx.player() else { return };
        let target = ctx.get(player).unwrap().transform.position;
        let me = ctx.position();
        let (yaw, _) = rustez::math::yaw_pitch_of(target - me);
        ctx.transform().rotation.y = yaw;

        self.cooldown -= ctx.dt;
        let range = ctx.var("range", 15.0);
        if self.cooldown <= 0.0 && me.distance(target) < range {
            self.cooldown = ctx.var("fire_rate", 1.5);
            let dir = (target - me).normalize();
            let speed = ctx.var("bullet_speed", 14.0);
            if let Some(b) = ctx.spawn_prefab("Bullet", me + dir * 1.0) {
                ctx.get_mut(b).unwrap().physics.as_mut().unwrap().velocity = dir * speed;
            }
        }
    }
}

#[derive(Default)]
struct BulletScript;

impl Script for BulletScript {
    fn on_hit(&mut self, ctx: &mut Ctx, other: ActorId) {
        if ctx.get(other).is_some_and(|a| a.is_player()) {
            ctx.respawn(other);
            ctx.print("Hit by a bullet!");
        }
        ctx.destroy_self();
    }
}

#[derive(Default)]
struct Countdown {
    left: f32,
}

impl Script for Countdown {
    fn begin_play(&mut self, ctx: &mut Ctx) {
        self.left = ctx.var("seconds", 60.0);
        ctx.print("Grab the coins before time runs out!");
    }

    fn tick(&mut self, ctx: &mut Ctx) {
        if ctx.world.banner.is_some() {
            return;
        }
        self.left -= ctx.dt;
        ctx.hud("Time", format!("{:.0}", self.left.max(0.0)));
        if self.left <= 0.0 {
            ctx.restart_level();
        }
    }
}

#[derive(Default)]
struct Blinker;

impl Script for Blinker {
    fn tick(&mut self, ctx: &mut Ctx) {
        let rate = ctx.var("rate", 2.0);
        let on = (ctx.time() * rate) as i32 % 2 == 0;
        ctx.me().hidden_in_game = !on;
    }
}

fn bullet() -> Actor {
    Actor::sphere("Bullet")
        .scaled(0.3, 0.3, 0.3)
        .color(Color::RED)
        .glow(0.8)
        .with_physics()
        .script("BulletScript")
        .behavior(Behavior::Lifetime { seconds: 4.0 })
        .tap(|a| a.physics.as_mut().unwrap().gravity_scale = 0.0)
}

trait Tap: Sized {
    fn tap(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}
impl Tap for Actor {}

fn main() {
    RustEZ::new("Turret Trouble")
        .script::<Turret>("Turret")
        .script::<BulletScript>("BulletScript")
        .script::<Countdown>("Countdown")
        .script::<Blinker>("Blinker")
        .prefab("Bullet", bullet)
        .prefab("Turret", || {
            Actor::cylinder("Turret").scaled(1.2, 1.6, 1.2).color(Color::DARK_GRAY).metallic(0.8, 0.3).script("Turret")
        })
        .level("Levels/turret_trouble.ron")
        .setup(|w| {
            w.spawn(Actor::cube("Floor").at(0.0, -0.5, 0.0).scaled(30.0, 1.0, 30.0).color(Color::hex(0x5A6B5A)));
            w.spawn(Actor::sun("Sun"));
            w.spawn(rustez::prefabs::player().at(0.0, 0.9, 10.0));
            w.spawn(Actor::new("Game Rules").script("Countdown").var("seconds", 45.0));
            w.spawn(
                Actor::cylinder("Turret").at(0.0, 0.8, -6.0).scaled(1.2, 1.6, 1.2).color(Color::DARK_GRAY).metallic(0.8, 0.3)
                    .script("Turret").var("fire_rate", 1.2).var("range", 18.0),
            );
            for i in 0..8 {
                let angle = i as f32 / 8.0 * std::f32::consts::TAU;
                w.spawn(rustez::prefabs::coin().at(angle.cos() * 7.0, 1.0, angle.sin() * 7.0 - 2.0));
            }
            w.spawn(Actor::cube("Cover").at(-3.0, 1.0, 0.0).scaled(3.0, 2.0, 0.6).color(Color::BROWN));
            w.spawn(Actor::cube("Cover").at(3.5, 1.0, -1.0).scaled(3.0, 2.0, 0.6).color(Color::BROWN));
            w.spawn(Actor::sphere("Warning Light").at(0.0, 2.4, -6.0).scaled(0.4, 0.4, 0.4).color(Color::RED).glow(1.0).script("Blinker"));
            w.spawn(rustez::prefabs::goal().at(0.0, 0.15, -11.0));
            w.editor_camera.position = vec3(0.0, 14.0, 20.0);
            w.editor_camera.look_at(Vec3::ZERO);
        })
        .run_editor();
}
