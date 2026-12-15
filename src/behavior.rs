
use serde::{Deserialize, Serialize};

use crate::actor::*;
use crate::input::Input;
use crate::math::*;
use crate::script::Registry;
use crate::world::World;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Behavior {
    Rotate { speed: Vec3 },
    Bob { height: f32, speed: f32 },
    MoveBackAndForth { offset: Vec3, seconds: f32 },
    PlayerMovement {
        speed: f32,
        jump: f32,
        #[serde(default = "default_sprint")]
        sprint: f32,
        #[serde(default = "default_crouch")]
        crouch: f32,
    },
    FollowPlayer {
        speed: f32,
        range: f32,
        #[serde(default)]
        pathfind: bool,
    },
    Pickup { points: i32 },
    Hazard,
    Goal {
        message: String,
        #[serde(default)]
        next_level: String,
    },
    JumpPad { strength: f32 },
    Spawner { prefab: String, interval: f32, max: u32 },
    Lifetime { seconds: f32 },
    HoldInView { offset: Vec3 },
}

fn default_sprint() -> f32 {
    1.6
}
fn default_crouch() -> f32 {
    0.45
}

impl Behavior {
    pub fn player_movement(speed: f32, jump: f32) -> Behavior {
        Behavior::PlayerMovement { speed, jump, sprint: default_sprint(), crouch: default_crouch() }
    }

    pub fn all_defaults() -> Vec<Behavior> {
        vec![
            Behavior::Rotate { speed: Vec3::new(0.0, 90.0, 0.0) },
            Behavior::Bob { height: 0.25, speed: 2.0 },
            Behavior::MoveBackAndForth { offset: Vec3::new(0.0, 0.0, 6.0), seconds: 3.0 },
            Behavior::player_movement(7.0, 9.0),
            Behavior::FollowPlayer { speed: 3.0, range: 15.0, pathfind: true },
            Behavior::Pickup { points: 1 },
            Behavior::Hazard,
            Behavior::Goal { message: "You Win!".into(), next_level: String::new() },
            Behavior::JumpPad { strength: 16.0 },
            Behavior::Spawner { prefab: "Ball".into(), interval: 2.0, max: 10 },
            Behavior::Lifetime { seconds: 5.0 },
            Behavior::HoldInView { offset: Vec3::new(0.18, -0.16, -0.38) },
        ]
    }

    pub fn name(&self) -> &'static str {
        match self {
            Behavior::Rotate { .. } => "Rotate",
            Behavior::Bob { .. } => "Bob",
            Behavior::MoveBackAndForth { .. } => "Move Back And Forth",
            Behavior::PlayerMovement { .. } => "Player Movement",
            Behavior::FollowPlayer { .. } => "Follow Player",
            Behavior::Pickup { .. } => "Pickup",
            Behavior::Hazard => "Hazard",
            Behavior::Goal { .. } => "Goal",
            Behavior::JumpPad { .. } => "Jump Pad",
            Behavior::Spawner { .. } => "Spawner",
            Behavior::Lifetime { .. } => "Lifetime",
            Behavior::HoldInView { .. } => "Hold In View",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            Behavior::Rotate { .. } => "Spins constantly (degrees per second).",
            Behavior::Bob { .. } => "Floats up and down.",
            Behavior::MoveBackAndForth { .. } => "Moves by Offset and back again. Great for platforms.",
            Behavior::PlayerMovement { .. } => {
                "WASD/arrows to move, Space to jump, Shift to sprint, Ctrl or C to crouch. Add Physics so it falls and collides."
            }
            Behavior::FollowPlayer { .. } => "Walks toward the player when they come close. Find Path makes it walk around walls.",
            Behavior::Pickup { .. } => "Player collects it for points. Set Collision to Overlap.",
            Behavior::Hazard => "Sends the player back to the start when touched.",
            Behavior::Goal { .. } => "Shows a message when the player reaches it, then loads Next Level (if set).",
            Behavior::JumpPad { .. } => "Launches whatever touches it upward.",
            Behavior::Spawner { .. } => {
                "Spawns a prefab, or a copy of a named actor, on a timer. Tag the actor to copy \"Template\" to keep it inactive while playing."
            }
            Behavior::Lifetime { .. } => "Destroys the actor after a while.",
            Behavior::HoldInView { .. } => "Stays in front of the camera while playing, like a gun in first person. Offset is right, up and forward (negative is forward).",
        }
    }
}

