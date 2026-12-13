use rustez::export::{GameSettings, export_game};
use rustez::behavior::Behavior;
use rustez::world::World;

#[test]
fn exports_a_game_folder() {
    let mut w = World::new();
    rustez::app::demo_level(&mut w);
    let out = std::env::temp_dir().join("rustez_export_test");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let level2 = out.join("rustez_level2.ron");
    let mut w2 = World::new();
    rustez::app::demo_level(&mut w2);
    w2.to_level().save(&level2).unwrap();
    let goal = w.actors.iter_mut().find(|a| a.behaviors.iter().any(|b| matches!(b, Behavior::Goal { .. }))).unwrap();
    for b in &mut goal.behaviors {
        if let Behavior::Goal { next_level, .. } = b {
            *next_level = level2.to_string_lossy().to_string();
        }
    }
    let level = w.to_level();
    let icon = out.with_extension("png");
    image::RgbaImage::from_pixel(64, 40, image::Rgba([20, 160, 255, 255])).save(&icon).unwrap();
    let settings = GameSettings {
        title: "Test: Game".into(),
        icon: Some(icon.to_string_lossy().to_string()),
        output_dir: out.to_string_lossy().to_string(),
        start_level: "Levels/coin_run.ron".into(),
        pack_files: false,
        ..Default::default()
    };
    let registry = rustez::script::Registry::default();
    let r = export_game(&settings, &level, &registry).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let dir = out.join("Test Game");
    assert_eq!(r.folder, dir);
    assert!(dir.join(format!("Test Game{}", std::env::consts::EXE_SUFFIX)).is_file());
    assert!(dir.join("icon.png").is_file());
    let game = GameSettings::load(dir.join("game.ron")).unwrap();
    assert_eq!(game.start_level, "Levels/coin_run.ron");
    assert_eq!(game.icon.as_deref(), Some("icon.png"));
    assert!(game.output_dir.is_empty());
    let saved = rustez::world::Level::load(dir.join("Levels/coin_run.ron")).unwrap();
    assert_eq!(saved.actors.len(), level.actors.len());
    assert_eq!(r.levels, vec!["Levels/coin_run.ron".to_string(), "Levels/rustez_level2.ron".to_string()]);
    assert!(dir.join("Levels/rustez_level2.ron").is_file());
    let scripts = rustez::rhai_script::names();
    for s in &scripts {
        assert!(dir.join(rustez::rhai_script::file(s)).is_file(), "{s}");
    }
    let next: Vec<String> = saved.actors.iter().flat_map(|a| a.behaviors.iter()).filter_map(|b| match b {
        Behavior::Goal { next_level, .. } => Some(next_level.clone()),
        _ => None,
    }).collect();
    assert_eq!(next, vec!["Levels/rustez_level2.ron".to_string()]);
    assert!(dir.join("Textures/floor_tiles").is_dir());
    assert!(dir.join("Textures/wood_crate").is_dir());
    assert!(!dir.join("Textures/grass").exists());
    assert!(r.textures >= 6);

    let packed = GameSettings { pack_files: true, ..settings.clone() };
    let r = export_game(&packed, &level, &registry).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert!(!dir.join("Levels").exists() && !dir.join("Textures").exists());
    let levels = rustez::pack::Pack::open(&dir.join("Data/levels.pak")).unwrap();
    let textures = rustez::pack::Pack::open(&dir.join("Data/textures.pak")).unwrap();
    assert_eq!(levels.names().count(), 2);
    assert_eq!(textures.names().count(), r.textures);
    let text = String::from_utf8(levels.read_file("Levels/coin_run.ron").unwrap()).unwrap();
    assert!(text.contains("rustez_level2.ron"));
    assert!(textures.names().any(|n| n.starts_with("Textures/floor_tiles/")));
    let raw = std::fs::read(dir.join("Data/levels.pak")).unwrap();
    assert!(!raw.windows(8).any(|w| w == b"Textures"), "levels are encrypted");
    if !scripts.is_empty() {
        let packed_scripts = rustez::pack::Pack::open(&dir.join("Data/scripts.pak")).unwrap();
        assert_eq!(packed_scripts.names().count(), scripts.len());
    }

    export_game(&settings, &level, &registry).unwrap();
    std::fs::remove_file(dir.join("game.ron")).unwrap();
    assert!(export_game(&settings, &level, &registry).is_err());
    let _ = std::fs::remove_dir_all(&out);
    let _ = std::fs::remove_file(&icon);
}
