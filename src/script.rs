
use std::collections::BTreeMap;

use crate::actor::*;
use crate::behavior;
use crate::input::{Input, Key, MouseButton};
use crate::math::*;
use crate::world::World;

pub trait Script: 'static {
    fn begin_play(&mut self, _ctx: &mut Ctx) {}
    fn tick(&mut self, _ctx: &mut Ctx) {}
    fn on_hit(&mut self, _ctx: &mut Ctx, _other: ActorId) {}
    fn on_overlap(&mut self, _ctx: &mut Ctx, _other: ActorId) {}
    fn on_hover_start(&mut self, _ctx: &mut Ctx) {}
    fn on_hover_end(&mut self, _ctx: &mut Ctx) {}
    fn on_click(&mut self, _ctx: &mut Ctx, _button: crate::input::MouseButton) {}
    fn end_play(&mut self, _ctx: &mut Ctx) {}
}

type ScriptFactory = Box<dyn Fn() -> Box<dyn Script>>;
type PrefabFactory = Box<dyn Fn() -> Actor>;

pub struct Registry {
    scripts: BTreeMap<String, ScriptFactory>,
    prefabs: Vec<(String, String, PrefabFactory)>,
}

impl Default for Registry {
    fn default() -> Self {
        let mut r = Registry { scripts: BTreeMap::new(), prefabs: Vec::new() };
        for (name, category, f) in crate::prefabs::builtin() {
            r.prefabs.push((name.to_string(), category.to_string(), Box::new(f)));
        }
        r
    }
}

impl Registry {
    pub fn add_script(&mut self, name: &str, factory: impl Fn() -> Box<dyn Script> + 'static) {
        self.scripts.insert(name.to_string(), Box::new(factory));
    }

    pub fn add_prefab(&mut self, name: &str, category: &str, factory: impl Fn() -> Actor + 'static) {
        self.prefabs.retain(|(n, _, _)| n != name);
        self.prefabs.push((name.to_string(), category.to_string(), Box::new(factory)));
    }

    pub fn script_names(&self) -> Vec<String> {
        let mut v = crate::rhai_script::names();
        v.extend(self.scripts.keys().cloned());
        v.sort();
        v.dedup();
        v
    }

    pub fn make_script(&self, name: &str) -> Option<Box<dyn Script>> {
        match self.scripts.get(name) {
            Some(f) => Some(f()),
            None => crate::rhai_script::load(name),
        }
    }

    pub fn prefab_list(&self) -> impl Iterator<Item = (&str, &str)> {
        self.prefabs.iter().map(|(n, c, _)| (n.as_str(), c.as_str()))
    }

    pub fn make_prefab(&self, name: &str) -> Option<Actor> {
        self.prefabs.iter().find(|(n, _, _)| n.eq_ignore_ascii_case(name)).map(|(n, _, f)| {
            let mut a = f();
            if a.name.is_empty() || a.name == "Actor" {
                a.name = n.clone();
            }
            a
        })
    }
}

pub struct Ctx<'a> {
    pub world: &'a mut World,
    pub input: &'a Input,
    pub registry: &'a Registry,
    pub id: ActorId,
    pub dt: f32,
}