pub(crate) fn tick(b: &Behavior, id: ActorId, world: &mut World, input: &Input, reg: &Registry, dt: f32) {
    let view_yaw = world.view_yaw;
    let player_pos = world.player().and_then(|p| world.position(p));
    let cam_locked = |a: &Actor| a.camera.as_ref().is_some_and(|c| c.locked);
    let view_locked = crate::game::Game::camera_actor(world).is_some_and(cam_locked) || world.get(id).is_some_and(cam_locked);
    let Some(actor) = world.get_mut(id) else { return };
    let age = actor.rt.age;
    let origin = actor.rt.origin;
    match b {
        Behavior::Rotate { speed } => {
            actor.transform.rotation += *speed * dt;
            for r in [&mut actor.transform.rotation.x, &mut actor.transform.rotation.y, &mut actor.transform.rotation.z] {
                *r %= 360.0;
            }
        }
        Behavior::Bob { height, speed } => {
            actor.transform.position.y = origin.position.y + (age * speed).sin() * height;
        }
        Behavior::MoveBackAndForth { offset, seconds } => {
            let period = seconds.max(0.05);
            let phase = (age / period) % 2.0;
            let t = if phase < 1.0 { phase } else { 2.0 - phase };
            let t = t * t * (3.0 - 2.0 * t);
            actor.transform.position = origin.position + *offset * t;
        }
        Behavior::PlayerMovement { speed, jump, sprint, crouch } => {
            let fwd = forward_from(view_yaw, 0.0);
            let right = Vec3::new(-fwd.z, 0.0, fwd.x);
            let mut dir = if view_locked { Vec3::ZERO } else { fwd * input.axis("MoveBack", "MoveForward") + right * input.axis("MoveLeft", "MoveRight") };
            if dir.length_squared() > 1.0 {
                dir = dir.normalize();
            }
            let crouching = !view_locked && (input.ctrl || input.key_down(crate::input::Key::C));
            let sprinting = input.shift && !crouching && dir.length_squared() > 0.01;
            let ease = (dt * 10.0).min(1.0);
            actor.rt.crouch += ((crouching as u8 as f32) - actor.rt.crouch) * ease;
            actor.rt.sprint += ((sprinting as u8 as f32) - actor.rt.sprint) * ease;
            let mult = 1.0 + (sprint - 1.0) * actor.rt.sprint + (crouch - 1.0) * actor.rt.crouch;
            let move_speed = speed * mult.max(0.0);
            let grounded = actor.rt.grounded;
            let mut moving = dir * move_speed;
            if let Some(p) = actor.physics.as_mut().filter(|p| p.simulate) {
                let target = dir * move_speed;
                let control = if grounded { 1.0 } else { 0.6 };
                let k = (dt * 15.0 * control).min(1.0);
                p.velocity.x += (target.x - p.velocity.x) * k;
                p.velocity.z += (target.z - p.velocity.z) * k;
                if grounded && !view_locked && input.action_pressed("Jump") {
                    p.velocity.y = *jump;
                }
                moving = p.velocity;
                if !grounded {
                    actor.rt.land_speed = (-p.velocity.y).max(0.0);
                }
            } else {
                actor.transform.position += dir * move_speed * dt;
            }
            if let Some(cam) = actor.camera.as_ref().filter(|c| c.mode == CameraMode::Attached) {
                let bob = cam.head_bob;
                head_bob(&mut actor.rt, &bob, Vec2::new(moving.x, moving.z).length(), move_speed.max(0.1), dt);
            }
            let first_person = actor.camera.as_ref().is_some_and(|c| c.mode == CameraMode::Attached);
            if !first_person && dir.length_squared() > 0.01 {
                let (yaw, _) = yaw_pitch_of(dir);
                actor.transform.rotation.y = approach_angle(actor.transform.rotation.y, yaw, 720.0 * dt);
            }
        }
        Behavior::FollowPlayer { speed, range, pathfind } => {
            let Some(target) = player_pos else { return };
            if *pathfind {
                let pos = actor.transform.position;
                let dist = Vec2::new(target.x - pos.x, target.z - pos.z).length();
                if dist >= *range || dist < 0.8 {
                    actor.rt.path = None;
                    if let Some(p) = actor.physics.as_mut().filter(|p| p.simulate) {
                        p.velocity.x = 0.0;
                        p.velocity.z = 0.0;
                    }
                    return;
                }
                let stale = actor.rt.path.as_ref().is_none_or(|(goal, _, _)| goal.distance(target) > 1.0);
                let speed = *speed;
                if stale {
                    let path = world.nav_path(pos, target);
                    if let Some(a) = world.get_mut(id) {
                        a.rt.path = path.map(|p| (target, p, speed));
                    }
                }
                return;
            }
            let mut to = target - actor.transform.position;
            to.y = 0.0;
            let dist = to.length();
            let dir = if dist < *range && dist > 0.6 { to / dist } else { Vec3::ZERO };
            if let Some(p) = actor.physics.as_mut().filter(|p| p.simulate) {
                p.velocity.x = dir.x * speed;
                p.velocity.z = dir.z * speed;
            } else {
                actor.transform.position += dir * speed * dt;
            }
            if dir != Vec3::ZERO {
                let (yaw, _) = yaw_pitch_of(dir);
                actor.transform.rotation.y = approach_angle(actor.transform.rotation.y, yaw, 360.0 * dt);
            }
        }
        Behavior::Spawner { prefab, interval, max } => {
            let interval = interval.max(0.05);
            let fired = (age / interval).floor() > ((age - dt) / interval).floor();
            if !fired || actor.rt.spawn_count >= *max {
                return;
            }
            actor.rt.spawn_count += 1;
            let pos = actor.transform.position;
            let template = world
                .find(prefab)
                .filter(|t| *t != id)
                .and_then(|t| world.get(t))
                .map(|t| t.fresh_copy())
                .or_else(|| reg.make_prefab(prefab));
            match template {
                Some(mut a) => {
                    a.transform.position = pos;
                    a.hidden_in_game = false;
                    a.tags.retain(|t| !t.eq_ignore_ascii_case("Template"));
                    a.behaviors.retain(|b| !matches!(b, Behavior::Spawner { .. }));
                    world.spawn(a);
                }
                None => world.print(format!("Spawner: no prefab or actor named '{prefab}'")),
            }
        }
        Behavior::Lifetime { seconds } => {
            if age >= *seconds {
                actor.rt.pending_destroy = true;
            }
        }
        Behavior::Pickup { .. } | Behavior::Hazard | Behavior::Goal { .. } | Behavior::JumpPad { .. } | Behavior::HoldInView { .. } => {}
    }
}

