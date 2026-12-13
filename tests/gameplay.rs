
use std::rc::Rc;

use rustez::game::Game;
use rustez::prelude::*;
use rustez::prefabs;

fn floor() -> Actor {
    Actor::cube("Floor").at(0.0, -0.5, 0.0).scaled(40.0, 1.0, 40.0)
}

fn run(world: &mut World, registry: Registry, seconds: f32) -> Game {
    let mut game = Game::start(world, Rc::new(registry));
    let input = Input::default();
    let steps = (seconds * 60.0) as usize;
    for _ in 0..steps {
        game.tick(world, &input, 1.0 / 60.0);
    }
    game
}

#[test]
fn ball_falls_and_rests_on_floor() {
    let mut w = World::new();
    w.spawn(floor());
    let ball = w.spawn(Actor::sphere("Ball").at(0.0, 5.0, 0.0).with_physics());
    run(&mut w, Registry::default(), 3.0);
    let a = w.get(ball).unwrap();
    assert!((a.transform.position.y - 0.5).abs() < 0.05, "ball at {:?}", a.transform.position);
    assert!(a.rt.grounded);
}

#[test]
fn bouncy_ball_bounces() {
    let mut w = World::new();
    w.spawn(floor());
    let ball = w.spawn(Actor::sphere("Ball").at(0.0, 5.0, 0.0).with_physics().bouncy(0.8));
    let mut game = Game::start(&mut w, Rc::new(Registry::default()));
    let input = Input::default();
    let mut went_up = false;
    for _ in 0..120 {
        game.tick(&mut w, &input, 1.0 / 60.0);
        if w.get(ball).unwrap().physics.as_ref().unwrap().velocity.y > 2.0 {
            went_up = true;
        }
    }
    assert!(went_up, "ball never bounced");
}

#[test]
fn player_collects_coin() {
    let mut w = World::new();
    w.spawn(floor());
    w.spawn(prefabs::player().at(0.0, 0.9, 0.0));
    let coin = w.spawn(prefabs::coin().at(0.0, 1.0, 0.0));
    run(&mut w, Registry::default(), 0.2);
    assert_eq!(w.score, 1);
    assert!(w.get(coin).is_none(), "coin should be destroyed");
}

#[test]
fn hazard_respawns_player() {
    let mut w = World::new();
    w.spawn(floor());
    let player = w.spawn(prefabs::player().at(0.0, 0.9, 0.0));
    w.spawn(prefabs::lava().at(10.0, 0.1, 0.0));
    let mut game = Game::start(&mut w, Rc::new(Registry::default()));
    let input = Input::default();
    game.tick(&mut w, &input, 1.0 / 60.0);
    w.get_mut(player).unwrap().transform.position = Vec3::new(10.0, 1.1, 0.0);
    for _ in 0..10 {
        game.tick(&mut w, &input, 1.0 / 60.0);
    }
    let p = w.get(player).unwrap().transform.position;
    assert!(p.x.abs() < 0.1, "player should be back at start, is at {p:?}");
    assert_eq!(w.var("deaths"), 1.0);
}

#[test]
fn moving_platform_carries_player() {
    let mut w = World::new();
    let platform = prefabs::moving_platform().at(0.0, 0.0, 0.0);
    w.spawn(platform);
    let player = w.spawn(prefabs::player().at(0.0, 1.1, 0.0));
    run(&mut w, Registry::default(), 1.5);
    let p = w.get(player).unwrap().transform.position;
    assert!(p.z > 1.0, "player should have moved with the platform, is at {p:?}");
    assert!(p.y > 0.5, "player fell off: {p:?}");
}

#[test]
fn goal_shows_banner() {
    let mut w = World::new();
    w.spawn(prefabs::goal().at(0.0, 0.15, 0.0));
    w.spawn(prefabs::player().at(0.0, 1.5, 0.0));
    run(&mut w, Registry::default(), 1.0);
    assert_eq!(w.banner.as_deref(), Some("You Win!"));
}

#[test]
fn kill_z_destroys_fallen_actors() {
    let mut w = World::new();
    let rock = w.spawn(Actor::cube("Rock").with_physics());
    w.settings.kill_z = -5.0;
    run(&mut w, Registry::default(), 2.0);
    assert!(w.get(rock).is_none());
}

#[derive(Default)]
struct Counter {
    ticks: u32,
}

impl Script for Counter {
    fn begin_play(&mut self, ctx: &mut Ctx) {
        ctx.print("hello");
    }
    fn tick(&mut self, ctx: &mut Ctx) {
        self.ticks += 1;
        let speed = ctx.var("speed", 1.0);
        ctx.translate(Vec3::X * speed * ctx.dt);
        if self.ticks == 10 {
            let p = ctx.position();
            ctx.spawn_prefab("Ball", p + Vec3::Y * 3.0);
            ctx.hud("Ticks", self.ticks);
        }
    }
}

