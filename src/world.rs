
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::actor::*;
use crate::camera::ViewCamera;
use crate::math::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldSettings {
    pub sky_color: Color,
    pub ambient_color: Color,
    pub ambient_intensity: f32,
    pub gravity: f32,
    pub kill_z: f32,
    pub show_score: bool,
    pub lighting: Lighting,
    pub crosshair: Crosshair,
    pub pause_menu: bool,
    pub show_cursor: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crosshair {
    pub style: CrosshairStyle,
    pub texture: Option<String>,
    pub size: f32,
    pub color: Color,
    pub always: bool,
}

impl Default for Crosshair {
    fn default() -> Self {
        Self { style: CrosshairStyle::Dot, texture: None, size: 6.0, color: Color::WHITE, always: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CrosshairStyle {
    None,
    Dot,
    Cross,
    Circle,
    Texture,
}

impl CrosshairStyle {
    pub const ALL: [CrosshairStyle; 5] =
        [CrosshairStyle::None, CrosshairStyle::Dot, CrosshairStyle::Cross, CrosshairStyle::Circle, CrosshairStyle::Texture];

    pub fn label(self) -> &'static str {
        match self {
            CrosshairStyle::None => "None",
            CrosshairStyle::Dot => "Dot",
            CrosshairStyle::Cross => "Cross",
            CrosshairStyle::Circle => "Circle",
            CrosshairStyle::Texture => "Texture (your image)",
        }
    }
}

impl Default for WorldSettings {
    fn default() -> Self {
        Self {
            sky_color: Color::rgb(0.53, 0.72, 0.92),
            ambient_color: Color::rgb(0.75, 0.82, 1.0),
            ambient_intensity: 0.35,
            gravity: 20.0,
            kill_z: -30.0,
            show_score: true,
            lighting: Lighting::default(),
            crosshair: Crosshair::default(),
            pause_menu: true,
            show_cursor: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lighting {
    pub post_processing: bool,
    pub exposure: f32,
    pub tone_mapping: ToneMapping,
    pub bloom: f32,
    pub bloom_threshold: f32,
    pub fog_density: f32,
    pub fog_height: f32,
    pub fog_color: Option<Color>,
    pub ambient_occlusion: f32,
    pub ao_radius: f32,
    pub shadow_quality: ShadowQuality,
    pub sun_in_sky: bool,
    pub vignette: f32,
    pub bounce_light: f32,
    pub light_halos: f32,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            post_processing: true,
            exposure: 1.0,
            tone_mapping: ToneMapping::Aces,
            bloom: 0.25,
            bloom_threshold: 2.5,
            fog_density: 0.001,
            fog_height: 25.0,
            fog_color: None,
            ambient_occlusion: 0.6,
            ao_radius: 0.8,
            shadow_quality: ShadowQuality::High,
            sun_in_sky: true,
            vignette: 0.2,
            bounce_light: 0.6,
            light_halos: 0.3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ToneMapping {
    #[default]
    Aces,
    Filmic,
    Reinhard,
    Off,
}

impl ToneMapping {
    pub const ALL: [ToneMapping; 4] = [ToneMapping::Aces, ToneMapping::Filmic, ToneMapping::Reinhard, ToneMapping::Off];
    pub fn label(self) -> &'static str {
        match self {
            ToneMapping::Aces => "ACES (film)",
            ToneMapping::Filmic => "Filmic",
            ToneMapping::Reinhard => "Reinhard (soft)",
            ToneMapping::Off => "Off",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ShadowQuality {
    Low,
    Medium,
    #[default]
    High,
    Ultra,
}

impl ShadowQuality {
    pub const ALL: [ShadowQuality; 4] = [ShadowQuality::Low, ShadowQuality::Medium, ShadowQuality::High, ShadowQuality::Ultra];
    pub fn resolution(self) -> u32 {
        match self {
            ShadowQuality::Low => 1024,
            ShadowQuality::Medium => 2048,
            ShadowQuality::High => 3072,
            ShadowQuality::Ultra => 4096,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Level {
    pub name: String,
    pub settings: WorldSettings,
    pub editor_camera: ViewCamera,
    pub actors: Vec<Actor>,
}

impl Default for Level {
    fn default() -> Self {
        Self {
            name: "Untitled".into(),
            settings: WorldSettings::default(),
            editor_camera: ViewCamera::default(),
            actors: Vec::new(),
        }
    }
}

impl Level {
    pub fn load(path: impl AsRef<Path>) -> Result<Level, String> {
        let path = path.as_ref();
        let text = crate::pack::read_to_string(path)
            .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        let mut level: Level = ron::from_str(&text).map_err(|e| format!("Could not parse {}: {e}", path.display()))?;
        level.update_paths();
        Ok(level)
    }

    pub fn update_paths(&mut self) {
        for a in &mut self.actors {
            let Some(m) = a.mesh.as_mut() else { continue };
            if let Some(t) = m.texture.as_mut() {
                *t = crate::paths::normalize(t);
            }
            if let Some(model) = m.model.as_mut() {
                for f in &mut model.faces {
                    if let Some(t) = f.texture.as_mut() {
                        *t = crate::paths::normalize(t);
                    }
                }
            }
        }
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default().struct_names(false))
            .map_err(|e| format!("Could not serialize level: {e}"))?;
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
        }
        std::fs::write(path, text).map_err(|e| format!("Could not write {}: {e}", path.display()))
    }
}

#[derive(Clone, Debug)]
pub struct ScreenMessage {
    pub text: String,
    pub time_left: f32,
}

#[derive(Clone, Debug, Default)]
pub struct World {
    pub name: String,
    pub settings: WorldSettings,
    pub editor_camera: ViewCamera,
    pub actors: Vec<Actor>,
    next_id: u64,

    pub time: f32,
    pub score: i32,
    pub vars: HashMap<String, f32>,
    pub hud: BTreeMap<String, String>,
    pub messages: Vec<ScreenMessage>,
    pub banner: Option<String>,
    pub log: Vec<String>,
    pub view_yaw: f32,
    pub looked_at: Option<(ActorId, f32)>,
    pub aim: (Vec3, Vec3),
    pub prompt: Option<String>,
    pub restart_requested: bool,
    pub level_requested: Option<(String, f32)>,
    pub ui_hits: Vec<(ActorId, [f32; 4])>,
    pub view_size: crate::math::Vec2,
    pub hovered: Option<ActorId>,
    pub cursor_override: Option<bool>,
    pub pending_load: Option<String>,
    pub dragging: Option<ActorId>,
    pub nav: Option<crate::nav::NavGrid>,
}

impl World {
    pub fn new() -> Self {
        Self { name: "Untitled".into(), next_id: 1, ..Default::default() }
    }

    pub fn cursor_shown(&self) -> bool {
        self.cursor_override.unwrap_or(self.settings.show_cursor)
    }

    pub fn ui_at(&self, p: crate::math::Vec2) -> impl Iterator<Item = ActorId> + '_ {
        self.ui_hits.iter().rev().filter(move |(_, r)| p.x >= r[0] && p.x <= r[2] && p.y >= r[1] && p.y <= r[3]).map(|(id, _)| *id)
    }

    pub fn from_level(level: Level) -> Self {
        let mut w = World::new();
        w.name = level.name;
        w.settings = level.settings;
        w.editor_camera = level.editor_camera;
        for a in level.actors {
            w.spawn(a);
        }
        w
    }

    pub fn to_level(&self) -> Level {
        Level {
            name: self.name.clone(),
            settings: self.settings.clone(),
            editor_camera: self.editor_camera.clone(),
            actors: self.actors.iter().filter(|a| !a.rt.pending_destroy).cloned().collect(),
        }
    }

    pub fn spawn(&mut self, mut actor: Actor) -> ActorId {
        if self.next_id == 0 {
            self.next_id = 1;
        }
        if actor.id.0 == 0 || self.get(actor.id).is_some() {
            actor.id = ActorId(self.next_id);
        }
        self.next_id = self.next_id.max(actor.id.0 + 1);
        let id = actor.id;
        self.actors.push(actor);
        id
    }

    pub fn spawn_at(&mut self, mut actor: Actor, position: Vec3) -> ActorId {
        actor.transform.position = position;
        self.spawn(actor)
    }

    pub fn destroy(&mut self, id: ActorId) {
        if let Some(a) = self.get_mut(id) {
            a.rt.pending_destroy = true;
        }
    }

    pub fn remove_now(&mut self, id: ActorId) -> Option<Actor> {
        let idx = self.actors.iter().position(|a| a.id == id)?;
        Some(self.actors.remove(idx))
    }

    pub(crate) fn flush_destroyed(&mut self) -> Vec<ActorId> {
        let gone: Vec<ActorId> =
            self.actors.iter().filter(|a| a.rt.pending_destroy).map(|a| a.id).collect();
        self.actors.retain(|a| !a.rt.pending_destroy);
        gone
    }

    pub fn get(&self, id: ActorId) -> Option<&Actor> {
        self.actors.iter().find(|a| a.id == id)
    }

    pub fn get_mut(&mut self, id: ActorId) -> Option<&mut Actor> {
        self.actors.iter_mut().find(|a| a.id == id)
    }

    pub fn alive(&self, id: ActorId) -> bool {
        self.get(id).is_some_and(|a| !a.rt.pending_destroy)
    }

    pub fn find(&self, name: &str) -> Option<ActorId> {
        self.actors.iter().find(|a| a.name == name && !a.rt.pending_destroy).map(|a| a.id)
    }

    pub fn find_tagged(&self, tag: &str) -> Vec<ActorId> {
        self.actors.iter().filter(|a| a.has_tag(tag) && !a.rt.pending_destroy).map(|a| a.id).collect()
    }

    pub fn player(&self) -> Option<ActorId> {
        self.actors.iter().find(|a| a.is_player() && !a.rt.pending_destroy).map(|a| a.id)
    }

    pub fn position(&self, id: ActorId) -> Option<Vec3> {
        self.get(id).map(|a| a.transform.position)
    }

    pub fn print(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.log(text.clone());
        self.messages.push(ScreenMessage { text, time_left: 4.0 });
        if self.messages.len() > 8 {
            self.messages.remove(0);
        }
    }

    pub fn log(&mut self, text: impl Into<String>) {
        self.log.push(text.into());
        if self.log.len() > 500 {
            self.log.drain(0..100);
        }
    }

    pub fn var(&self, name: &str) -> f32 {
        self.vars.get(name).copied().unwrap_or(0.0)
    }

    pub fn set_var(&mut self, name: &str, value: f32) {
        self.vars.insert(name.to_string(), value);
    }

    pub fn unique_name(&self, base: &str) -> String {
        let base = base.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ');
        let base = if base.is_empty() { "Actor" } else { base };
        if self.actors.iter().all(|a| a.name != base) {
            return base.to_string();
        }
        (2..).map(|i| format!("{base} {i}")).find(|n| self.actors.iter().all(|a| &a.name != n)).unwrap()
    }

    pub fn raycast(&self, origin: Vec3, dir: Vec3, max: f32, ignore: &[ActorId]) -> Option<RayHit> {
        let dir = dir.normalize_or_zero();
        if dir == Vec3::ZERO {
            return None;
        }
        self.actors
            .iter()
            .filter(|a| !ignore.contains(&a.id) && !a.rt.pending_destroy && !a.is_template() && a.ui.is_none())
            .filter(|a| a.collision != Collision::None && (a.mesh.is_some() || a.terrain.is_some()))
            .filter_map(|a| crate::actor::ray_hit_normal(a, origin, dir).map(|(t, n)| (a.id, t, n)))
            .filter(|h| h.1 <= max)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(actor, distance, normal)| RayHit { actor, distance, point: origin + dir * distance, normal })
    }

    pub fn nav_path(&mut self, from: Vec3, to: Vec3) -> Option<Vec<Vec3>> {
        let fits = self.nav.as_ref().is_some_and(|g| g.covers(from) && g.covers(to));
        if !fits {
            let mid = (from + to) * 0.5;
            let r = (from.distance(to) * 0.5 + 40.0).max(60.0);
            self.nav = Some(crate::nav::NavGrid::build(self, mid, r));
        }
        self.nav.as_ref()?.path(from, to)
    }

    pub fn request_level(&mut self, level: &str, delay: f32) {
        self.level_requested = Some((level.trim().to_string(), self.time + delay.max(0.0)));
    }

    pub fn take_level_request(&mut self) -> Option<String> {
        let due = self.level_requested.as_ref().is_some_and(|(_, at)| self.time >= *at);
        if due { self.level_requested.take().map(|(l, _)| l) } else { None }
    }

    pub fn reset_game_state(&mut self) {
        self.time = 0.0;
        self.score = 0;
        self.vars.clear();
        self.hud.clear();
        self.messages.clear();
        self.banner = None;
        self.restart_requested = false;
        self.level_requested = None;
        self.nav = None;
        for a in &mut self.actors {
            a.rt = ActorRuntime::default();
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RayHit {
    pub actor: ActorId,
    pub distance: f32,
    pub point: Vec3,
    pub normal: Vec3,
}
