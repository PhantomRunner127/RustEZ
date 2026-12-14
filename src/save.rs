use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::actor::{Actor, ActorId};
use crate::world::World;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveGame {
    pub level: String,
    pub score: i32,
    pub globals: BTreeMap<String, f32>,
    pub actors: Vec<Actor>,
    pub time: f32,
}

pub fn dir() -> PathBuf {
    crate::paths::data_dir().join("Saves")
}

fn clean(slot: &str) -> String {
    let s: String = slot.trim().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' }).collect();
    if s.is_empty() { "save".into() } else { s }
}

pub fn file(slot: &str) -> PathBuf {
    dir().join(format!("{}.ron", clean(slot)))
}

pub fn exists(slot: &str) -> bool {
    file(slot).is_file()
}

pub fn delete(slot: &str) -> bool {
    std::fs::remove_file(file(slot)).is_ok()
}

pub fn slots() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            (p.extension().is_some_and(|x| x == "ron") && p.file_stem().is_some_and(|s| s != "values")).then(|| p.file_stem().unwrap().to_string_lossy().into_owned())
        })
        .collect();
    v.sort();
    v
}

pub fn snapshot(world: &World) -> SaveGame {
    SaveGame {
        level: world.name.clone(),
        score: world.score,
        globals: world.vars.iter().map(|(k, v)| (k.clone(), *v)).collect(),
        actors: world.actors.iter().filter(|a| !a.rt.pending_destroy && !a.is_template()).cloned().collect(),
        time: world.time,
    }
}

pub fn save(world: &World, slot: &str) -> Result<(), String> {
    let text = ron::ser::to_string_pretty(&snapshot(world), ron::ser::PrettyConfig::default().struct_names(false)).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    std::fs::write(file(slot), text).map_err(|e| format!("Could not save game: {e}"))
}

pub fn read(slot: &str) -> Result<SaveGame, String> {
    let text = std::fs::read_to_string(file(slot)).map_err(|_| format!("No saved game called '{}'", clean(slot)))?;
    ron::from_str(&text).map_err(|e| format!("Saved game '{}' is damaged: {e}", clean(slot)))
}

pub fn apply(world: &mut World, save: SaveGame) {
    world.score = save.score;
    world.vars = save.globals.into_iter().collect::<HashMap<_, _>>();
    let saved: HashMap<ActorId, Actor> = save.actors.into_iter().map(|a| (a.id, a)).collect();
    let mut gone = Vec::new();
    for a in &mut world.actors {
        if a.is_template() || a.rt.pending_destroy {
            continue;
        }
        match saved.get(&a.id) {
            Some(s) if s.name == a.name => {
                a.transform = s.transform;
                a.hidden_in_game = s.hidden_in_game;
                a.vars = s.vars.clone();
                a.tags = s.tags.clone();
                if let (Some(p), Some(sp)) = (a.physics.as_mut(), s.physics.as_ref()) {
                    p.velocity = sp.velocity;
                    p.simulate = sp.simulate;
                }
                if let (Some(u), Some(su)) = (a.ui.as_mut(), s.ui.as_ref()) {
                    u.text = su.text.clone();
                    u.value = su.value;
                }
                if let (Some(m), Some(sm)) = (a.mesh.as_mut(), s.mesh.as_ref()) {
                    m.color = sm.color;
                    m.glow = sm.glow;
                }
                if let (Some(t), Some(st)) = (a.terrain.as_mut(), s.terrain.as_ref()) {
                    *t = st.clone();
                }
            }
            _ => gone.push(a.id),
        }
    }
    for id in gone {
        world.destroy(id);
    }
    let mut fresh: Vec<Actor> = saved.into_values().filter(|s| world.get(s.id).is_none_or(|a| a.name != s.name)).collect();
    fresh.sort_by_key(|a| a.id);
    for mut a in fresh {
        a.rt = Default::default();
        a.id = ActorId(0);
        world.spawn(a);
    }
}

fn values_file() -> PathBuf {
    dir().join("values.ron")
}

pub fn values() -> BTreeMap<String, String> {
    std::fs::read_to_string(values_file()).ok().and_then(|t| ron::from_str(&t).ok()).unwrap_or_default()
}

pub fn set_value(key: &str, value: String) -> Result<(), String> {
    let mut all = values();
    all.insert(key.to_string(), value);
    let text = ron::ser::to_string_pretty(&all, Default::default()).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    std::fs::write(values_file(), text).map_err(|e| e.to_string())
}
