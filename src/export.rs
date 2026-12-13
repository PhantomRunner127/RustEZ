
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::script::Registry;
use crate::world::Level;

pub const SETTINGS_FILE: &str = "export.ron";
pub const GAME_FILE: &str = "game.ron";
pub const DATA_DIR: &str = "Data";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct GameSettings {
    pub title: String,
    pub version: String,
    pub author: String,
    pub start_level: String,
    pub icon: Option<String>,
    pub window_width: u32,
    pub window_height: u32,
    pub fullscreen: bool,
    pub maximized: bool,
    pub resizable: bool,
    pub vsync: bool,
    pub mouse_sensitivity: f32,
    pub show_fps: bool,
    pub include_all_levels: bool,
    pub pack_files: bool,
    pub output_dir: String,
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            title: "My Game".into(),
            version: "1.0".into(),
            author: String::new(),
            start_level: "Levels/demo.ron".into(),
            icon: None,
            window_width: 1280,
            window_height: 720,
            fullscreen: false,
            maximized: false,
            resizable: true,
            vsync: true,
            mouse_sensitivity: 1.0,
            show_fps: false,
            include_all_levels: false,
            pack_files: true,
            output_dir: "Exports".into(),
        }
    }
}

impl GameSettings {
    pub fn load(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        ron::from_str(&text).map_err(|e| format!("Could not parse {}: {e}", path.display()))
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default().struct_names(false))
            .map_err(|e| e.to_string())?;
        std::fs::write(path.as_ref(), text).map_err(|e| format!("Could not write {}: {e}", path.as_ref().display()))
    }

    pub fn icon_image(&self) -> Option<image::RgbaImage> {
        let p = self.icon.as_deref().filter(|p| !p.trim().is_empty())?;
        image::open(p).ok().map(|i| i.to_rgba8())
    }
}

pub fn exported_game() -> Option<(PathBuf, GameSettings)> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let file = dir.join(GAME_FILE);
    if !file.is_file() {
        return None;
    }
    match GameSettings::load(&file) {
        Ok(s) => Some((dir, s)),
        Err(e) => {
            eprintln!("{e}");
            None
        }
    }
}

pub fn safe_name(title: &str) -> String {
    let s: String = title
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && !c.is_control())
        .collect();
    let s = s.trim().trim_end_matches('.').trim().to_string();
    if s.is_empty() { "Game".into() } else { s }
}

pub fn icon_pngs(img: &image::RgbaImage) -> Vec<(u32, Vec<u8>)> {
    let square = make_square(img);
    [16u32, 24, 32, 48, 64, 128, 256]
        .iter()
        .map(|&s| {
            let small = image::imageops::resize(&square, s, s, image::imageops::FilterType::Lanczos3);
            let mut bytes = Vec::new();
            small
                .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
                .expect("encode PNG");
            (s, bytes)
        })
        .collect()
}

pub fn make_square(img: &image::RgbaImage) -> image::RgbaImage {
    let (w, h) = img.dimensions();
    let n = w.max(h).max(1);
    let mut out = image::RgbaImage::new(n, n);
    image::imageops::overlay(&mut out, img, ((n - w) / 2) as i64, ((n - h) / 2) as i64);
    out
}

pub struct ExportReport {
    pub folder: PathBuf,
    pub exe: PathBuf,
    pub textures: usize,
    pub levels: Vec<String>,
    pub warnings: Vec<String>,
}

