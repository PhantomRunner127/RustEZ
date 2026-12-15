
use std::path::{Path, PathBuf};

use three_d as td;

pub const TEXTURE_DIR: &str = crate::paths::TEXTURE_DIR;

const MAX_SIZE: u32 = 2048;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct TextureSet {
    pub color: Option<PathBuf>,
    pub normal: Option<PathBuf>,
    pub normal_directx: bool,
    pub roughness: Option<PathBuf>,
    pub metallic: Option<PathBuf>,
    pub occlusion: Option<PathBuf>,
    pub packed: Option<PathBuf>,
    pub emissive: Option<PathBuf>,
}

pub struct LoadedTexture {
    pub color: Option<td::CpuTexture>,
    pub normal: Option<td::CpuTexture>,
    pub orm: Option<td::CpuTexture>,
    pub has_occlusion: bool,
    pub has_roughness: bool,
    pub has_metallic: bool,
    pub emissive: Option<td::CpuTexture>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Map {
    Color,
    Normal,
    NormalDx,
    Roughness,
    Metallic,
    Occlusion,
    Packed,
    Emissive,
    Ignored,
}

pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg"))
}

pub fn is_extra_map(path: &Path) -> bool {
    classify(path).is_some_and(|m| m != Map::Color && m != Map::Ignored)
}

fn classify(path: &Path) -> Option<Map> {
    let stem = path.file_stem()?.to_str()?.to_ascii_lowercase();
    let mut directx = false;
    for t in stem.split(['_', '-', ' ', '.']).rev() {
        let map = match t {
            "dx" => {
                directx = true;
                continue;
            }
            "normaldx" => Map::NormalDx,
            "normal" | "normalgl" | "normals" | "nrm" | "nor" | "norm" => {
                if directx {
                    Map::NormalDx
                } else {
                    Map::Normal
                }
            }
            "arm" | "orm" => Map::Packed,
            "ao" => Map::Occlusion,
            "col" | "diff" | "base" => Map::Color,
            _ if ["height", "disp", "bump", "opacity", "mask", "alpha"].iter().any(|k| t.starts_with(k)) => Map::Ignored,
            _ if t.starts_with("rough") => Map::Roughness,
            _ if t.starts_with("metal") => Map::Metallic,
            _ if t.contains("occlusion") => Map::Occlusion,
            _ if t.starts_with("emiss") || t.starts_with("emission") => Map::Emissive,
            _ if ["color", "colour", "albedo", "diffuse"].iter().any(|k| t.contains(k)) => Map::Color,
            _ => continue,
        };
        return Some(map);
    }
    None
}

pub fn find_maps(path: &str) -> Result<TextureSet, String> {
    let fixed = crate::paths::normalize(path);
    let path = fixed.as_str();
    let p = Path::new(path);
    if crate::pack::is_file(p) {
        if !is_image(p) {
            return Err(format!("{path} is not a PNG or JPEG image"));
        }
        return Ok(TextureSet { color: Some(p.to_path_buf()), ..Default::default() });
    }
    if !crate::pack::is_dir(p) {
        return Err(format!("texture not found: {path}"));
    }
    let mut files: Vec<PathBuf> = crate::pack::list(p).into_iter().filter(|f| is_image(f)).collect();
    files.sort();
    let image_count = files.len();
    let mut set = TextureSet::default();
    let mut unknown = Vec::new();
    for f in files {
        let slot = match classify(&f) {
            Some(Map::Color) => &mut set.color,
            Some(Map::Normal) => {
                set.normal_directx = false;
                &mut set.normal
            }
            Some(Map::NormalDx) => {
                if set.normal.is_some() {
                    continue;
                }
                set.normal_directx = true;
                &mut set.normal
            }
            Some(Map::Roughness) => &mut set.roughness,
            Some(Map::Metallic) => &mut set.metallic,
            Some(Map::Occlusion) => &mut set.occlusion,
            Some(Map::Packed) => &mut set.packed,
            Some(Map::Emissive) => &mut set.emissive,
            Some(Map::Ignored) => continue,
            None => {
                unknown.push(f);
                continue;
            }
        };
        if slot.is_none() || matches!(classify(&f), Some(Map::Normal)) {
            *slot = Some(f);
        }
    }
    if set.color.is_none() && image_count == 1 {
        let only = [&set.normal, &set.roughness, &set.metallic, &set.occlusion, &set.packed, &set.emissive]
            .into_iter()
            .flatten()
            .next()
            .cloned()
            .or_else(|| unknown.pop());
        set = TextureSet { color: only, ..Default::default() };
    }
    if set == TextureSet::default() {
        return Err(format!("no texture maps found in {path}"));
    }
    Ok(set)
}

fn open(path: &Path) -> Result<image::DynamicImage, String> {
    let bytes = crate::pack::read(path).map_err(|e| format!("can't load {}: {e}", path.display()))?;
    let img = image::load_from_memory(&bytes).map_err(|e| format!("can't load {}: {e}", path.display()))?;
    Ok(if img.width() > MAX_SIZE || img.height() > MAX_SIZE {
        img.resize(MAX_SIZE, MAX_SIZE, image::imageops::FilterType::Triangle)
    } else {
        img
    })
}

fn cpu_texture(name: &Path, width: u32, height: u32, data: td::TextureData) -> td::CpuTexture {
    td::CpuTexture { name: name.display().to_string(), data, width, height, ..Default::default() }
}

fn color_texture(path: &Path) -> Result<td::CpuTexture, String> {
    let img = open(path)?.to_rgba8();
    let (w, h) = img.dimensions();
    let mut data = td::TextureData::RgbaU8(img.pixels().map(|p| p.0).collect());
    data.to_linear_srgb();
    Ok(cpu_texture(path, w, h, data))
}