#[test]
fn scripts_run_and_spawn() {
    let mut w = World::new();
    let id = w.spawn(Actor::cube("Mover").script("Counter").var("speed", 2.0));
    let mut reg = Registry::default();
    reg.add_script("Counter", || Box::new(Counter::default()));
    run(&mut w, reg, 1.0);
    let x = w.get(id).unwrap().transform.position.x;
    assert!((x - 2.0).abs() < 0.05, "moved {x}");
    assert!(w.find("Ball").is_some());
    assert_eq!(w.hud.get("Ticks").map(|s| s.as_str()), Some("10"));
    assert!(w.log.iter().any(|l| l == "hello"));
}

#[test]
fn unknown_script_is_reported() {
    let mut w = World::new();
    w.spawn(Actor::cube("X").script("Nope"));
    run(&mut w, Registry::default(), 0.1);
    assert!(w.log.iter().any(|l| l.contains("Unknown script 'Nope'")));
}

#[test]
fn spawner_spawns_up_to_max() {
    let mut w = World::new();
    w.spawn(floor());
    w.spawn(Actor::new("Spawner").behavior(Behavior::Spawner { prefab: "Ball".into(), interval: 0.1, max: 3 }));
    run(&mut w, Registry::default(), 1.0);
    assert_eq!(w.actors.iter().filter(|a| a.name == "Ball").count(), 3);
}

#[test]
fn level_round_trips_through_ron() {
    let mut w = World::new();
    rustez::app::demo_level(&mut w);
    let path = std::env::temp_dir().join("rustez_roundtrip_test.ron");
    w.to_level().save(&path).unwrap();
    let back = World::from_level(Level::load(&path).unwrap());
    assert_eq!(back.actors.len(), w.actors.len());
    for (a, b) in w.actors.iter().zip(&back.actors) {
        assert_eq!(a.name, b.name);
        assert_eq!(a.transform, b.transform);
        assert_eq!(a.behaviors, b.behaviors);
    }
    let _ = std::fs::remove_file(path);
}

#[test]
fn demo_level_is_playable_for_a_while() {
    let mut w = World::new();
    rustez::app::demo_level(&mut w);
    run(&mut w, Registry::default(), 10.0);
    let player = w.player().expect("player exists");
    assert!(w.get(player).unwrap().transform.position.y > 0.0);
}

#[test]
fn every_demo_runs() {
    for demo in rustez::demos::list() {
        let mut w = demo.world();
        assert!(w.player().is_some(), "{} has no player", demo.name);
        run(&mut w, Registry::default(), 8.0);
        let p = w.get(w.player().unwrap()).unwrap().transform.position;
        assert!(p.y > 0.0 && p.is_finite(), "{}: player ended at {p:?}", demo.name);
    }
}

#[test]
fn templates_stay_inactive_and_spawned_copies_are_live() {
    let mut w = World::new();
    w.spawn(floor());
    let template = w.spawn(Actor::sphere("Blue Ball").at(0.0, 10.0, 0.0).with_physics().tag("Template"));
    w.spawn(Actor::new("Spawner").at(5.0, 3.0, 0.0).behavior(Behavior::Spawner {
        prefab: "Blue Ball".into(),
        interval: 0.5,
        max: 2,
    }));
    run(&mut w, Registry::default(), 3.0);
    assert_eq!(w.get(template).unwrap().transform.position.y, 10.0, "template must not fall");
    let copies: Vec<_> = w.actors.iter().filter(|a| a.name == "Blue Ball" && a.id != template).collect();
    assert_eq!(copies.len(), 2);
    for c in copies {
        assert!(!c.is_template());
        assert!(c.transform.position.y < 1.6 && c.rt.age > 0.0, "copy should be live and resting (maybe stacked): {:?}", c.transform.position);
    }
}

#[test]
fn crate_pyramid_is_stable() {
    let mut w = World::new();
    rustez::demos::physics_playground(&mut w);
    let before: Vec<(ActorId, Vec3)> =
        w.actors.iter().filter(|a| a.name == "Crate").map(|a| (a.id, a.transform.position)).collect();
    run(&mut w, Registry::default(), 5.0);
    for (id, start) in before {
        let now = w.get(id).unwrap().transform.position;
        assert!(now.distance(start) < 0.3, "crate moved from {start:?} to {now:?}");
    }
}