pub fn export_game(settings: &GameSettings, level: &Level, registry: &Registry) -> Result<ExportReport, String> {
    let mut warnings = Vec::new();
    let name = safe_name(&settings.title);
    let folder = Path::new(if settings.output_dir.trim().is_empty() { "Exports" } else { settings.output_dir.trim() }).join(&name);

    if folder.exists() {
        if !folder.join(GAME_FILE).is_file() {
            return Err(format!(
                "{} already exists and isn't an exported game. Pick another title or output folder.",
                folder.display()
            ));
        }
        std::fs::remove_dir_all(&folder)
            .map_err(|e| format!("Could not replace the old export (is the game still running?): {e}"))?;
    }
    std::fs::create_dir_all(&folder).map_err(|e| format!("Could not create {}: {e}", folder.display()))?;

    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(&me, &exe).map_err(|e| format!("Could not copy the program: {e}"))?;

    let mut game = settings.clone();
    game.output_dir = String::new();
    match settings.icon_image() {
        Some(img) => {
            let pngs = icon_pngs(&img);
            #[cfg(windows)]
            if let Err(e) = set_exe_icon(&exe, &pngs) {
                warnings.push(format!("Could not put the icon in the .exe ({e}); the window still uses it."));
            }
            let big = &pngs.last().unwrap().1;
            std::fs::write(folder.join("icon.png"), big).map_err(|e| e.to_string())?;
            game.icon = Some("icon.png".into());
        }
        None => {
            if settings.icon.as_deref().is_some_and(|p| !p.trim().is_empty()) {
                warnings.push(format!("Could not load the icon {}; using the RustEZ icon.", settings.icon.as_deref().unwrap()));
            }
            game.icon = None;
        }
    }

    let start_dest = export_level_path(&settings.start_level);
    game.start_level = start_dest.clone();
    let mut queue: Vec<(String, Option<Level>)> = vec![(settings.start_level.clone(), Some(level.clone()))];
    let mut refs = script_level_refs(&crate::paths::root());
    refs.extend(script_level_refs(Path::new(".")));
    for name in refs {
        queue.push((name, None));
    }
    if settings.include_all_levels {
        if let Ok(rd) = std::fs::read_dir(crate::paths::LEVEL_DIR) {
            for e in rd.flatten() {
                if e.path().extension().is_some_and(|x| x == "ron") {
                    queue.push((e.path().to_string_lossy().replace('\\', "/"), None));
                }
            }
        }
    }
    let mut levels: Vec<(String, Level)> = Vec::new();
    let mut done = BTreeSet::new();
    let mut used = BTreeSet::new();
    while !queue.is_empty() {
        let (name, given) = queue.remove(0);
        let (source, mut lvl) = match given {
            Some(l) => (name.clone(), l),
            None => {
                let Some(file) = crate::paths::find_level(&name) else {
                    warnings.push(format!("Level {name} is used but wasn't found"));
                    continue;
                };
                let file = file.to_string_lossy().replace('\\', "/");
                match Level::load(&file) {
                    Ok(l) => (file, l),
                    Err(e) => {
                        warnings.push(e);
                        continue;
                    }
                }
            }
        };
        let dest = export_level_path(&source);
        if !done.insert(dest.to_ascii_lowercase()) {
            continue;
        }
        for a in &mut lvl.actors {
            for b in &mut a.behaviors {
                if let crate::behavior::Behavior::Goal { next_level, .. } = b {
                    if !next_level.trim().is_empty() {
                        queue.push((next_level.clone(), None));
                        if let Some(f) = crate::paths::find_level(next_level) {
                            *next_level = export_level_path(&f.to_string_lossy());
                        }
                    }
                }
            }
        }
        level_textures(&mut lvl, &mut used);
        levels.push((dest, lvl));
    }
    for (prefab, _) in registry.prefab_list() {
        if let Some(mut a) = registry.make_prefab(prefab) {
            if let Some(t) = a.mesh.as_mut().and_then(|m| m.texture.as_mut()) {
                export_texture(t, &mut used);
            }
        }
    }

    let mut files: Vec<(String, Source)> = Vec::new();
    let mut textures = 0;
    for (from, to) in &used {
        let src = Path::new(from);
        if src.is_dir() {
            let mut found = Vec::new();
            list_files(src, to, &mut found);
            textures += found.len();
            files.extend(found.into_iter().map(|(to, p)| (to, Source::Disk(p))));
        } else if src.is_file() {
            textures += 1;
            files.push((to.clone(), Source::Disk(src.to_path_buf())));
        } else {
            warnings.push(format!("Texture {from}: not found"));
        }
    }
    for name in crate::rhai_script::names() {
        let file = crate::rhai_script::file(&name);
        files.push((file.to_string_lossy().replace('\\', "/"), Source::Disk(file)));
    }
    let sounds = crate::audio::available();
    for s in &sounds {
        files.push((s.clone(), Source::Disk(PathBuf::from(s))));
    }
    for (dest, lvl) in &levels {
        for a in &lvl.actors {
            if let Some(s) = a.audio.as_ref().and_then(|c| c.sound.as_ref()) {
                if !sounds.contains(s) {
                    warnings.push(format!("Sound {s} (on {} in {dest}): not found", a.name));
                }
            }
        }
    }
    for (dest, lvl) in &levels {
        let text = ron::ser::to_string_pretty(lvl, ron::ser::PrettyConfig::default().struct_names(false))
            .map_err(|e| format!("Could not save level {dest}: {e}"))?;
        files.push((dest.clone(), Source::Bytes(text.into_bytes())));
    }

    if settings.pack_files {
        let data = folder.join(DATA_DIR);
        std::fs::create_dir_all(&data).map_err(|e| e.to_string())?;
        let mut groups: std::collections::BTreeMap<String, Vec<&(String, Source)>> = Default::default();
        for f in &files {
            let top = f.0.split('/').next().unwrap_or("data").to_lowercase();
            let group = if f.0.contains('/') { top } else { "data".into() };
            groups.entry(group).or_default().push(f);
        }
        for (group, items) in groups {
            let mut w = crate::pack::PackWriter::create(&data.join(format!("{group}.pak")))?;
            for (to, src) in items {
                match src.bytes() {
                    Ok(b) => w.add(to, &b)?,
                    Err(e) => warnings.push(format!("{to}: {e}")),
                }
            }
            w.finish()?;
        }
    } else {
        for (to, src) in &files {
            let dst = folder.join(to);
            if let Some(d) = dst.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let r = match src {
                Source::Disk(p) => std::fs::copy(p, &dst).map(|_| ()),
                Source::Bytes(b) => std::fs::write(&dst, b),
            };
            if let Err(e) = r {
                warnings.push(format!("{to}: {e}"));
            }
        }
    }

    let mut level_names: Vec<String> = levels.into_iter().map(|(d, _)| d).collect();
    level_names.sort();
    game.save(folder.join(GAME_FILE))?;
    Ok(ExportReport { folder, exe, textures, levels: level_names, warnings })
}

