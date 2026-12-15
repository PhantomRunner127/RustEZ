use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::anim::{Channel, Clip, Interp, Key, Track};
use crate::math::*;
use crate::model::{Face, Model};
use crate::paths::{MODEL_DIR, TEXTURE_DIR};
use crate::rig::{Bone, Rig};

const NATIVE: [&str; 4] = ["obj", "gltf", "glb", "fbx"];
const VIA_BLENDER: [&str; 11] = ["blend", "dae", "3ds", "stl", "ply", "abc", "usd", "usdz", "usdc", "usda", "x3d"];
const ARCHIVES: [&str; 6] = ["zip", "rar", "7z", "tar", "gz", "tgz"];

#[derive(Default)]
pub struct Report {
    pub models: Vec<String>,
    pub sounds: Vec<String>,
    pub notes: Vec<String>,
}

pub fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

pub fn is_model(p: &Path) -> bool {
    let e = ext_of(p);
    NATIVE.contains(&e.as_str()) || VIA_BLENDER.contains(&e.as_str())
}

pub fn is_archive(p: &Path) -> bool {
    ARCHIVES.contains(&ext_of(p).as_str())
}

pub fn blender_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("RUSTEZ_BLENDER").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let exe = if cfg!(windows) { "blender.exe" } else { "blender" };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let p = dir.join(exe);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let mut found: Vec<PathBuf> = Vec::new();
    let mut roots: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(v) = std::env::var_os(var) {
            roots.push(PathBuf::from(&v).join("Blender Foundation"));
            roots.push(PathBuf::from(&v).join("Programs").join("Blender Foundation"));
            roots.push(PathBuf::from(&v).join("Steam").join("steamapps").join("common"));
        }
    }
    let mut steam: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(v) = std::env::var_os(var) {
            steam.push(PathBuf::from(v).join("Steam"));
        }
    }
    if let Some(h) = std::env::var_os("HOME") {
        steam.push(PathBuf::from(&h).join(".steam").join("steam"));
        steam.push(PathBuf::from(&h).join("Library").join("Application Support").join("Steam"));
    }
    for s in steam {
        let Ok(text) = std::fs::read_to_string(s.join("steamapps").join("libraryfolders.vdf")) else { continue };
        for line in text.lines() {
            let t = line.trim();
            if !t.starts_with("\"path\"") {
                continue;
            }
            let lib = t.trim_start_matches("\"path\"").trim().trim_matches('"').replace("\\\\", "\\");
            roots.push(PathBuf::from(lib).join("steamapps").join("common"));
        }
    }
    for r in roots {
        let Ok(rd) = std::fs::read_dir(&r) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            if name.contains("blender") && e.path().join(exe).is_file() {
                found.push(e.path().join(exe));
            }
        }
    }
    for p in ["/Applications/Blender.app/Contents/MacOS/Blender", "/usr/bin/blender", "/usr/local/bin/blender", "/snap/bin/blender"] {
        if Path::new(p).is_file() {
            found.push(PathBuf::from(p));
        }
    }
    found.sort();
    found.pop()
}