#[test]
fn goal_moves_on_to_the_next_level() {
    let file = std::env::temp_dir().join("rustez_next_level_test.ron");
    let mut w2 = World::new();
    w2.name = "Level Two".into();
    w2.spawn(floor());
    w2.to_level().save(&file).unwrap();

    let mut world = World::new();
    world.name = "Level One".into();
    world.spawn(floor());
    let player = prefabs::builtin().into_iter().find(|(n, _, _)| *n == "Player").unwrap().2();
    world.spawn(player.at(0.0, 1.0, 0.0));
    let goal = prefabs::builtin().into_iter().find(|(n, _, _)| *n == "Goal").unwrap().2();
    let mut goal = goal.at(0.0, 1.0, 0.0);
    goal.behaviors = vec![Behavior::Goal { message: "Next!".into(), next_level: file.to_string_lossy().to_string() }];
    world.spawn(goal);

    let mut game = run(&mut world, Registry::default(), 0.5);
    world.score = 7;
    assert_eq!(world.banner.as_deref(), Some("Next!"));
    assert!(world.take_level_request().is_none(), "waits before switching");
    let input = Input::default();
    for _ in 0..150 {
        game.tick(&mut world, &input, 1.0 / 60.0);
    }
    let next = world.take_level_request().expect("asks for the next level");
    game.switch_level(&mut world, &next).unwrap();
    assert_eq!(world.name, "Level Two");
    assert_eq!(world.score, 7, "score carries over");
    assert!(world.banner.is_none());
    assert!(game.switch_level(&mut world, "no_such_level").is_err());
    let _ = std::fs::remove_file(&file);
}

#[test]
fn first_person_strafing_does_not_turn_the_view() {
    let mut world = World::new();
    world.spawn(floor());
    let mut player = prefabs::player().at(0.0, 1.0, 0.0);
    player.camera.as_mut().unwrap().head_bob.enabled = false;
    player.camera.as_mut().unwrap().mode = CameraMode::Attached;
    let id = world.spawn(player);
    let mut game = run(&mut world, Registry::default(), 0.5);
    let before = game.camera(&world);
    let mut input = Input::default();
    input.hold(Key::D);
    for _ in 0..60 {
        game.tick(&mut world, &input, 1.0 / 60.0);
    }
    let after = game.camera(&world);
    assert_eq!(after.yaw, before.yaw, "strafing right keeps looking the same way");
    let moved = world.get(id).unwrap().transform.position.x - 0.0;
    assert!(moved.abs() > 1.0, "the player still moves sideways");
    let p = world.get(id).unwrap().transform.position;
    let eye = after.position.y - p.y;
    assert!((eye - 0.72).abs() < 0.01, "eye is {eye} above the center");
}

fn first_person_run(hold: &[Key], ctrl: bool, seconds: f32) -> (f32, f32, f32) {
    let mut world = World::new();
    world.spawn(floor());
    let mut player = prefabs::player().at(0.0, 1.0, 0.0);
    player.camera.as_mut().unwrap().mode = CameraMode::Attached;
    let id = world.spawn(player);
    let mut game = run(&mut world, Registry::default(), 1.0);
    let mut input = Input::default();
    for k in hold {
        input.hold(*k);
    }
    input.ctrl = ctrl;
    let start = world.get(id).unwrap().transform.position;
    for _ in 0..30 {
        game.tick(&mut world, &input, 1.0 / 60.0);
    }
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for _ in 0..(seconds * 60.0) as usize {
        game.tick(&mut world, &input, 1.0 / 60.0);
        let eye = game.camera(&world).position.y - world.get(id).unwrap().transform.position.y;
        lo = lo.min(eye);
        hi = hi.max(eye);
    }
    let moved = (world.get(id).unwrap().transform.position - start).length();
    (lo, hi, moved)
}

#[test]
fn head_bob_walk_sprint_and_crouch() {
    let (still_lo, still_hi, _) = first_person_run(&[], false, 1.0);
    assert!(still_hi - still_lo < 0.002, "no bob standing still");

    let (walk_lo, walk_hi, walk_moved) = first_person_run(&[Key::W], false, 2.0);
    let walk_bob = walk_hi - walk_lo;
    assert!(walk_bob > 0.03 && walk_bob < 0.06, "walking bobs about 4.5 cm, got {walk_bob}");

    let mut sprint_keys = Input::default();
    sprint_keys.shift = true;
    let (s_lo, s_hi, s_moved) = {
        let mut world = World::new();
        world.spawn(floor());
        let mut player = prefabs::player().at(0.0, 1.0, 0.0);
        player.camera.as_mut().unwrap().mode = CameraMode::Attached;
        let id = world.spawn(player);
        let mut game = run(&mut world, Registry::default(), 1.0);
        sprint_keys.hold(Key::W);
        let start = world.get(id).unwrap().transform.position;
        for _ in 0..30 {
            game.tick(&mut world, &sprint_keys, 1.0 / 60.0);
        }
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for _ in 0..120 {
            game.tick(&mut world, &sprint_keys, 1.0 / 60.0);
            let eye = game.camera(&world).position.y - world.get(id).unwrap().transform.position.y;
            lo = lo.min(eye);
            hi = hi.max(eye);
        }
        (lo, hi, (world.get(id).unwrap().transform.position - start).length())
    };
    assert!(s_hi - s_lo > walk_bob * 1.4, "sprinting bobs more");
    assert!(s_moved > walk_moved * 1.4, "sprinting is faster");

    let (c_lo, c_hi, c_moved) = first_person_run(&[Key::W], true, 2.0);
    assert!(c_moved < walk_moved * 0.6, "crouching is slower");
    assert!(c_hi < walk_lo - 0.4, "crouching lowers the eyes, {c_hi} vs {walk_lo}");
    assert!(c_hi - c_lo < walk_bob, "crouching bobs less");
}