enum Source {
    Disk(PathBuf),
    Bytes(Vec<u8>),
}

impl Source {
    fn bytes(&self) -> Result<Vec<u8>, String> {
        match self {
            Source::Disk(p) => std::fs::read(p).map_err(|e| format!("could not read {}: {e}", p.display())),
            Source::Bytes(b) => Ok(b.clone()),
        }
    }
}

fn list_files(dir: &Path, to: &str, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = format!("{to}/{}", e.file_name().to_string_lossy());
        if p.is_dir() {
            list_files(&p, &name, out);
        } else {
            out.push((name, p));
        }
    }
}

fn export_level_path(path: &str) -> String {
    let p = crate::paths::normalize(path);
    let rel = crate::paths::relative(Path::new(&p));
    let rel_path = Path::new(&rel);
    let inside = !rel_path.is_absolute() && !rel.starts_with("..") && !rel.is_empty();
    if inside {
        rel
    } else {
        let n = rel_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "main.ron".into());
        format!("{}/{n}", crate::paths::LEVEL_DIR)
    }
}

fn export_texture(t: &mut String, used: &mut BTreeSet<(String, String)>) {
    let fixed = crate::paths::normalize(t);
    let p = Path::new(&fixed);
    let inside = if p.is_absolute() {
        let n = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        format!("{}/{n}", crate::paths::TEXTURE_DIR)
    } else {
        fixed.clone()
    };
    used.insert((fixed, inside.clone()));
    *t = inside;
}

fn level_textures(level: &mut Level, used: &mut BTreeSet<(String, String)>) {
    if let Some(t) = level.settings.crosshair.texture.as_mut() {
        export_texture(t, used);
    }
    for a in &mut level.actors {
        if let Some(t) = a.ui.as_mut().and_then(|u| u.image.as_mut()) {
            export_texture(t, used);
        }
        if let Some(m) = a.mesh.as_mut() {
            if let Some(t) = m.texture.as_mut() {
                export_texture(t, used);
            }
            if let Some(model) = m.model.as_mut() {
                for f in &mut model.faces {
                    if let Some(t) = f.texture.as_mut() {
                        export_texture(t, used);
                    }
                }
            }
        }
    }
}

pub fn script_level_refs(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for dir in [crate::paths::SCRIPT_DIR, "src", "examples"] {
        scan_rs(&root.join(dir), &mut out);
    }
    out.sort();
    out.dedup();
    out
}

fn scan_rs(dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            scan_rs(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs" || x == "rhai") {
            if let Ok(text) = std::fs::read_to_string(&p) {
                out.extend(load_level_calls(&text));
                if p.extension().is_some_and(|x| x == "rhai") {
                    out.extend(string_literals(&text).into_iter().filter(|s| is_level_name(s)));
                }
            }
        }
    }
}

fn is_level_name(s: &str) -> bool {
    crate::paths::find_level(s).is_some_and(|p| {
        p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ron"))
            && p.components().any(|c| c.as_os_str().eq_ignore_ascii_case(crate::paths::LEVEL_DIR))
    })
}