fn quiet(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

fn scratch(kind: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    std::env::temp_dir().join(format!("rustez_{kind}_{}_{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)))
}

const BLENDER_SCRIPT: &str = r#"
import bpy, sys
src, out = sys.argv[sys.argv.index("--") + 1:][:2]
ext = src.lower().rsplit(".", 1)[-1]
if ext == "blend":
    bpy.ops.wm.open_mainfile(filepath=src)
else:
    bpy.ops.wm.read_factory_settings(use_empty=True)
    if ext == "fbx":
        bpy.ops.import_scene.fbx(filepath=src)
    elif ext == "dae":
        bpy.ops.wm.collada_import(filepath=src)
    elif ext == "3ds":
        bpy.ops.import_scene.max3ds(filepath=src)
    elif ext == "stl":
        bpy.ops.wm.stl_import(filepath=src)
    elif ext == "ply":
        bpy.ops.wm.ply_import(filepath=src)
    elif ext == "abc":
        bpy.ops.wm.alembic_import(filepath=src)
    elif ext in ("usd", "usdz", "usdc", "usda"):
        bpy.ops.wm.usd_import(filepath=src)
    elif ext == "x3d":
        bpy.ops.import_scene.x3d(filepath=src)
bpy.ops.export_scene.gltf(filepath=out, export_format="GLB", export_animations=True, export_apply=False)
"#;

fn blender_convert(src: &Path) -> Result<PathBuf, String> {
    let ext = ext_of(src).to_uppercase();
    let exe = blender_path().ok_or_else(|| {
        format!("{ext} files are converted with Blender, which isn't installed. Install Blender (free, blender.org), or export the model as glTF (.glb) or OBJ.")
    })?;
    let out = scratch("convert").with_extension("glb");
    let res = quiet(std::process::Command::new(&exe).arg("-b").arg("--factory-startup").arg("--python-expr").arg(BLENDER_SCRIPT).arg("--").arg(src).arg(&out))
        .output()
        .map_err(|e| format!("couldn't start Blender: {e}"))?;
    if !out.is_file() {
        let text = format!("{}{}", String::from_utf8_lossy(&res.stdout), String::from_utf8_lossy(&res.stderr));
        let tail: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).rev().take(4).collect();
        return Err(format!("Blender couldn't convert {}: {}", file_name(src), tail.into_iter().rev().collect::<Vec<_>>().join(" | ")));
    }
    Ok(out)
}

pub fn import_model(src: &Path, search_root: Option<&Path>) -> Result<(String, Vec<String>), String> {
    SEARCH_DEPTH.set(if search_root.is_some() { 6 } else { 1 });
    let name = clean_name(&src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "model".into()));
    let ext = ext_of(src);
    let mut notes = Vec::new();
    let model = match ext.as_str() {
        "obj" => obj_model(src, &name, search_root.unwrap_or_else(|| src.parent().unwrap_or(Path::new("."))), &mut notes)?,
        "gltf" | "glb" => gltf_model(src, &name, &mut notes)?,
        "fbx" => crate::fbx::load(src, &name, search_root.unwrap_or_else(|| src.parent().unwrap_or(Path::new("."))), &mut notes)?,
        e if VIA_BLENDER.contains(&e) => {
            let glb = blender_convert(src)?;
            let start = notes.len();
            let m = gltf_model(&glb, &name, &mut notes);
            let tmp = file_name(&glb);
            for n in notes.iter_mut().skip(start) {
                *n = n.replace(&tmp, &file_name(src));
            }
            let _ = std::fs::remove_file(&glb);
            m?
        }
        _ => return Err(format!("{} isn't a model RustEZ can import", file_name(src))),
    };
    if model.faces.is_empty() {
        return Err(format!("{} has no faces to import", file_name(src)));
    }
    let out = free_path(Path::new(MODEL_DIR), &name, Some("ron"));
    let out_s = rel(&out);
    model.save(&out_s)?;
    let (lo, hi) = bounds(&model.points);
    let size = hi - lo;
    notes.push(format!("{out_s}: {} points, {} faces, {:.2} x {:.2} x {:.2} m", model.points.len(), model.faces.len(), size.x, size.y, size.z));
    Ok((out_s, notes))
}

pub fn import_archive(src: &Path) -> Result<Report, String> {
    let dir = scratch("unpack");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let unpacked = unpack(src, &dir);
    let out = unpacked.and_then(|_| import_folder(&dir));
    let _ = std::fs::remove_dir_all(&dir);
    out
}

fn unpack(src: &Path, dir: &Path) -> Result<(), String> {
    if ext_of(src) == "zip" {
        let f = std::fs::File::open(src).map_err(|e| format!("can't open {}: {e}", file_name(src)))?;
        let mut z = zip::ZipArchive::new(f).map_err(|e| format!("{}: {e}", file_name(src)))?;
        if z.extract(dir).is_ok() {
            return Ok(());
        }
    }
    let tar = if cfg!(windows) {
        std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("System32").join("tar.exe")).filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from("tar"))
    } else if Path::new("/usr/bin/bsdtar").is_file() {
        PathBuf::from("/usr/bin/bsdtar")
    } else {
        PathBuf::from("tar")
    };
    let res = quiet(std::process::Command::new(tar).arg("-xf").arg(src).arg("-C").arg(dir))
        .output()
        .map_err(|e| format!("couldn't unpack {}: {e}", file_name(src)))?;
    if !res.status.success() {
        return Err(format!("couldn't unpack {}: {}", file_name(src), String::from_utf8_lossy(&res.stderr).trim()));
    }
    Ok(())
}

fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth > 0 {
                walk(&p, depth - 1, out);
            }
        } else {
            out.push(p);
        }
    }
}

pub fn folder_has_models(dir: &Path) -> bool {
    let mut files = Vec::new();
    walk(dir, 6, &mut files);
    files.iter().any(|p| is_model(p))
}

fn rank(ext: &str, blender: bool) -> Option<u32> {
    Some(match ext {
        "glb" => 0,
        "gltf" => 1,
        "fbx" => 2,
        "blend" if blender => 3,
        "obj" => 4,
        e if blender && VIA_BLENDER.contains(&e) => 5,
        _ => return None,
    })
}

