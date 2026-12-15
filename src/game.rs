
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::actor::*;
use crate::behavior;
use crate::camera::ViewCamera;
use crate::input::{Input, MouseButton};
use crate::math::*;
use crate::physics::{self, Touch};
use crate::script::{Ctx, Registry, Script};
use crate::world::World;

#[derive(Clone, Copy, Debug)]
struct Orbit {
    owner: ActorId,
    yaw: f32,
    pitch: f32,
    zoom: f32,
}

pub struct Game {
    registry: Rc<Registry>,
    scripts: HashMap<ActorId, Vec<Box<dyn Script>>>,
    touching: HashSet<Touch>,
    orbit: Option<Orbit>,
}

impl Game {
    pub fn start(world: &mut World, registry: Rc<Registry>) -> Game {
        world.reset_game_state();
        crate::rhai_script::new_game();
        Game { registry, scripts: HashMap::new(), touching: HashSet::new(), orbit: None }
    }

    pub fn switch_level(&mut self, world: &mut World, name: &str) -> Result<crate::world::Level, String> {
        let file = crate::paths::find_level(name).ok_or_else(|| format!("Level not found: {name}"))?;
        let level = crate::world::Level::load(&file)?;
        self.stop(world);
        let score = world.score;
        let vars = std::mem::take(&mut world.vars);
        let log = std::mem::take(&mut world.log);
        let pending = world.pending_load.take();
        *world = World::from_level(level.clone());
        world.log = log;
        *self = Game::start(world, self.registry.clone());
        world.score = score;
        world.vars = vars;
        world.pending_load = pending;
        world.log(format!("Loaded level {}", file.display()));
        Ok(level)
    }

    pub fn stop(&mut self, world: &mut World) {
        crate::audio::stop_actor_sounds();
        let input = Input::default();
        let ids: Vec<ActorId> = self.scripts.keys().copied().collect();
        for id in ids {
            self.run_scripts(world, &input, id, 0.0, |s, ctx| s.end_play(ctx));
        }
        self.scripts.clear();
    }

    fn run_scripts(
        &mut self,
        world: &mut World,
        input: &Input,
        id: ActorId,
        dt: f32,
        mut f: impl FnMut(&mut dyn Script, &mut Ctx),
    ) {
        let Some(mut list) = self.scripts.remove(&id) else { return };
        if world.get(id).is_some() {
            let mut ctx = Ctx { world, input, registry: &self.registry, id, dt };
            for s in list.iter_mut() {
                f(s.as_mut(), &mut ctx);
            }
        }
        self.scripts.insert(id, list);
    }