impl Ctx<'_> {
    pub fn me(&mut self) -> &mut Actor {
        self.world.get_mut(self.id).expect("script's actor no longer exists")
    }

    pub fn transform(&mut self) -> &mut Transform {
        &mut self.me().transform
    }

    pub fn position(&self) -> Vec3 {
        self.world.position(self.id).unwrap_or_default()
    }

    pub fn set_position(&mut self, p: Vec3) {
        self.me().transform.position = p;
    }

    pub fn translate(&mut self, offset: Vec3) {
        self.me().transform.position += offset;
    }

    pub fn velocity(&self) -> Vec3 {
        self.world.get(self.id).and_then(|a| a.physics.as_ref()).map(|p| p.velocity).unwrap_or_default()
    }

    pub fn set_velocity(&mut self, v: Vec3) {
        if let Some(p) = self.me().physics.as_mut() {
            p.velocity = v;
        }
    }

    pub fn grounded(&self) -> bool {
        self.world.get(self.id).is_some_and(|a| a.rt.grounded)
    }

    pub fn var(&self, name: &str, default: f32) -> f32 {
        self.world.get(self.id).and_then(|a| a.vars.get(name).copied()).unwrap_or(default)
    }

    pub fn set_var(&mut self, name: &str, value: f32) {
        self.me().vars.insert(name.to_string(), value);
    }

    pub fn lerp<T>(&self, base: T, target: T, ratio: f32) -> T
    where
        T: Copy + std::ops::Add<Output = T> + std::ops::Sub<Output = T> + std::ops::Mul<f32, Output = T>,
    {
        crate::math::lerp_fps(base, target, ratio, self.dt)
    }

    pub fn time(&self) -> f32 {
        self.world.time
    }

    pub fn key_down(&self, key: Key) -> bool {
        self.input.key_down(key)
    }
    pub fn key_pressed(&self, key: Key) -> bool {
        self.input.key_pressed(key)
    }
    pub fn mouse_down(&self, button: MouseButton) -> bool {
        self.input.mouse_down(button)
    }
    pub fn action_down(&self, action: &str) -> bool {
        self.input.action_down(action)
    }
    pub fn action_pressed(&self, action: &str) -> bool {
        self.input.action_pressed(action)
    }

    pub fn find(&self, name: &str) -> Option<ActorId> {
        self.world.find(name)
    }
    pub fn find_tagged(&self, tag: &str) -> Vec<ActorId> {
        self.world.find_tagged(tag)
    }
    pub fn player(&self) -> Option<ActorId> {
        self.world.player()
    }
    pub fn get(&self, id: ActorId) -> Option<&Actor> {
        self.world.get(id)
    }
    pub fn get_mut(&mut self, id: ActorId) -> Option<&mut Actor> {
        self.world.get_mut(id)
    }

    pub fn spawn(&mut self, actor: Actor) -> ActorId {
        self.world.spawn(actor)
    }

    pub fn spawn_prefab(&mut self, name: &str, position: Vec3) -> Option<ActorId> {
        let actor = self.registry.make_prefab(name)?;
        Some(self.world.spawn_at(actor, position))
    }

    pub fn destroy(&mut self, id: ActorId) {
        self.world.destroy(id);
    }

    pub fn destroy_self(&mut self) {
        self.world.destroy(self.id);
    }

    pub fn respawn(&mut self, id: ActorId) {
        behavior::respawn(self.world, id);
    }

    pub fn print(&mut self, text: impl Into<String>) {
        self.world.print(text);
    }
    pub fn add_score(&mut self, points: i32) {
        self.world.score += points;
    }
    pub fn score(&self) -> i32 {
        self.world.score
    }
    pub fn hud(&mut self, label: &str, value: impl ToString) {
        self.world.hud.insert(label.to_string(), value.to_string());
    }
    pub fn banner(&mut self, text: Option<&str>) {
        self.world.banner = text.map(|s| s.to_string());
    }
    pub fn is_looked_at(&self) -> bool {
        self.is_looked_at_within(3.0)
    }

    pub fn is_looked_at_within(&self, meters: f32) -> bool {
        self.world.looked_at.is_some_and(|(id, d)| id == self.id && d <= meters)
    }

    pub fn looking_at(&self) -> Option<(ActorId, f32)> {
        self.world.looked_at
    }

    pub fn prompt(&mut self, text: &str) {
        self.world.prompt = Some(text.to_string());
    }

    pub fn restart_level(&mut self) {
        self.world.restart_requested = true;
    }

    pub fn load_level(&mut self, level: &str) {
        self.world.request_level(level, 0.0);
    }
}
