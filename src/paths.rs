
use std::path::{Path, PathBuf};

pub const LEVEL_DIR: &str = "Levels";
pub const TEXTURE_DIR: &str = "Textures";
pub const MODEL_DIR: &str = "Models";
pub const SCRIPT_DIR: &str = "Scripts";
pub const SOUND_DIR: &str = "Sounds";
pub const LAST_LEVEL_FILE: &str = "last_level.txt";

pub fn root() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let Some(exe_dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) else {
        return cwd;
    };
    if is_content_root(&exe_dir) {
        return exe_dir;
    }
    for dir in exe_dir.ancestors() {
        if dir.file_name().is_some_and(|n| n == "target") {
            if let Some(project) = dir.parent() {
                if project.join("Cargo.toml").exists() {
                    return project.to_path_buf();
                }
            }
        }
    }
    exe_dir
}

pub fn last_level() -> Option<String> {
    let s = std::fs::read_to_string(LAST_LEVEL_FILE).ok()?;
    let s = s.trim();
    (!s.is_empty() && Path::new(s).is_file()).then(|| s.to_string())
}

pub fn remember_level(path: &str) {
    let _ = std::fs::write(LAST_LEVEL_FILE, path);
}

fn is_content_root(dir: &Path) -> bool {
    [LEVEL_DIR, TEXTURE_DIR, MODEL_DIR].iter().any(|d| dir.join(d).is_dir())
}

pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("RUSTEZ_DATA_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    match std::env::var_os("APPDATA").filter(|d| !d.is_empty()) {
        Some(app) => PathBuf::from(app).join("RustEZ"),
        None => root(),
    }
}