pub fn import_folder(dir: &Path) -> Result<Report, String> {
    let mut files = Vec::new();
    walk(dir, 6, &mut files);
    let blender = blender_path().is_some();
    let mut groups: HashMap<String, Vec<PathBuf>> = HashMap::new();
    for p in files.iter().filter(|p| is_model(p)) {
        let key: String = p.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default().chars().filter(|c| c.is_alphanumeric()).collect();
        groups.entry(key).or_default().push(p.clone());
    }
    let mut report = Report::default();
    let mut keys: Vec<String> = groups.keys().cloned().collect();
    keys.sort();
    let mut skipped = Vec::new();
    for k in keys {
        let mut list = groups.remove(&k).unwrap();
        list.sort_by_key(|p| rank(&ext_of(p), blender).unwrap_or(u32::MAX));
        let best = list[0].clone();
        if rank(&ext_of(&best), blender).is_none() {
            skipped.push(file_name(&best));
            continue;
        }
        match import_model(&best, Some(dir)) {
            Ok((m, notes)) => {
                report.models.push(m);
                report.notes.extend(notes);
            }
            Err(e) => report.notes.push(e),
        }
    }
    if !skipped.is_empty() {
        report.notes.push(format!(
            "Skipped {}: these need Blender to convert. Install Blender (free, blender.org), then import again.",
            skipped.join(", ")
        ));
    }
    for p in files.iter().filter(|p| crate::audio::is_sound(p)) {
        if let Ok(dst) = copy_file(p, Path::new(crate::audio::SOUND_DIR)) {
            report.sounds.push(rel(&dst));
        }
    }
    if report.models.is_empty() && report.sounds.is_empty() && skipped.is_empty() {
        return Err(format!("{} has no models or sounds RustEZ can import", file_name(dir)));
    }
    Ok(report)
}

#[derive(Default, Clone)]
struct ObjMat {
    color: Option<Color>,
    opacity: Option<f32>,
    maps: Vec<(&'static str, PathBuf)>,
}

thread_local! {
    static SEARCH_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(6) };
}

pub(crate) fn find_file(root: &Path, name: &str) -> Option<PathBuf> {
    let want = Path::new(&name.replace('\\', "/")).file_name()?.to_string_lossy().to_ascii_lowercase();
    let mut files = Vec::new();
    walk(root, SEARCH_DEPTH.get(), &mut files);
    files.into_iter().find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_ascii_lowercase() == want))
}