pub(crate) fn on_touch(b: &Behavior, me: ActorId, other: ActorId, world: &mut World) {
    let other_is_player = world.get(other).is_some_and(|a| a.is_player());
    match b {
        Behavior::Pickup { points } if other_is_player => {
            if world.alive(me) {
                world.score += points;
                let name = world.get(me).map(|a| a.name.clone()).unwrap_or_default();
                world.log(format!("Picked up {name} (+{points})"));
                world.destroy(me);
            }
        }
        Behavior::Hazard if other_is_player => respawn(world, other),
        Behavior::Goal { message, next_level } if other_is_player => {
            if world.banner.is_none() {
                world.banner = Some(message.clone());
                world.log(format!("Goal reached: {message}"));
                if !next_level.trim().is_empty() {
                    world.request_level(next_level, 2.0);
                }
            }
        }
        Behavior::JumpPad { strength } => {
            if let Some(v) = world.get_mut(other).and_then(|a| a.velocity_mut()) {
                v.y = *strength;
            }
        }
        _ => {}
    }
}

pub fn respawn(world: &mut World, id: ActorId) {
    if let Some(a) = world.get_mut(id) {
        a.transform = a.rt.origin;
        if let Some(v) = a.velocity_mut() {
            *v = Vec3::ZERO;
        }
        let name = a.name.clone();
        let deaths = world.var("deaths") + 1.0;
        world.set_var("deaths", deaths);
        world.print(format!("{name} respawned"));
    }
}

fn head_bob(rt: &mut ActorRuntime, bob: &HeadBob, ground_speed: f32, walk_speed: f32, dt: f32) {
    if rt.grounded && !rt.was_grounded && rt.land_speed > 3.0 {
        rt.land_dip = (rt.land_speed * 0.012).min(0.18) * bob.landing;
    }
    rt.was_grounded = rt.grounded;
    rt.land_dip *= (-dt * 7.0).exp();
    if !bob.enabled {
        rt.view_bob = Vec2::ZERO;
        rt.bob_weight = 0.0;
        return;
    }
    let style = bob.walk.lerp(bob.sprint, rt.sprint).lerp(bob.crouch, rt.crouch);
    let pace = (ground_speed / walk_speed).min(1.2);
    let target = if rt.grounded && ground_speed > 0.3 { pace.min(1.0) } else { 0.0 };
    rt.bob_weight += (target - rt.bob_weight) * (dt * 8.0).min(1.0);
    rt.bob_phase = (rt.bob_phase + dt * std::f32::consts::PI * style.steps * pace.max(0.6)) % (std::f32::consts::PI * 4.0);
    let up = -style.height * (1.0 - (2.0 * rt.bob_phase).cos()) * 0.5;
    let side = style.sway * rt.bob_phase.sin();
    rt.view_bob = Vec2::new(side, up) * rt.bob_weight;
}