pub fn enter_root() {
    let install = root();
    let data = data_dir();
    let mut here = install.clone();
    if std::fs::create_dir_all(&data).is_ok() {
        if !same_dir(&install, &data) {
            sync_content(&install, &data);
        }
        here = data;
    }
    if std::env::set_current_dir(&here).is_err() {
        let _ = std::env::set_current_dir(&install);
    }
    for d in [LEVEL_DIR, TEXTURE_DIR, MODEL_DIR, SCRIPT_DIR, SOUND_DIR] {
        let _ = std::fs::create_dir_all(d);
    }
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

const MOVED_MARKER: &str = ".levels-copied";
const SCRIPTS_MARKER: &str = ".scripts-copied";

pub fn sync_content(install: &Path, data: &Path) -> usize {
    let mut n = 0;
    for d in [TEXTURE_DIR, MODEL_DIR, SOUND_DIR] {
        n += copy_missing(&install.join(d), &data.join(d));
    }
    let scripts = data.join(SCRIPTS_MARKER);
    if !scripts.exists() {
        n += copy_missing(&install.join(SCRIPT_DIR), &data.join(SCRIPT_DIR));
        let _ = std::fs::write(&scripts, format!("Scripts were copied here from {}.\n", install.display()));
    }
    let marker = data.join(MOVED_MARKER);
    if !marker.exists() {
        n += copy_missing(&install.join(LEVEL_DIR), &data.join(LEVEL_DIR));
        let settings = install.join("export.ron");
        if settings.is_file() && !data.join("export.ron").exists() && std::fs::copy(&settings, data.join("export.ron")).is_ok() {
            n += 1;
        }
        let _ = std::fs::write(
            &marker,
            format!("Levels were copied here from {} (the originals were left there).\n", install.display()),
        );
    }
    n
}

fn copy_missing(from: &Path, to: &Path) -> usize {
    let Ok(rd) = std::fs::read_dir(from) else { return 0 };
    let mut n = 0;
    for e in rd.flatten() {
        let src = e.path();
        let dst = to.join(e.file_name());
        if src.is_dir() {
            n += copy_missing(&src, &dst);
        } else if !dst.exists() {
            let _ = std::fs::create_dir_all(to);
            if std::fs::copy(&src, &dst).is_ok() {
                n += 1;
            }
        }
    }
    n
}

pub fn absolute(path: &str) -> PathBuf {
    let p = PathBuf::from(path);
    if p.is_absolute() {
        p
    } else {
        std::env::current_dir().map(|c| c.join(&p)).unwrap_or(p)
    }
}

pub fn normalize(path: &str) -> String {
    let p = path.replace('\\', "/");
    let lower = p.to_ascii_lowercase();
    for (old, new) in [("assets/textures", TEXTURE_DIR), ("assets/models", MODEL_DIR)] {
        if lower == old {
            return new.to_string();
        }
        if lower.starts_with(old) && lower.as_bytes().get(old.len()) == Some(&b'/') {
            return format!("{new}{}", &p[old.len()..]);
        }
    }
    p
}

pub fn find_level(name: &str) -> Option<PathBuf> {
    let name = normalize(name.trim());
    if name.is_empty() {
        return None;
    }
    let p = Path::new(&name);
    let mut tries = vec![p.to_path_buf(), p.with_extension("ron")];
    if let Some(file) = p.file_name() {
        let in_levels = Path::new(LEVEL_DIR).join(file);
        tries.push(in_levels.with_extension("ron"));
        tries.push(in_levels);
    }
    tries.into_iter().find(|t| crate::pack::is_file(t))
}

pub fn relative(path: &Path) -> String {
    let cwd = std::env::current_dir().ok();
    let rel = cwd.as_deref().and_then(|c| path.strip_prefix(c).ok()).unwrap_or(path);
    rel.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_paths_are_updated() {
        assert_eq!(normalize("assets/textures/bricks"), "Textures/bricks");
        assert_eq!(normalize("assets\\textures\\bricks\\b_Color.png"), "Textures/bricks/b_Color.png");
        assert_eq!(normalize("Assets/Models/chair.ron"), "Models/chair.ron");
        assert_eq!(normalize("Textures/grass"), "Textures/grass");
        assert_eq!(normalize("assets/texturesX/a"), "assets/texturesX/a");
        assert_eq!(normalize("C:/stuff/a.png"), "C:/stuff/a.png");
    }
}

#[cfg(test)]
mod sync_tests {
    use super::*;

    #[test]
    fn content_is_copied_without_overwriting_and_levels_only_once() {
        let base = std::env::temp_dir().join("rustez_sync_test");
        let _ = std::fs::remove_dir_all(&base);
        let (install, data) = (base.join("install"), base.join("data"));
        std::fs::create_dir_all(install.join("Textures/bricks")).unwrap();
        std::fs::create_dir_all(install.join("Levels")).unwrap();
        std::fs::write(install.join("Textures/bricks/b_Color.png"), "built-in").unwrap();
        std::fs::write(install.join("Levels/mine.ron"), "old level").unwrap();
        std::fs::create_dir_all(install.join("Scripts")).unwrap();
        std::fs::write(install.join("Scripts/Door.rhai"), "fn tick(dt) {}").unwrap();
        std::fs::create_dir_all(data.join("Textures/bricks")).unwrap();
        std::fs::write(data.join("Textures/bricks/b_Color.png"), "my edit").unwrap();

        assert_eq!(sync_content(&install, &data), 2, "only the level and the script are new");
        assert!(data.join("Scripts/Door.rhai").exists());
        assert_eq!(std::fs::read_to_string(data.join("Textures/bricks/b_Color.png")).unwrap(), "my edit");
        assert_eq!(std::fs::read_to_string(data.join("Levels/mine.ron")).unwrap(), "old level");
        assert!(install.join("Levels/mine.ron").exists(), "originals are left alone");

        std::fs::remove_file(data.join("Levels/mine.ron")).unwrap();
        std::fs::remove_file(data.join("Scripts/Door.rhai")).unwrap();
        std::fs::remove_dir_all(data.join("Textures")).unwrap();
        assert_eq!(sync_content(&install, &data), 1);
        assert!(!data.join("Levels/mine.ron").exists());
        assert!(!data.join("Scripts/Door.rhai").exists());
        assert!(data.join("Textures/bricks/b_Color.png").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