#[derive(Default)]
struct Watch;

impl Script for Watch {
    fn tick(&mut self, ctx: &mut Ctx) {
        let seen = ctx.is_looked_at();
        ctx.set_var("seen", if seen { 1.0 } else { 0.0 });
        if seen {
            ctx.prompt("Press E");
        }
    }
}

#[test]
fn scripts_know_when_the_player_looks_at_them() {
    let setup = |z: f32| {
        let mut world = World::new();
        world.spawn(floor());
        let player = prefabs::player().at(0.0, 1.0, 0.0);
        assert_eq!(player.camera.as_ref().unwrap().mode, CameraMode::Attached);
        world.spawn(player);
        world.spawn(Actor::cube("Box").at(0.0, 1.5, z).scaled(2.0, 2.0, 2.0).script("Watch"));
        world.spawn(Actor::cube("Side").at(4.0, 1.5, z).scaled(2.0, 2.0, 2.0).script("Watch"));
        let mut reg = Registry::default();
        reg.add_script("Watch", || Box::new(Watch));
        let game = run(&mut world, reg, 0.5);
        (world, game)
    };
    let (world, _game) = setup(-2.5);
    let seen = |w: &World, name: &str| w.actors.iter().find(|a| a.name == name).and_then(|a| a.vars.get("seen").copied());
    assert_eq!(seen(&world, "Box"), Some(1.0));
    assert_eq!(seen(&world, "Side"), Some(0.0));
    assert_eq!(world.prompt.as_deref(), Some("Press E"));
    let (world, _game) = setup(-8.0);
    assert_eq!(seen(&world, "Box"), Some(0.0));
    let (id, dist) = world.looked_at.expect("looking at the far box");
    assert_eq!(world.get(id).unwrap().name, "Box");
    assert!(dist > 5.0 && dist < 8.0, "{dist}");
}

#[test]
fn ui_hover_and_click_reach_scripts() {
    use rustez::ui_actor::UiComponent;
    use std::cell::RefCell;
    struct Log(Rc<RefCell<Vec<String>>>);
    impl Script for Log {
        fn on_hover_start(&mut self, _: &mut rustez::script::Ctx) {
            self.0.borrow_mut().push("start".into());
        }
        fn on_hover_end(&mut self, _: &mut rustez::script::Ctx) {
            self.0.borrow_mut().push("end".into());
        }
        fn on_click(&mut self, _: &mut rustez::script::Ctx, b: MouseButton) {
            self.0.borrow_mut().push(format!("click {b:?}"));
        }
    }
    let events = Rc::new(RefCell::new(Vec::new()));
    let mut registry = Registry::default();
    let e = events.clone();
    registry.add_script("Log", move || Box::new(Log(e.clone())));

    let mut w = World::new();
    let mut button = Actor::new("Button").with_ui(UiComponent::text("Begin"));
    button.scripts.push("Log".into());
    let button = w.spawn(button);
    let fog = w.spawn(Actor::new("Fog").with_ui(UiComponent::panel()));
    w.view_size = Vec2::new(1920.0, 1080.0);
    w.ui_hits = vec![(button, [100.0, 100.0, 300.0, 160.0]), (fog, [0.0, 0.0, 1920.0, 1080.0])];

    let mut game = Game::start(&mut w, Rc::new(registry));
    let mut input = Input::default();
    input.mouse_pos = Vec2::new(10.0, 10.0);
    game.tick(&mut w, &input, 1.0 / 60.0);
    assert!(events.borrow().is_empty());
    input.mouse_pos = Vec2::new(150.0, 120.0);
    game.tick(&mut w, &input, 1.0 / 60.0);
    assert_eq!(w.hovered, Some(button));
    input.click(MouseButton::Left);
    game.tick(&mut w, &input, 1.0 / 60.0);
    let mut input = Input::default();
    input.mouse_pos = Vec2::new(600.0, 600.0);
    game.tick(&mut w, &input, 1.0 / 60.0);
    assert_eq!(*events.borrow(), vec!["start", "click Left", "end"]);
    input.mouse_pos = Vec2::new(150.0, 120.0);
    input.captured = true;
    game.tick(&mut w, &input, 1.0 / 60.0);
    assert_eq!(w.hovered, None);
}
