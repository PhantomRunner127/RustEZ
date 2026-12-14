
use crate::ui_actor::UiComponent;
use crate::actor::*;
use crate::behavior::Behavior;
use crate::math::*;

type PrefabFn = fn() -> Actor;

pub fn builtin() -> Vec<(&'static str, &'static str, PrefabFn)> {
    vec![
        ("Cube", "Basic", || Actor::cube("Cube")),
        ("Sphere", "Basic", || Actor::sphere("Sphere")),
        ("Cylinder", "Basic", || Actor::cylinder("Cylinder")),
        ("Cone", "Basic", || Actor::cone("Cone")),
        ("Plane", "Basic", || Actor::plane("Plane").scaled(4.0, 1.0, 4.0)),
        ("Capsule", "Basic", || Actor::capsule("Capsule")),
        ("Empty", "Basic", || Actor::new("Empty")),
        ("Sun", "Lights", || Actor::sun("Sun")),
        ("Point Light", "Lights", || Actor::point_light("Point Light", Color::rgb(1.0, 0.85, 0.6), 3.0, 12.0)),
        ("Player", "Gameplay", player),
        ("Coin", "Gameplay", coin),
        ("Moving Platform", "Gameplay", moving_platform),
        ("Enemy", "Gameplay", enemy),
        ("Lava", "Gameplay", lava),
        ("Goal", "Gameplay", goal),
        ("Jump Pad", "Gameplay", jump_pad),
        ("Crate", "Gameplay", || Actor::cube("Crate").texture("Textures/wood_crate", 1.0).with_physics()),
        ("Ball", "Gameplay", || {
            Actor::sphere("Ball").scaled(0.6, 0.6, 0.6).color(Color::ORANGE).with_physics().bouncy(0.6)
        }),
        ("Ball Spawner", "Gameplay", ball_spawner),
        ("Trigger Volume", "Gameplay", || {
            Actor::cube("Trigger Volume").scaled(3.0, 3.0, 3.0).color(Color::PURPLE).trigger().hidden()
        }),
        ("Text", "UI", || Actor::new("Text").with_ui(UiComponent::text("Text"))),
        ("Image", "UI", || Actor::new("Image").with_ui(UiComponent::image())),
        ("Panel", "UI", || Actor::new("Panel").with_ui(UiComponent::panel())),
        ("Sound", "Audio", || Actor::new("Sound").with_audio(crate::audio::AudioComponent::default())),
        ("Button", "UI", || Actor::new("Button").with_ui(UiComponent::button("Button"))),
        ("Slider", "UI", || Actor::new("Slider").with_ui(UiComponent::slider("Volume"))),
        ("Checkbox", "UI", || Actor::new("Checkbox").with_ui(UiComponent::checkbox("Option"))),
        ("Terrain", "Basic", terrain),
        ("Reflection Probe", "Lights", || {
            let mut a = Actor::new("Reflection Probe").collision(Collision::None);
            a.probe = Some(ReflectionProbe::default());
            a
        }),
        ("Smoke", "Effects", || particles(crate::particles::ParticlePreset::Smoke)),
        ("Fire", "Effects", || particles(crate::particles::ParticlePreset::Fire)),
        ("Sparks", "Effects", || particles(crate::particles::ParticlePreset::Sparks)),
        ("Dust", "Effects", || particles(crate::particles::ParticlePreset::Dust)),
        ("Rain", "Effects", || particles(crate::particles::ParticlePreset::Rain)),
        ("Snow", "Effects", || particles(crate::particles::ParticlePreset::Snow)),
        ("Explosion", "Effects", || particles(crate::particles::ParticlePreset::Explosion)),
        ("Magic", "Effects", || particles(crate::particles::ParticlePreset::Magic)),
        ("Camera", "Gameplay", || {
            Actor::new("Camera").with_camera(CameraComponent { mode: CameraMode::Attached, ..Default::default() })
        }),
    ]
}

pub fn particles(p: crate::particles::ParticlePreset) -> Actor {
    let mut a = Actor::new(p.name()).collision(Collision::None);
    let mut c = p.make();
    if !c.looping {
        c.looping = true;
        c.rate = 0.0;
    }
    a.particles = Some(c);
    a
}

pub fn terrain() -> Actor {
    let mut a = Actor::plane("Terrain").scaled(60.0, 1.0, 60.0).color(Color::rgb(0.36, 0.52, 0.26));
    if let Some(m) = a.mesh.as_mut() {
        m.texture_size = 4.0;
        m.roughness = 0.95;
    }
    a.terrain = Some(Default::default());
    a
}

pub fn player() -> Actor {
    let mut a = Actor::capsule("Player")
        .scaled(0.8, 0.9, 0.8)
        .color(Color::rgb(0.25, 0.45, 0.95))
        .tag("Player")
        .with_physics()
        .with_camera(CameraComponent::default())
        .behavior(Behavior::player_movement(7.0, 9.0));
    a.physics.as_mut().unwrap().friction = 0.0;
    a
}

pub fn coin() -> Actor {
    Actor::cylinder("Coin")
        .scaled(0.7, 0.12, 0.7)
        .rotated(90.0, 0.0, 0.0)
        .color(Color::rgb(1.0, 0.72, 0.18))
        .metallic(0.4, 0.35)
        .glow(0.35)
        .trigger()
        .behavior(Behavior::Rotate { speed: Vec3::new(0.0, 150.0, 0.0) })
        .behavior(Behavior::Bob { height: 0.15, speed: 3.0 })
        .behavior(Behavior::Pickup { points: 1 })
}

pub fn moving_platform() -> Actor {
    Actor::cube("Moving Platform")
        .scaled(3.0, 0.4, 3.0)
        .color(Color::rgb(0.2, 0.65, 0.65))
        .behavior(Behavior::MoveBackAndForth { offset: Vec3::new(0.0, 0.0, 6.0), seconds: 3.0 })
}

pub fn enemy() -> Actor {
    Actor::sphere("Enemy")
        .color(Color::RED)
        .glow(0.1)
        .with_physics()
        .behavior(Behavior::FollowPlayer { speed: 3.0, range: 12.0, pathfind: true })
        .behavior(Behavior::Hazard)
}

pub fn lava() -> Actor {
    Actor::cube("Lava")
        .scaled(6.0, 0.2, 6.0)
        .color(Color::ORANGE)
        .glow(0.9)
        .behavior(Behavior::Hazard)
}

pub fn goal() -> Actor {
    Actor::cylinder("Goal")
        .scaled(2.0, 0.3, 2.0)
        .color(Color::GREEN)
        .glow(0.6)
        .behavior(Behavior::Goal { message: "You Win!".into(), next_level: String::new() })
}

pub fn jump_pad() -> Actor {
    Actor::cylinder("Jump Pad")
        .scaled(1.6, 0.2, 1.6)
        .color(Color::PINK)
        .glow(0.4)
        .behavior(Behavior::JumpPad { strength: 16.0 })
}

pub fn ball_spawner() -> Actor {
    Actor::cone("Ball Spawner")
        .scaled(0.6, 0.6, 0.6)
        .rotated(180.0, 0.0, 0.0)
        .color(Color::PURPLE)
        .collision(Collision::None)
        .hidden()
        .behavior(Behavior::Spawner { prefab: "Ball".into(), interval: 1.5, max: 20 })
}