pub fn string_literals(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in code.lines() {
        let mut rest = line;
        loop {
            let (Some(q), c) = (rest.find('"'), rest.find("//")) else { break };
            if c.is_some_and(|c| c < q) {
                break;
            }
            let s = &rest[q + 1..];
            let Some(end) = s.find('"') else { break };
            let name = &s[..end];
            if !name.trim().is_empty() && name.len() <= 100 && name.chars().all(|c| c.is_alphanumeric() || " _-./".contains(c)) {
                out.push(name.to_string());
            }
            rest = &s[end + 1..];
        }
    }
    out
}

pub fn load_level_calls(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    const CALL: &str = concat!("load_", "level(");
    for line in code.lines() {
        let line = line.split("//").next().unwrap_or("");
        let mut rest = line;
        while let Some(i) = rest.find(CALL) {
            rest = &rest[i + CALL.len()..];
            let Some(s) = rest.trim_start().strip_prefix('"') else { continue };
            let Some(end) = s.find('"') else { continue };
            let name = &s[..end];
            let closed = s[end + 1..].trim_start().starts_with(')');
            let plain = name.chars().all(|c| c.is_alphanumeric() || " _-./:".contains(c));
            if closed && plain && !name.trim().is_empty() {
                out.push(name.to_string());
            }
        }
    }
    out
}

#[cfg(windows)]
pub fn set_exe_icon(exe: &Path, pngs: &[(u32, Vec<u8>)]) -> Result<(), String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn BeginUpdateResourceW(file: *const u16, delete_existing: i32) -> *mut c_void;
        fn UpdateResourceW(h: *mut c_void, ty: *const u16, name: *const u16, lang: u16, data: *const c_void, size: u32) -> i32;
        fn EndUpdateResourceW(h: *mut c_void, discard: i32) -> i32;
    }
    const RT_ICON: usize = 3;
    const RT_GROUP_ICON: usize = 14;
    let id = |n: usize| n as *const u16;

    let wide: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let h = BeginUpdateResourceW(wide.as_ptr(), 1);
        if h.is_null() {
            return Err("can't open the .exe for writing".into());
        }
        let mut group = Vec::new();
        group.extend(0u16.to_le_bytes());
        group.extend(1u16.to_le_bytes());
        group.extend((pngs.len() as u16).to_le_bytes());
        for (i, (size, png)) in pngs.iter().enumerate() {
            let dim = if *size >= 256 { 0 } else { *size as u8 };
            group.extend([dim, dim, 0, 0]);
            group.extend(1u16.to_le_bytes());
            group.extend(32u16.to_le_bytes());
            group.extend((png.len() as u32).to_le_bytes());
            group.extend(((i + 1) as u16).to_le_bytes());
            if UpdateResourceW(h, id(RT_ICON), id(i + 1), 0, png.as_ptr().cast(), png.len() as u32) == 0 {
                EndUpdateResourceW(h, 1);
                return Err("can't write the icon images".into());
            }
        }
        if UpdateResourceW(h, id(RT_GROUP_ICON), id(1), 0, group.as_ptr().cast(), group.len() as u32) == 0 {
            EndUpdateResourceW(h, 1);
            return Err("can't write the icon".into());
        }
        if EndUpdateResourceW(h, 0) == 0 {
            return Err("can't save the .exe".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_icons() {
        assert_eq!(safe_name("My Game: Part 2?"), "My Game Part 2");
        assert_eq!(safe_name("  ..  "), "Game");
        let img = image::RgbaImage::from_pixel(300, 120, image::Rgba([255, 0, 0, 255]));
        let sq = make_square(&img);
        assert_eq!(sq.dimensions(), (300, 300));
        assert_eq!(sq.get_pixel(0, 0)[3], 0);
        assert_eq!(sq.get_pixel(150, 150)[0], 255);
        let pngs = icon_pngs(&img);
        assert_eq!(pngs.len(), 7);
        assert_eq!(pngs[6].0, 256);
    }

    #[test]
    fn finds_quoted_text() {
        let code = "let next_level = \"ptm_main_menu\"; // \"not this\"\nload_level(next_level); x(\"a\", \"Levels/b.ron\", \"bad\\n\");";
        assert_eq!(string_literals(code), vec!["ptm_main_menu", "a", "Levels/b.ron"]);
    }

    #[test]
    fn finds_load_level_calls() {
        let call = "load_level(";
        let code = format!(
            "ctx.{call}\"Levels/two.ron\"); ctx.{call} \"three\" ); ctx.{call}name); x.{call}&format!(\"l{{n}}\")); // ctx.{call}\"old\")"
        );
        assert_eq!(load_level_calls(&code), vec!["Levels/two.ron", "three"]);
    }
}