    pub fn tick(&mut self, world: &mut World, input: &Input, dt: f32) {
        let dt = dt.clamp(0.0, 1.0 / 20.0);
        if let Some(slot) = world.pending_load.take() {
            match crate::save::read(&slot) {
                Ok(save) if save.level == world.name || save.level.is_empty() => crate::save::apply(world, save),
                Ok(save) => {
                    world.pending_load = Some(slot);
                    world.request_level(&save.level, 0.0);
                }
                Err(e) => world.print(e),
            }
        }
        world.time += dt;
        self.update_orbit(world, input);
        world.prompt = None;
        world.looked_at = self.look_target(world);
        {
            let cam = self.camera(world);
            world.aim = (cam.position, cam.forward());
        }

        let new_ids: Vec<ActorId> =
            world.actors.iter().filter(|a| !a.rt.begun && !a.rt.pending_destroy && !a.is_template()).map(|a| a.id).collect();
        for &id in &new_ids {
            let a = world.get_mut(id).unwrap();
            a.rt.begun = true;
            a.rt.origin = a.transform;
            crate::anim::begin(a);
            let names = a.scripts.clone();
            let actor_name = a.name.clone();
            let mut list = Vec::new();
            for name in names {
                match self.registry.make_script(&name) {
                    Some(s) => list.push(s),
                    None => world.print(format!("Unknown script '{name}' on {actor_name}")),
                }
            }
            if !list.is_empty() {
                self.scripts.insert(id, list);
            }
        }
        for &id in &new_ids {
            self.run_scripts(world, input, id, dt, |s, ctx| s.begin_play(ctx));
        }
        for &id in &new_ids {
            let Some(c) = world.get(id).and_then(|a| a.audio.clone()).filter(|c| c.autoplay) else { continue };
            if let Err(e) = crate::audio::play_actor(id, &c) {
                world.print(format!("Sound on {}: {e}", world.get(id).map(|a| a.name.clone()).unwrap_or_default()));
            }
        }

        for a in &mut world.actors {
            a.rt.frame_start = a.transform.position;
            a.rt.age += dt;
            crate::anim::tick(a, dt);
        }

        let ids: Vec<ActorId> = world.actors.iter().map(|a| a.id).collect();
        for &id in &ids {
            let Some(list) = world.get(id).filter(|a| !a.rt.pending_destroy && !a.is_template()).map(|a| a.behaviors.clone()) else {
                continue;
            };
            for b in &list {
                behavior::tick(b, id, world, input, &self.registry, dt);
            }
        }

        self.cursor_events(world, input, dt);
        self.update_audio(world, dt);

        for &id in &ids {
            if world.alive(id) {
                self.run_scripts(world, input, id, dt, |s, ctx| s.tick(ctx));
            }
        }

        follow_paths(world, dt);
        let touches = physics::step(world, dt);
        crate::ragdoll::tick(world, dt);
        for a in &mut world.actors {
            if let Some(c) = a.particles.as_ref() {
                let t = a.transform;
                a.rt.emitter.tick(c, &t, dt);
            }
        }
        let mut new_touches: Vec<Touch> = touches.difference(&self.touching).copied().collect();
        new_touches.sort_by_key(|t| (t.a, t.b));
        self.touching = touches;
        for t in new_touches {
            self.touch_event(world, input, t.a, t.b, t.trigger, dt);
            self.touch_event(world, input, t.b, t.a, t.trigger, dt);
        }

        let kill_z = world.settings.kill_z;
        let fallen: Vec<(ActorId, bool)> = world
            .actors
            .iter()
            .filter(|a| a.transform.position.y < kill_z && !a.rt.pending_destroy && !a.is_template())
            .map(|a| (a.id, a.is_player()))
            .collect();
        for (id, is_player) in fallen {
            if is_player { behavior::respawn(world, id) } else { world.destroy(id) }
        }

        for m in &mut world.messages {
            m.time_left -= dt;
        }
        world.messages.retain(|m| m.time_left > 0.0);

        let dying: Vec<ActorId> = world.actors.iter().filter(|a| a.rt.pending_destroy).map(|a| a.id).collect();
        for id in dying {
            crate::audio::stop_actor(id, 0.0);
            self.run_scripts(world, input, id, dt, |s, ctx| s.end_play(ctx));
            self.scripts.remove(&id);
        }
        world.flush_destroyed();
        if world.actors.iter().any(|a| a.behaviors.iter().any(|b| matches!(b, crate::behavior::Behavior::HoldInView { .. }))) {
            let cam = self.camera(world);
            hold_in_view(world, &cam);
        }
    }

    fn update_audio(&mut self, world: &World, dt: f32) {
        let cam = self.camera(world);
        crate::audio::set_listener(cam.position, cam.right());
        for a in &world.actors {
            if let Some(c) = a.audio.as_ref().filter(|c| c.range > 0.0 && !c.music) {
                crate::audio::set_actor_place(a.id, a.transform.position, c.range);
            }
        }
        crate::audio::update(dt);
    }