fn read_mtl(path: &Path, root: &Path, mats: &mut HashMap<String, ObjMat>) {
    let Ok(text) = std::fs::read_to_string(path) else { return };
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut cur = String::new();
    for line in text.lines() {
        let line = line.trim();
        let (k, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        match k.to_ascii_lowercase().as_str() {
            "newmtl" => {
                cur = rest.to_string();
                mats.entry(cur.clone()).or_default();
            }
            "d" | "tr" => {
                if let Some(v) = rest.split_whitespace().next().and_then(|s| s.parse::<f32>().ok()) {
                    let op = if k.eq_ignore_ascii_case("tr") { 1.0 - v } else { v };
                    if op < 0.99 && op > 0.0 {
                        mats.entry(cur.clone()).or_default().opacity = Some(op.max(0.05));
                    }
                }
            }
            "kd" => {
                let n: Vec<f32> = rest.split_whitespace().filter_map(|s| s.parse().ok()).collect();
                if n.len() >= 3 && n[0] + n[1] + n[2] > 0.001 {
                    mats.entry(cur.clone()).or_default().color = Some(Color::rgb(n[0], n[1], n[2]));
                }
            }
            "map_kd" | "map_bump" | "bump" | "norm" | "map_pr" | "map_pm" | "map_ke" => {
                let role = match k.to_ascii_lowercase().as_str() {
                    "map_kd" => "Color",
                    "map_pr" => "Roughness",
                    "map_pm" => "Metallic",
                    "map_ke" => "Emissive",
                    _ => "Normal",
                };
                let file = rest.split_whitespace().last().unwrap_or("");
                if file.is_empty() {
                    continue;
                }
                let direct = dir.join(file.replace('\\', "/"));
                let found = if direct.is_file() { Some(direct) } else { find_file(root, file) };
                if let Some(f) = found.filter(|f| crate::texture::is_image(f)) {
                    mats.entry(cur.clone()).or_default().maps.push((role, f));
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn loose_set(root: &Path, hint: &str) -> Vec<(&'static str, PathBuf)> {
    let mut files = Vec::new();
    walk(root, SEARCH_DEPTH.get(), &mut files);
    let mut sets: HashMap<String, Vec<(&'static str, PathBuf)>> = HashMap::new();
    for p in files {
        let Some(role) = crate::texture::map_role(&p) else { continue };
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let prefix = stem.rsplit_once(['_', '-', ' ', '.']).map(|(a, _)| a.to_string()).unwrap_or_default().to_ascii_lowercase();
        sets.entry(prefix).or_default().push((role, p));
    }
    let hint = hint.to_ascii_lowercase();
    let mut best: Option<(i32, String)> = None;
    for (prefix, maps) in &sets {
        if !maps.iter().any(|(r, _)| *r == "Color") {
            continue;
        }
        let score = if !prefix.is_empty() && (hint.contains(prefix.as_str()) || prefix.contains(hint.as_str())) { 10 } else { 0 } + maps.len() as i32;
        if best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, prefix.clone()));
        }
    }
    let with_color = sets.values().filter(|m| m.iter().any(|(r, _)| *r == "Color")).count();
    match best {
        Some((score, prefix)) if score >= 10 || with_color == 1 => sets.remove(&prefix).unwrap_or_default(),
        _ => Vec::new(),
    }
}

pub(crate) fn write_set(folder: &str, maps: &[(&'static str, PathBuf)]) -> Option<String> {
    if !maps.iter().any(|(r, _)| *r == "Color") {
        return None;
    }
    let dir = free_path(Path::new(TEXTURE_DIR), &clean_name(folder), None);
    std::fs::create_dir_all(&dir).ok()?;
    let mut used = Vec::new();
    for (role, src) in maps {
        if used.contains(role) {
            continue;
        }
        used.push(*role);
        let ext = ext_of(src);
        let _ = std::fs::copy(src, dir.join(format!("{}_{role}.{ext}", clean_name(folder))));
    }
    Some(rel(&dir))
}

fn obj_model(src: &Path, name: &str, root: &Path, notes: &mut Vec<String>) -> Result<Model, String> {
    let text = std::fs::read_to_string(src).map_err(|e| format!("can't read {}: {e}", file_name(src)))?;
    let dir = src.parent().unwrap_or(Path::new("."));
    let mut pos: Vec<Vec3> = Vec::new();
    let mut uvs: Vec<Vec2> = Vec::new();
    let mut raw: Vec<(Vec<u32>, Option<Vec<Vec2>>, String)> = Vec::new();
    let mut mats: HashMap<String, ObjMat> = HashMap::new();
    let mut cur = String::new();
    for line in text.lines() {
        let line = line.trim();
        let (k, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        match k {
            "v" => {
                let n: Vec<f32> = rest.split_whitespace().take(3).filter_map(|s| s.parse().ok()).collect();
                if n.len() == 3 {
                    pos.push(Vec3::new(n[0], n[1], n[2]));
                }
            }
            "vt" => {
                let n: Vec<f32> = rest.split_whitespace().take(2).filter_map(|s| s.parse().ok()).collect();
                uvs.push(Vec2::new(n.first().copied().unwrap_or(0.0), 1.0 - n.get(1).copied().unwrap_or(0.0)));
            }
            "usemtl" => cur = rest.trim().to_string(),
            "mtllib" => {
                let p = dir.join(rest.trim().replace('\\', "/"));
                let p = if p.is_file() { Some(p) } else { find_file(root, rest.trim()) };
                if let Some(p) = p {
                    read_mtl(&p, root, &mut mats);
                }
            }
            "f" => {
                let mut v = Vec::new();
                let mut t = Vec::new();
                let mut all_uv = true;
                for c in rest.split_whitespace() {
                    let mut parts = c.split('/');
                    let idx = |s: Option<&str>, n: usize| -> Option<usize> {
                        let i: i64 = s?.parse().ok()?;
                        let i = if i < 0 { n as i64 + i } else { i - 1 };
                        (i >= 0 && (i as usize) < n).then_some(i as usize)
                    };
                    let Some(pi) = idx(parts.next(), pos.len()) else { continue };
                    v.push(pi as u32);
                    match idx(parts.next().filter(|s| !s.is_empty()), uvs.len()) {
                        Some(ti) => t.push(uvs[ti]),
                        None => all_uv = false,
                    }
                }
                if v.len() >= 3 {
                    raw.push((v, all_uv.then_some(t), cur.clone()));
                }
            }
            _ => {}
        }
    }
    let used: Vec<String> = {
        let mut u: Vec<String> = raw.iter().map(|r| r.2.clone()).collect();
        u.sort();
        u.dedup();
        u
    };
    let mut tex: HashMap<String, Option<String>> = HashMap::new();
    for m in &used {
        let mat = mats.get(m).cloned().unwrap_or_default();
        let folder = if used.len() == 1 { name.to_string() } else { format!("{name}_{m}") };
        tex.insert(m.clone(), write_set(&folder, &mat.maps));
    }
    if tex.values().all(|t| t.is_none()) {
        let loose = loose_set(root, name);
        if !loose.is_empty() {
            let set = write_set(name, &loose);
            if let Some(s) = &set {
                notes.push(format!("{}: used the textures found next to it ({s})", file_name(src)));
            }
            for v in tex.values_mut() {
                *v = set.clone();
            }
        }
    }
    let (lo, hi) = bounds(&pos);
    let scale = if (hi - lo).max_element() > 50.0 {
        notes.push(format!("{} looked like it was in centimeters, so it was scaled to meters", file_name(src)));
        0.01
    } else {
        1.0
    };
    let points: Vec<Vec3> = pos.iter().map(|p| *p * scale).collect();
    let faces = raw
        .into_iter()
        .map(|(v, uv, m)| {
            let mut f = Face::new(v);
            f.opacity = mats.get(&m).and_then(|x| x.opacity);
            match tex.get(&m).cloned().flatten() {
                Some(t) => {
                    f.texture = Some(t);
                    f.uv = uv;
                }
                None => f.color = mats.get(&m).and_then(|x| x.color),
            }
            f
        })
        .collect();
    Ok(Model { points, faces, smooth: 40.0, rig: None, clips: Vec::new() })
}

fn to_rgba(d: &gltf::image::Data) -> Option<image::RgbaImage> {
    use gltf::image::Format::*;
    let px: Vec<u8> = match d.format {
        R8G8B8A8 => d.pixels.clone(),
        R8G8B8 => d.pixels.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        R8G8 => d.pixels.chunks_exact(2).flat_map(|c| [c[0], c[1], 0, 255]).collect(),
        R8 => d.pixels.iter().flat_map(|&c| [c, c, c, 255]).collect(),
        _ => return None,
    };
    image::RgbaImage::from_raw(d.width, d.height, px)
}

fn gltf_opacity(mat: &gltf::Material) -> Option<f32> {
    let a = mat.pbr_metallic_roughness().base_color_factor()[3];
    (mat.alpha_mode() == gltf::material::AlphaMode::Blend && a < 0.99).then_some(a.max(0.05))
}

fn gltf_material(mat: &gltf::Material, images: &[gltf::image::Data], folder: &str) -> (Option<String>, Option<Color>) {
    let pbr = mat.pbr_metallic_roughness();
    let f = pbr.base_color_factor();
    let tint = Color::rgb(f[0], f[1], f[2]);
    let white = f[0] > 0.98 && f[1] > 0.98 && f[2] > 0.98;
    let img = |t: Option<gltf::texture::Texture>| t.and_then(|t| images.get(t.source().index())).and_then(to_rgba);
    let Some(color) = img(pbr.base_color_texture().map(|i| i.texture())) else {
        return (None, (!white).then_some(tint));
    };
    let dir = free_path(Path::new(TEXTURE_DIR), &clean_name(folder), None);
    if std::fs::create_dir_all(&dir).is_err() {
        return (None, Some(tint));
    }
    let base = clean_name(folder);
    let _ = color.save(dir.join(format!("{base}_Color.png")));
    if let Some(n) = img(mat.normal_texture().map(|n| n.texture())) {
        let _ = n.save(dir.join(format!("{base}_Normal.png")));
    }
    if let Some(mr) = img(pbr.metallic_roughness_texture().map(|i| i.texture())) {
        let (w, h) = mr.dimensions();
        let rough = image::GrayImage::from_fn(w, h, |x, y| image::Luma([mr.get_pixel(x, y).0[1]]));
        let metal = image::GrayImage::from_fn(w, h, |x, y| image::Luma([mr.get_pixel(x, y).0[2]]));
        let _ = rough.save(dir.join(format!("{base}_Roughness.png")));
        let _ = metal.save(dir.join(format!("{base}_Metallic.png")));
    }
    (Some(rel(&dir)), (!white).then_some(tint))
}

fn local_matrix(t: Vec3, r: Quat, s: Vec3) -> Mat4 {
    Mat4::from_scale_rotation_translation(s, r, t)
}

pub(crate) fn unwrap_deg(prev: f32, mut v: f32) -> f32 {
    while v - prev > 180.0 {
        v -= 360.0;
    }
    while v - prev < -180.0 {
        v += 360.0;
    }
    v
}

struct Sampler {
    node: usize,
    path: u8,
    times: Vec<f32>,
    vals: Vec<[f32; 4]>,
    step: bool,
}

impl Sampler {
    fn at(&self, t: f32) -> [f32; 4] {
        let n = self.times.len();
        if n == 0 {
            return [0.0; 4];
        }
        if t <= self.times[0] || n == 1 {
            return self.vals[0];
        }
        if t >= self.times[n - 1] {
            return self.vals[n - 1];
        }
        let i = self.times.partition_point(|&x| x <= t).max(1) - 1;
        let (t0, t1) = (self.times[i], self.times[i + 1]);
        let k = if self.step || t1 <= t0 { 0.0 } else { (t - t0) / (t1 - t0) };
        let (a, b) = (self.vals[i], self.vals[i + 1]);
        if self.path == 1 {
            let qa = Quat::from_array(a);
            let mut qb = Quat::from_array(b);
            if qa.dot(qb) < 0.0 {
                qb = -qb;
            }
            return qa.slerp(qb, k).normalize().to_array();
        }
        [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k, 0.0]
    }
}

fn gltf_model(src: &Path, name: &str, notes: &mut Vec<String>) -> Result<Model, String> {
    let (doc, buffers, images) = gltf::import(src).map_err(|e| format!("{}: {e}", file_name(src)))?;
    let flip = Mat4::from_scale(Vec3::new(-1.0, 1.0, -1.0));
    let scene = doc.default_scene().or_else(|| doc.scenes().next()).ok_or("the file has no scene")?;
    let count = doc.nodes().count();
    let mut parent: Vec<Option<usize>> = vec![None; count];
    for n in doc.nodes() {
        for c in n.children() {
            parent[c.index()] = Some(n.index());
        }
    }
    let mut order: Vec<usize> = Vec::new();
    let mut stack: Vec<gltf::Node> = scene.nodes().collect();
    stack.reverse();
    while let Some(n) = stack.pop() {
        order.push(n.index());
        let mut kids: Vec<gltf::Node> = n.children().collect();
        kids.reverse();
        stack.extend(kids);
    }
    let rest: Vec<(Vec3, Quat, Vec3)> = doc
        .nodes()
        .map(|n| {
            let (t, r, s) = n.transform().decomposed();
            (Vec3::from(t), Quat::from_array(r), Vec3::from(s))
        })
        .collect();
    let worlds = |locals: &[Mat4]| -> Vec<Mat4> {
        let mut w = vec![Mat4::IDENTITY; count];
        for &i in &order {
            w[i] = match parent[i] {
                Some(p) => w[p] * locals[i],
                None => locals[i],
            };
        }
        w
    };
    let rest_locals: Vec<Mat4> = rest.iter().map(|(t, r, s)| local_matrix(*t, *r, *s)).collect();
    let rest_world = worlds(&rest_locals);

    let skin = order.iter().filter_map(|&i| doc.nodes().nth(i)?.skin()).next();
    let mut bones: Vec<Bone> = Vec::new();
    let mut bone_node: Vec<usize> = Vec::new();
    let mut ibm: Vec<Mat4> = Vec::new();
    let mut bone_of: HashMap<usize, usize> = HashMap::new();
    let mut slot_bone: Vec<usize> = Vec::new();
    if let Some(skin) = &skin {
        let joints: Vec<usize> = skin.joints().map(|j| j.index()).collect();
        let reader = skin.reader(|b| Some(&buffers[b.index()]));
        let mats: Vec<Mat4> = match reader.read_inverse_bind_matrices() {
            Some(it) => it.map(|m| Mat4::from_cols_array_2d(&m)).collect(),
            None => vec![Mat4::IDENTITY; joints.len()],
        };
        let mut names: Vec<String> = Vec::new();
        for &node in order.iter().filter(|n| joints.contains(n)) {
            let k = joints.iter().position(|&j| j == node).unwrap();
            let bind = flip * mats.get(k).copied().unwrap_or(Mat4::IDENTITY).inverse() * flip;
            let head = bind.w_axis.truncate();
            let mut p = parent[node];
            while let Some(q) = p {
                if joints.contains(&q) {
                    break;
                }
                p = parent[q];
            }
            let mut nm = doc.nodes().nth(node).and_then(|n| n.name().map(|s| s.to_string())).unwrap_or_else(|| format!("Bone{}", bones.len()));
            nm = nm.rsplit_once(':').map(|(_, b)| b.to_string()).unwrap_or(nm);
            let mut unique = nm.clone();
            let mut d = 2;
            while names.contains(&unique) {
                unique = format!("{nm}{d}");
                d += 1;
            }
            names.push(unique.clone());
            bone_of.insert(node, bones.len());
            bone_node.push(node);
            ibm.push(mats.get(k).copied().unwrap_or(Mat4::IDENTITY));
            bones.push(Bone { name: unique, parent: p.and_then(|q| bone_of.get(&q).copied()), head, tail: head, pose: Vec3::ZERO, offset: Vec3::ZERO, reach: 0.0 });
        }
        slot_bone = joints.iter().map(|j| bone_of.get(j).copied().unwrap_or(0)).collect();
        for i in 0..bones.len() {
            let kids: Vec<Vec3> = (0..bones.len()).filter(|&c| bones[c].parent == Some(i)).map(|c| bones[c].head).collect();
            let head = bones[i].head;
            let tail = match kids.len() {
                1 => kids[0],
                n if n > 1 => {
                    let avg = kids.iter().copied().sum::<Vec3>() / n as f32;
                    if avg.distance(head) > 1e-4 { avg } else { kids[0] }
                }
                _ => match bones[i].parent {
                    Some(p) => {
                        let d = head - bones[p].head;
                        head + d.normalize_or(Vec3::Y) * (d.length() * 0.6).max(0.02)
                    }
                    None => head + Vec3::Y * 0.1,
                },
            };
            bones[i].tail = if tail.distance(head) < 1e-4 { head + Vec3::Y * 0.05 } else { tail };
        }
    }

    let mut points: Vec<Vec3> = Vec::new();
    let mut weights: Vec<Vec<(u16, f32)>> = Vec::new();
    let mut faces: Vec<Face> = Vec::new();
    let mut mats: HashMap<Option<usize>, (Option<String>, Option<Color>)> = HashMap::new();
    let mat_count = doc.materials().count();
    for &ni in &order {
        let Some(node) = doc.nodes().nth(ni) else { continue };
        let Some(mesh) = node.mesh() else { continue };
        let skinned = node.skin().is_some() && skin.as_ref().is_some_and(|s| node.skin().unwrap().index() == s.index());
        let attach = {
            let mut p = Some(ni);
            let mut found = None;
            while let Some(q) = p {
                if let Some(&b) = bone_of.get(&q) {
                    found = Some(b);
                    break;
                }
                p = parent[q];
            }
            found
        };
        let to_model = if skinned { flip } else { flip * rest_world[ni] };
        for prim in mesh.primitives() {
            if prim.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let reader = prim.reader(|b| Some(&buffers[b.index()]));
            let Some(pos) = reader.read_positions() else { continue };
            let base = points.len() as u32;
            let pos: Vec<Vec3> = pos.map(|p| to_model.transform_point3(Vec3::from(p))).collect();
            let n = pos.len();
            points.extend(pos);
            let uv: Option<Vec<Vec2>> = reader.read_tex_coords(0).map(|t| t.into_f32().map(|u| Vec2::new(u[0], u[1])).collect());
            if skin.is_some() {
                let js: Option<Vec<[u16; 4]>> = if skinned { reader.read_joints(0).map(|j| j.into_u16().collect()) } else { None };
                let ws: Option<Vec<[f32; 4]>> = if skinned { reader.read_weights(0).map(|w| w.into_f32().collect()) } else { None };
                for v in 0..n {
                    let mut list: Vec<(u16, f32)> = Vec::new();
                    if let (Some(js), Some(ws)) = (&js, &ws) {
                        for k in 0..4 {
                            let w = ws[v][k];
                            if w > 0.001 {
                                let b = slot_bone.get(js[v][k] as usize).copied().unwrap_or(0) as u16;
                                match list.iter_mut().find(|(x, _)| *x == b) {
                                    Some(e) => e.1 += w,
                                    None => list.push((b, w)),
                                }
                            }
                        }
                    }
                    if list.is_empty() {
                        list.push((attach.unwrap_or(0) as u16, 1.0));
                    }
                    let sum: f32 = list.iter().map(|x| x.1).sum();
                    list.iter_mut().for_each(|x| x.1 /= sum.max(1e-6));
                    weights.push(list);
                }
            }
            let mi = prim.material().index();
            let (tex, tint) = mats
                .entry(mi)
                .or_insert_with(|| {
                    let mat = prim.material();
                    let mname = mat.name().map(clean_name).unwrap_or_else(|| format!("mat{}", mi.unwrap_or(0)));
                    let folder = if mat_count <= 1 { name.to_string() } else { format!("{name}_{mname}") };
                    gltf_material(&mat, &images, &folder)
                })
                .clone();
            let idx: Vec<u32> = match reader.read_indices() {
                Some(i) => i.into_u32().collect(),
                None => (0..n as u32).collect(),
            };
            for tri in idx.chunks_exact(3) {
                let mut f = Face::new(vec![base + tri[0], base + tri[1], base + tri[2]]);
                if let (Some(t), Some(uv)) = (&tex, &uv) {
                    f.texture = Some(t.clone());
                    f.uv = Some(vec![uv[tri[0] as usize], uv[tri[1] as usize], uv[tri[2] as usize]]);
                }
                f.color = tint;
                f.opacity = gltf_opacity(&prim.material());
                faces.push(f);
            }
        }
    }

    let mut clips = Vec::new();
    if !bones.is_empty() {
        for anim in doc.animations() {
            let mut samplers: Vec<Sampler> = Vec::new();
            for ch in anim.channels() {
                let node = ch.target().node().index();
                let r = ch.reader(|b| Some(&buffers[b.index()]));
                let Some(times) = r.read_inputs().map(|i| i.collect::<Vec<f32>>()) else { continue };
                let interp = ch.sampler().interpolation();
                let (path, vals): (u8, Vec<[f32; 4]>) = match r.read_outputs() {
                    Some(gltf::animation::util::ReadOutputs::Translations(t)) => (0, t.map(|v| [v[0], v[1], v[2], 0.0]).collect()),
                    Some(gltf::animation::util::ReadOutputs::Rotations(q)) => (1, q.into_f32().collect()),
                    Some(gltf::animation::util::ReadOutputs::Scales(s)) => (2, s.map(|v| [v[0], v[1], v[2], 0.0]).collect()),
                    _ => continue,
                };
                let vals = if interp == gltf::animation::Interpolation::CubicSpline { vals.chunks(3).filter_map(|c| c.get(1).copied()).collect() } else { vals };
                if vals.len() != times.len() {
                    continue;
                }
                samplers.push(Sampler { node, path, times, vals, step: interp == gltf::animation::Interpolation::Step });
            }
            let length = samplers.iter().filter_map(|s| s.times.last().copied()).fold(0.0f32, f32::max);
            if samplers.is_empty() || length <= 0.0 {
                continue;
            }
            let frames = ((length * 30.0).ceil() as usize).max(1);
            let mut rot_keys: Vec<Vec<Key>> = vec![Vec::new(); bones.len()];
            let mut off_keys: Vec<Vec<Key>> = vec![Vec::new(); bones.len()];
            for f in 0..=frames {
                let t = (f as f32 / 30.0).min(length);
                let mut trs = rest.clone();
                for s in &samplers {
                    let v = s.at(t);
                    match s.path {
                        0 => trs[s.node].0 = Vec3::new(v[0], v[1], v[2]),
                        1 => trs[s.node].1 = Quat::from_array(v).normalize(),
                        _ => trs[s.node].2 = Vec3::new(v[0], v[1], v[2]),
                    }
                }
                let locals: Vec<Mat4> = trs.iter().map(|(t, r, s)| local_matrix(*t, *r, *s)).collect();
                let w = worlds(&locals);
                let m: Vec<Mat4> = (0..bones.len()).map(|b| flip * w[bone_node[b]] * ibm[b] * flip).collect();
                for b in 0..bones.len() {
                    let d = match bones[b].parent {
                        Some(p) => m[p].inverse() * m[b],
                        None => m[b],
                    };
                    let (_, r, tr) = d.to_scale_rotation_translation();
                    let h = bones[b].head;
                    let off = tr - h + r * h;
                    let (y, x, z) = r.to_euler(EulerRot::YXZ);
                    let mut e = Vec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees());
                    if let Some(prev) = rot_keys[b].last() {
                        e = Vec3::new(unwrap_deg(prev.v.x, e.x), unwrap_deg(prev.v.y, e.y), unwrap_deg(prev.v.z, e.z));
                    }
                    rot_keys[b].push(Key { t, v: e, ease: None });
                    off_keys[b].push(Key { t, v: off, ease: None });
                }
            }
            let mut tracks = Vec::new();
            for b in 0..bones.len() {
                if rot_keys[b].iter().any(|k| k.v.abs().max_element() > 0.05) {
                    tracks.push(Track { channel: Channel::Bone(bones[b].name.clone()), keys: std::mem::take(&mut rot_keys[b]) });
                }
                if off_keys[b].iter().any(|k| k.v.abs().max_element() > 1e-4) {
                    tracks.push(Track { channel: Channel::BoneOffset(bones[b].name.clone()), keys: std::mem::take(&mut off_keys[b]) });
                }
            }
            let cname = anim.name().map(|s| s.rsplit_once('|').map(|(_, b)| b.to_string()).unwrap_or(s.to_string())).unwrap_or_else(|| format!("Clip {}", clips.len() + 1));
            clips.push(Clip { name: cname, length, looping: true, interp: Interp::Linear, tracks });
        }
    }
    if !clips.is_empty() {
        notes.push(format!("{}: {} bones, animations: {}", file_name(src), bones.len(), clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")));
    } else if !bones.is_empty() {
        notes.push(format!("{}: {} bones, no animations", file_name(src), bones.len()));
    }
    let rig = (!bones.is_empty()).then(|| Rig { bones, skin: weights, ..Default::default() });
    Ok(Model { points, faces, smooth: 40.0, rig, clips })
}

fn bounds(p: &[Vec3]) -> (Vec3, Vec3) {
    if p.is_empty() {
        return (Vec3::ZERO, Vec3::ZERO);
    }
    (p.iter().copied().fold(Vec3::splat(f32::INFINITY), Vec3::min), p.iter().copied().fold(Vec3::splat(f32::NEG_INFINITY), Vec3::max))
}

pub(crate) fn clean_name(s: &str) -> String {
    let out: String = s.trim().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    let out = out.trim_matches('_').to_string();
    if out.is_empty() { "model".into() } else { out }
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
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
    let ext = src.extension().map(|e| e.to_string_lossy().to_string());
    let dst = free_path(dir, &stem, ext.as_deref());
    std::fs::copy(src, &dst).map_err(|e| e.to_string())?;
    Ok(dst)
}
