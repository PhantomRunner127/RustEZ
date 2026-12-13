use rustez::actor::MeshComponent;
use rustez::texture;

#[test]
fn sample_textures_are_found_and_load() {
    let found = texture::available();
    for name in ["bricks", "wood_crate", "metal_plate", "floor_tiles", "grass"] {
        let path = format!("{}/{name}", texture::TEXTURE_DIR);
        assert!(found.contains(&path), "{path} missing from {found:?}");
        let set = texture::find_maps(&path).unwrap();
        assert!(set.color.is_some() && set.normal.is_some() && set.roughness.is_some(), "{name}: {set:?}");
        assert!(!set.normal_directx);
        let loaded = texture::load(&set).unwrap();
        assert!(loaded.color.is_some() && loaded.normal.is_some() && loaded.has_roughness);
        assert_eq!(loaded.has_metallic, name == "metal_plate");
    }
}

#[test]
fn a_single_image_is_a_color_map() {
    let set = texture::find_maps("Textures/bricks/bricks_Color.png").unwrap();
    assert!(set.color.is_some() && set.normal.is_none());
}

#[test]
fn missing_texture_is_an_error_not_a_crash() {
    assert!(texture::find_maps("Textures/does_not_exist").is_err());
}

#[test]
fn old_levels_without_texture_fields_still_load() {
    let m: MeshComponent = ron::from_str("(shape: Cube, color: (r: 1.0, g: 0.0, b: 0.0), metallic: 0.0, roughness: 0.5, glow: 0.0)").unwrap();
    assert_eq!(m.texture, None);
    assert_eq!(m.texture_size, 1.0);
    let back: MeshComponent = ron::from_str(&ron::to_string(&MeshComponent { texture: Some("Textures/grass".into()), ..m.clone() }).unwrap()).unwrap();
    assert_eq!(back.texture.as_deref(), Some("Textures/grass"));
}

#[test]
fn old_texture_paths_still_load() {
    use rustez::actor::Actor;
    use rustez::world::Level;
    let mut level = Level::default();
    level.actors.push(Actor::cube("Old").texture("assets/textures/bricks", 1.0));
    let text = ron::to_string(&level).unwrap().replace("Textures/bricks", "assets/textures/bricks");
    assert!(text.contains("assets/textures/bricks"));
    let path = std::env::temp_dir().join("rustez_old_paths.ron");
    std::fs::write(&path, text).unwrap();
    let loaded = Level::load(&path).unwrap();
    let tex = loaded.actors[0].mesh.as_ref().unwrap().texture.clone().unwrap();
    assert_eq!(tex, "Textures/bricks");
    assert!(texture::find_maps(&tex).is_ok());
    assert!(texture::find_maps("assets/textures/bricks").is_ok());
}