    fn cursor_events(&mut self, world: &mut World, input: &Input, dt: f32) {
        let p = input.mouse_pos;
        let inside = p.x >= 0.0 && p.y >= 0.0 && p.x <= world.view_size.x && p.y <= world.view_size.y;
        let target = if input.captured || !inside {
            None
        } else {
            world.ui_at(p).find(|id| self.scripts.contains_key(id) || world.get(*id).and_then(|a| a.ui.as_ref()).is_some_and(|u| u.kind.is_widget()))
        };
        use crate::ui_actor::UiKind;
        let kind_of = |w: &World, id: ActorId| w.get(id).and_then(|a| a.ui.as_ref()).map(|u| u.kind);
        if !input.mouse_down(MouseButton::Left) {
            world.dragging = None;
        }
        if input.mouse_pressed(MouseButton::Left) {
            if let Some(t) = target {
                match kind_of(world, t) {
                    Some(UiKind::Slider) => world.dragging = Some(t),
                    Some(UiKind::Checkbox) => {
                        if let Some(u) = world.get_mut(t).and_then(|a| a.ui.as_mut()) {
                            u.value = if u.value >= 0.5 { 0.0 } else { 1.0 };
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some(d) = world.dragging {
            let screen = three_d::egui::Rect::from_min_size(three_d::egui::Pos2::ZERO, three_d::egui::vec2(world.view_size.x, world.view_size.y));
            if let Some(u) = world.get(d).and_then(|a| a.ui.as_ref()) {
                let r = u.rect(screen);
                let v = ((p.x - r.min.x) / r.width().max(1.0)).clamp(0.0, 1.0);
                if let Some(u) = world.get_mut(d).and_then(|a| a.ui.as_mut()) {
                    u.value = v;
                }
            }
        }
        if target != world.hovered {
            let old = std::mem::replace(&mut world.hovered, target);
            if let Some(old) = old.filter(|&o| world.alive(o)) {
                self.run_scripts(world, input, old, dt, |s, ctx| s.on_hover_end(ctx));
            }
            if let Some(new) = target {
                self.run_scripts(world, input, new, dt, |s, ctx| s.on_hover_start(ctx));
            }
        }
        if let Some(h) = world.hovered {
            for b in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
                if input.mouse_pressed(b) && world.alive(h) {
                    self.run_scripts(world, input, h, dt, |s, ctx| s.on_click(ctx, b));
                }
            }
        }
    }

    fn touch_event(&mut self, world: &mut World, input: &Input, me: ActorId, other: ActorId, trigger: bool, dt: f32) {
        let Some(list) = world.get(me).map(|a| a.behaviors.clone()) else { return };
        for b in &list {
            behavior::on_touch(b, me, other, world);
        }
        self.run_scripts(world, input, me, dt, |s, ctx| {
            if trigger { s.on_overlap(ctx, other) } else { s.on_hit(ctx, other) }
        });
    }

    pub(crate) fn camera_actor(world: &World) -> Option<&Actor> {
        world
            .actors
            .iter()
            .filter(|a| a.camera.is_some() && !a.rt.pending_destroy)
            .max_by_key(|a| a.is_player())
    }

    fn update_orbit(&mut self, world: &mut World, input: &Input) {
        let Some(a) = Self::camera_actor(world) else {
            world.view_yaw = world.editor_camera.yaw;
            return;
        };
        let (id, mode, start_yaw, locked) = (a.id, a.camera.as_ref().unwrap().mode, a.transform.rotation.y, a.camera.as_ref().unwrap().locked);
        let turn = if locked {
            Vec2::ZERO
        } else if input.captured {
            input.look * 0.12
        } else if input.mouse_down(MouseButton::Right) {
            input.mouse_delta * 0.3
        } else {
            Vec2::ZERO
        };
        let turn = if locked { turn } else { turn + input.pad_look };
        let start_pitch = if mode == CameraMode::Attached { a.transform.rotation.x } else { -20.0 };
        let orbit = match self.orbit {
            Some(o) if o.owner == id => self.orbit.as_mut().unwrap(),
            _ => self.orbit.insert(Orbit { owner: id, yaw: start_yaw, pitch: start_pitch, zoom: 1.0 }),
        };
        if locked {
            orbit.yaw = start_yaw;
            if mode == CameraMode::Attached {
                orbit.pitch = start_pitch;
            }
        }
        if mode == CameraMode::Attached {
            orbit.yaw -= turn.x;
            orbit.pitch = (orbit.pitch - turn.y).clamp(-85.0, 85.0);
            world.view_yaw = orbit.yaw;
            let yaw = orbit.yaw;
            if let Some(a) = world.get_mut(id) {
                a.transform.rotation.y = yaw;
            }
            return;
        }
        orbit.yaw -= turn.x;
        orbit.pitch = (orbit.pitch - turn.y).clamp(-75.0, 40.0);
        if !locked {
            orbit.zoom = (orbit.zoom * (1.0 - input.scroll * 0.002)).clamp(0.3, 3.0);
        }
        world.view_yaw = orbit.yaw;
    }

    fn look_target(&self, world: &World) -> Option<(ActorId, f32)> {
        let cam = self.camera(world);
        let me = Self::camera_actor(world).map(|a| a.id);
        let (origin, dir) = (cam.position, cam.forward());
        world
            .actors
            .iter()
            .filter(|a| Some(a.id) != me && a.mesh.is_some() && !a.hidden_in_game && !a.rt.pending_destroy && !a.is_template())
            .filter_map(|a| crate::actor::ray_hit(a, origin, dir).map(|t| (a.id, t)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    pub fn camera(&self, world: &World) -> ViewCamera {
        let Some(a) = Self::camera_actor(world) else { return world.editor_camera.clone() };
        let cam = a.camera.as_ref().unwrap();
        let t = &a.transform;
        match cam.mode {
            CameraMode::Attached => {
                let (yaw, pitch) = match self.orbit.filter(|o| o.owner == a.id) {
                    Some(o) => (o.yaw, o.pitch),
                    None => (t.rotation.y, t.rotation.x),
                };
                let rt = &a.rt;
                let fwd = forward_from(yaw, 0.0);
                let right = Vec3::new(-fwd.z, 0.0, fwd.x);
                let crouch = eye_above_feet(a) * cam.head_bob.crouch_drop * rt.crouch;
                let offset = right * rt.view_bob.x + Vec3::Y * (rt.view_bob.y - crouch - rt.land_dip);
                let nod = (rt.view_bob.y - rt.land_dip) * 12.0;
                ViewCamera { position: eye_position(a) + offset, yaw, pitch: (pitch + nod + head_pitch(a)).clamp(-89.0, 89.0), fov: cam.fov }
            }
            CameraMode::ThirdPerson => {
                let o = self.orbit.filter(|o| o.owner == a.id).unwrap_or(Orbit {
                    owner: a.id,
                    yaw: t.rotation.y,
                    pitch: -20.0,
                    zoom: 1.0,
                });
                let target = t.position + Vec3::Y * cam.height;
                let fwd = forward_from(o.yaw, o.pitch);
                ViewCamera { position: target - fwd * cam.distance * o.zoom, yaw: o.yaw, pitch: o.pitch, fov: cam.fov }
            }
        }
    }
}

fn hold_in_view(world: &mut World, cam: &ViewCamera) {
    let (yaw, pitch) = yaw_pitch_of(cam.forward());
    let q = rotation_quat(Vec3::new(pitch, yaw, 0.0));
    for a in world.actors.iter_mut() {
        let Some(offset) = a.behaviors.iter().find_map(|b| match b {
            crate::behavior::Behavior::HoldInView { offset } => Some(*offset),
            _ => None,
        }) else {
            continue;
        };
        a.transform.position = cam.position + q * offset;
        a.transform.rotation = Vec3::new(pitch, yaw, 0.0);
    }
}

fn follow_paths(world: &mut World, dt: f32) {
    for a in world.actors.iter_mut().filter(|a| a.rt.path.is_some() && a.rt.ragdoll.is_none()) {
        let (_, points, speed) = a.rt.path.as_mut().unwrap();
        let speed = *speed;
        let pos = a.transform.position;
        while points.first().is_some_and(|p| Vec2::new(p.x - pos.x, p.z - pos.z).length() < 0.35) {
            points.remove(0);
        }
        let Some(&next) = points.first() else {
            a.rt.path = None;
            if let Some(p) = a.physics.as_mut().filter(|p| p.simulate) {
                p.velocity.x = 0.0;
                p.velocity.z = 0.0;
            }
            continue;
        };
        let mut to = next - pos;
        to.y = 0.0;
        let foot = pos.y - a.local_half_extents().y * a.transform.scale.y.abs();
        let dir = to.normalize_or_zero();
        if let Some(p) = a.physics.as_mut().filter(|p| p.simulate) {
            p.velocity.x = dir.x * speed;
            p.velocity.z = dir.z * speed;
            if next.y > foot + 0.15 && a.rt.grounded && to.length() < 1.2 {
                p.velocity.y = p.velocity.y.max(6.0);
            }
        } else {
            let step = (speed * dt).min(to.length());
            a.transform.position += dir * step;
        }
        if dir != Vec3::ZERO {
            let (yaw, _) = yaw_pitch_of(dir);
            a.transform.rotation.y = approach_angle(a.transform.rotation.y, yaw, 540.0 * dt);
        }
    }
}

fn head_pitch(a: &Actor) -> f32 {
    if !a.rt.anim.playing {
        return 0.0;
    }
    let Some(rig) = a.mesh.as_ref().and_then(|m| m.model.as_ref()).and_then(|m| m.rig.as_ref()) else { return 0.0 };
    rig.find(crate::vr::HEAD).map_or(0.0, |i| rig.bones[i].pose.x)
}

pub fn eye_position(a: &Actor) -> Vec3 {
    if a.mesh.is_none() {
        return a.transform.position;
    }
    let (center, half) = a.local_bounds();
    a.transform.point(Vec3::new(center.x, center.y + half.y * 0.8, center.z))
}

fn eye_above_feet(a: &Actor) -> f32 {
    if a.mesh.is_none() {
        return 0.0;
    }
    let (center, half) = a.local_bounds();
    let feet = a.transform.point(Vec3::new(center.x, center.y - half.y, center.z));
    eye_position(a).y - feet.y
}
