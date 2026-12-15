
use std::path::{Path, PathBuf};

use super::Editor;
use super::toast::Kind;
use crate::paths::{LEVEL_DIR, MODEL_DIR, TEXTURE_DIR};
use crate::texture::{is_extra_map, is_image};

impl Editor {
    pub fn import_files(&mut self, files: Vec<PathBuf>) {
        let images: Vec<PathBuf> = files.iter().filter(|p| p.is_file() && is_image(p)).cloned().collect();
        let mut imported = 0;
        let mut level_to_open = None;

        if images.len() > 1 && images.iter().any(|p| is_extra_map(p)) {
            let name = material_name(&images);
            match copy_into_new_folder(&images, Path::new(TEXTURE_DIR), &name) {
                Ok(dir) => {
                    self.note(Kind::Ok, format!("Imported texture {} ({} maps)", rel(&dir), images.len()));
                    imported += 1;
                }
                Err(e) => self.note(Kind::Error, format!("{e}")),
            }
        } else {
            for p in &images {
                match copy_file(p, Path::new(TEXTURE_DIR)) {
                    Ok(dst) => {
                        self.note(Kind::Ok, format!("Imported texture {}", rel(&dst)));
                        imported += 1;
                    }
                    Err(e) => self.note(Kind::Error, format!("{e}")),
                }
            }
        }

        let sounds: Vec<PathBuf> = files.iter().filter(|p| p.is_file() && crate::audio::is_sound(p)).cloned().collect();
        for p in &sounds {
            match copy_file(p, Path::new(crate::audio::SOUND_DIR)) {
                Ok(dst) => {
                    self.note(Kind::Ok, format!("Imported sound {}", rel(&dst)));
                    imported += 1;
                }
                Err(e) => self.note(Kind::Error, format!("{e}")),
            }
        }

        for p in files.iter().filter(|p| !images.contains(p) && !sounds.contains(p)) {
            let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if (p.is_dir() && crate::convert::folder_has_models(p)) || (p.is_file() && crate::convert::is_archive(p)) {
                let res = if p.is_dir() { crate::convert::import_folder(p) } else { crate::convert::import_archive(p) };
                match res {
                    Ok(r) => {
                        for m in &r.models {
                            self.note(Kind::Ok, format!("Imported model {m}"));
                        }
                        for s in &r.sounds {
                            self.note(Kind::Ok, format!("Imported sound {s}"));
                        }
                        for n in r.notes {
                            self.world.log(n);
                        }
                        imported += r.models.len() + r.sounds.len();
                    }
                    Err(e) => self.note(Kind::Error, e),
                }
                continue;
            }
            if p.is_file() && crate::convert::is_model(p) {
                match crate::convert::import_model(p, None) {
                    Ok((m, notes)) => {
                        self.note(Kind::Ok, format!("Imported model {m}"));
                        for n in notes {
                            self.world.log(n);
                        }
                        imported += 1;
                    }
                    Err(e) => self.note(Kind::Error, e),
                }
                continue;
            }
            if p.is_dir() {
                let maps: Vec<PathBuf> = std::fs::read_dir(p)
                    .map(|rd| rd.flatten().map(|e| e.path()).filter(|f| f.is_file() && is_image(f)).collect())
                    .unwrap_or_default();
                if maps.is_empty() {
                    self.note(Kind::Info, format!("Skipped folder {}: no PNG or JPEG images in it", file_name(p)));
                    continue;
                }
                match copy_into_new_folder(&maps, Path::new(TEXTURE_DIR), &file_name(p)) {
                    Ok(dir) => {
                        self.note(Kind::Ok, format!("Imported texture {} ({} images)", rel(&dir), maps.len()));
                        imported += 1;
                    }
                    Err(e) => self.note(Kind::Error, format!("{e}")),
                }
            } else if ext == "ron" {
                let path = p.to_string_lossy().to_string();
                let (dir, kind) = if crate::model::Model::load(&path).is_ok() {
                    (MODEL_DIR, "model")
                } else if crate::world::Level::load(p).is_ok() {
                    (LEVEL_DIR, "level")
                } else {
                    self.note(Kind::Info, format!("Skipped {}: not a RustEZ model or level", file_name(p)));
                    continue;
                };
                match copy_file(p, Path::new(dir)) {
                    Ok(dst) => {
                        self.note(Kind::Ok, format!("Imported {kind} {}", rel(&dst)));
                        imported += 1;
                        if kind == "level" {
                            level_to_open = Some(rel(&dst));
                        }
                    }
                    Err(e) => self.note(Kind::Error, format!("{e}")),
                }
            } else {
                self.note(Kind::Info, format!(
                    "Skipped {}: RustEZ imports images, texture folders, sounds, models (OBJ, glTF, GLB, or FBX and .blend with Blender), zip/rar/7z archives, and .ron models or levels",
                    file_name(p)
                ));
            }
        }

        if imported > 0 {
            self.content_tab = true;
            self.thumbs.clear();
            self.reload_textures = true;
        }
        if let Some(level) = level_to_open {
            if self.playing() {
                self.world.log(format!("Stop playing, then open {level}"));
            } else {
                self.open(&level);
            }
        }
    }
}

fn material_name(files: &[PathBuf]) -> String {
    let stems: Vec<String> = files.iter().filter_map(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).collect();
    let first = stems.first().cloned().unwrap_or_default();
    let mut len = first.len();
    for s in &stems[1..] {
        len = len.min(first.bytes().zip(s.bytes()).take_while(|(a, b)| a == b).count());
    }
    let mut name = first[..len].trim_end_matches(['_', '-', ' ', '.']).to_string();
    while !name.is_char_boundary(name.len()) {
        name.pop();
    }
    if name.len() < 2 { "material".to_string() } else { name }
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

fn rel(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn free_path(dir: &Path, stem: &str, ext: Option<&str>) -> PathBuf {
    let make = |s: String| match ext {
        Some(e) => dir.join(format!("{s}.{e}")),
        None => dir.join(s),
    };
    let mut p = make(stem.to_string());
    let mut n = 2;
    while p.exists() {
        p = make(format!("{stem}_{n}"));
        n += 1;
    }
    p
}

fn copy_file(src: &Path, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
    let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
    let ext = src.extension().map(|e| e.to_string_lossy().to_string());
    let dst = free_path(dir, &stem, ext.as_deref());
    std::fs::copy(src, &dst).map_err(|e| format!("can't copy {}: {e}", src.display()))?;
    Ok(dst)
}

fn copy_into_new_folder(files: &[PathBuf], dir: &Path, name: &str) -> Result<PathBuf, String> {
    let folder = free_path(dir, name, None);
    std::fs::create_dir_all(&folder).map_err(|e| format!("can't create {}: {e}", folder.display()))?;
    for f in files {
        std::fs::copy(f, folder.join(f.file_name().unwrap_or_default()))
            .map_err(|e| format!("can't copy {}: {e}", f.display()))?;
    }
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_names() {
        let n = |v: &[&str]| material_name(&v.iter().map(PathBuf::from).collect::<Vec<_>>());
        assert_eq!(n(&["Rock051_2K_Color.jpg", "Rock051_2K_NormalGL.jpg", "Rock051_2K_Roughness.jpg"]), "Rock051_2K");
        assert_eq!(n(&["a_Color.png", "b_Normal.png"]), "material");
    }
}