pub fn load(set: &TextureSet) -> Result<LoadedTexture, String> {
    let color = set.color.as_deref().map(color_texture).transpose()?;
    let emissive = set.emissive.as_deref().map(color_texture).transpose()?;

    let normal = match &set.normal {
        Some(path) => {
            let img = open(path)?.to_rgb8();
            let (w, h) = img.dimensions();
            let flip = set.normal_directx;
            let px = img.pixels().map(|p| [p.0[0], if flip { 255 - p.0[1] } else { p.0[1] }, p.0[2]]).collect();
            Some(cpu_texture(path, w, h, td::TextureData::RgbU8(px)))
        }
        None => None,
    };

    let (mut has_occlusion, mut has_roughness, mut has_metallic) = (false, false, false);
    let orm = if let Some(path) = &set.packed {
        let img = open(path)?.to_rgb8();
        let (w, h) = img.dimensions();
        (has_occlusion, has_roughness, has_metallic) = (true, true, true);
        Some(cpu_texture(path, w, h, td::TextureData::RgbU8(img.pixels().map(|p| p.0).collect())))
    } else {
        let maps = [&set.occlusion, &set.roughness, &set.metallic];
        let gray: Vec<Option<image::GrayImage>> =
            maps.iter().map(|m| m.as_deref().map(|p| open(p).map(|i| i.to_luma8())).transpose()).collect::<Result<_, _>>()?;
        match gray.iter().flatten().next().map(|g| g.dimensions()) {
            Some((w, h)) => {
                let gray: Vec<Option<image::GrayImage>> = gray
                    .into_iter()
                    .map(|g| {
                        g.map(|g| {
                            if g.dimensions() == (w, h) {
                                g
                            } else {
                                image::imageops::resize(&g, w, h, image::imageops::FilterType::Triangle)
                            }
                        })
                    })
                    .collect();
                has_occlusion = gray[0].is_some();
                has_roughness = gray[1].is_some();
                has_metallic = gray[2].is_some();
                let at = |c: usize, i: usize| gray[c].as_ref().map_or(255, |g| g.as_raw()[i]);
                let px = (0..(w * h) as usize).map(|i| [at(0, i), at(1, i), at(2, i)]).collect();
                let name = set.roughness.as_ref().or(set.metallic.as_ref()).or(set.occlusion.as_ref()).unwrap();
                Some(cpu_texture(name, w, h, td::TextureData::RgbU8(px)))
            }
            None => None,
        }
    };

    Ok(LoadedTexture { color, normal, orm, has_occlusion, has_roughness, has_metallic, emissive })
}

pub fn available() -> Vec<String> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(TEXTURE_DIR) else { return out };
    for e in entries.flatten() {
        let p = e.path();
        let name = format!("{TEXTURE_DIR}/{}", e.file_name().to_string_lossy());
        if p.is_dir() {
            let has_images = std::fs::read_dir(&p).is_ok_and(|d| d.flatten().any(|f| is_image(&f.path())));
            if has_images {
                out.push(name);
            }
        } else if is_image(&p) {
            out.push(name);
        }
    }
    out.sort();
    out
}

pub fn display_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(name: &str) -> Option<Map> {
        classify(Path::new(name))
    }

    #[test]
    fn recognizes_common_names() {
        assert_eq!(map("Bricks076C_1K-PNG_Color.png"), Some(Map::Color));
        assert_eq!(map("Bricks076C_1K-PNG_NormalGL.png"), Some(Map::Normal));
        assert_eq!(map("Bricks076C_1K-PNG_NormalDX.png"), Some(Map::NormalDx));
        assert_eq!(map("Bricks076C_1K-PNG_Roughness.png"), Some(Map::Roughness));
        assert_eq!(map("Metal_Metalness.jpg"), Some(Map::Metallic));
        assert_eq!(map("Bricks_AmbientOcclusion.png"), Some(Map::Occlusion));
        assert_eq!(map("Bricks_Displacement.png"), Some(Map::Ignored));
        assert_eq!(map("metal_plate_Color.png"), Some(Map::Color));
        assert_eq!(map("metal_plate_Metalness.png"), Some(Map::Metallic));
        assert_eq!(map("rough_stone_NormalGL.png"), Some(Map::Normal));
        assert_eq!(map("brick_wall_nor_gl_1k.png"), Some(Map::Normal));
        assert_eq!(map("Bricks_1K_NormalDX.png"), Some(Map::NormalDx));
        assert_eq!(map("brick_wall_diff_1k.jpg"), Some(Map::Color));
        assert_eq!(map("brick_wall_nor_gl_1k.png"), Some(Map::Normal));
        assert_eq!(map("brick_wall_nor_dx_1k.png"), Some(Map::NormalDx));
        assert_eq!(map("brick_wall_arm_1k.jpg"), Some(Map::Packed));
        assert_eq!(map("brick_wall_ao_1k.jpg"), Some(Map::Occlusion));
        assert_eq!(map("wood_BaseColor.png"), Some(Map::Color));
        assert_eq!(map("lamp_emissive.png"), Some(Map::Emissive));
    }
}

pub fn map_role(path: &Path) -> Option<&'static str> {
    if !is_image(path) {
        return None;
    }
    Some(match classify(path)? {
        Map::Color => "Color",
        Map::Normal => "Normal",
        Map::NormalDx => "NormalDX",
        Map::Roughness => "Roughness",
        Map::Metallic => "Metallic",
        Map::Occlusion => "AO",
        Map::Packed => "ORM",
        Map::Emissive => "Emissive",
        Map::Ignored => return None,
    })
}
