use std::rc::Rc;

use rustez::anim::{self, AnimationComponent, Channel, Clip, Interp, Key, sample_keys};
use rustez::game::Game;
use rustez::model::Model;
use rustez::prelude::*;
use rustez::rig::{Bone, Rig};

fn close(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1e-3
}

fn keys() -> Vec<Key> {
    vec![Key { t: 0.0, v: Vec3::ZERO, ease: None }, Key { t: 1.0, v: Vec3::new(10.0, 0.0, 0.0), ease: None }]
}

#[test]
fn linear_smooth_and_step_interpolation() {
    let k = keys();
    assert!(close(sample_keys(&k, 0.25, Interp::Linear, None).unwrap(), Vec3::new(2.5, 0.0, 0.0)));
    let s = sample_keys(&k, 0.25, Interp::Smooth, None).unwrap().x;
    assert!(s > 0.5 && s < 2.5, "smooth starts slow: {s}");
    assert!(close(sample_keys(&k, 0.5, Interp::Smooth, None).unwrap(), Vec3::new(5.0, 0.0, 0.0)));
    assert!(close(sample_keys(&k, 0.99, Interp::Step, None).unwrap(), Vec3::ZERO));
    assert!(close(sample_keys(&k, 2.0, Interp::Linear, None).unwrap(), Vec3::new(10.0, 0.0, 0.0)));
    assert!(close(sample_keys(&k, -1.0, Interp::Linear, None).unwrap(), Vec3::ZERO));
    assert!(sample_keys(&[], 0.5, Interp::Linear, None).is_none());
}

#[test]
fn looping_clip_wraps_back_to_the_first_key() {
    let mut c = Clip { name: "Spin".into(), length: 2.0, looping: true, interp: Interp::Linear, tracks: Vec::new() };
    c.set_key(&Channel::Position, 0.0, Vec3::ZERO);
    c.set_key(&Channel::Position, 1.0, Vec3::new(4.0, 0.0, 0.0));
    let at = |t: f32| c.sample(t)[0].1;
    assert!(close(at(1.5), Vec3::new(2.0, 0.0, 0.0)), "halfway back during the loop gap");
    assert!(close(at(2.5), Vec3::new(2.0, 0.0, 0.0)), "time wraps");
    c.looping = false;
    assert!(close(c.sample(5.0)[0].1, Vec3::new(4.0, 0.0, 0.0)));
}

#[test]
fn set_key_replaces_a_key_at_the_same_time_and_keeps_order() {
    let mut c = Clip::new("A");
    c.set_key(&Channel::Scale, 0.5, Vec3::ONE);
    c.set_key(&Channel::Scale, 0.1, Vec3::ZERO);
    c.set_key(&Channel::Scale, 0.5, Vec3::splat(2.0));
    let t = c.track(&Channel::Scale).unwrap();
    assert_eq!(t.keys.len(), 2);
    assert!(t.keys[0].t < t.keys[1].t);
    assert!(close(t.keys[1].v, Vec3::splat(2.0)));
}

fn arm() -> Model {
    let mut m = Model::cuboid(Vec3::new(0.1, 1.0, 0.1));
    let mut rig = Rig::default();
    rig.bones.push(Bone { name: "Lower".into(), parent: None, head: Vec3::new(0.0, -1.0, 0.0), tail: Vec3::ZERO, pose: Vec3::ZERO, offset: Vec3::ZERO, reach: 0.0 });
    rig.bones.push(Bone { name: "Upper".into(), parent: Some(0), head: Vec3::ZERO, tail: Vec3::new(0.0, 1.0, 0.0), pose: Vec3::ZERO, offset: Vec3::ZERO, reach: 0.0 });
    m.rig = Some(rig);
    m
}

#[test]
fn skin_weights_follow_the_nearest_bone() {
    let m = arm();
    let rig = m.rig.as_ref().unwrap();
    let w = rig.weights(&[Vec3::new(0.0, -0.9, 0.0), Vec3::new(0.0, 0.9, 0.0)]);
    let main = |ws: &Vec<(usize, f32)>| ws.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0;
    assert_eq!(main(&w[0]), 0);
    assert_eq!(main(&w[1]), 1);
    for ws in &w {
        assert!((ws.iter().map(|x| x.1).sum::<f32>() - 1.0).abs() < 1e-4);
    }
}

#[test]
fn bending_a_bone_moves_only_its_side_of_the_mesh() {
    let mut m = arm();
    assert!(m.posed().is_none(), "a rest pose needs no skinning");
    m.rig.as_mut().unwrap().bones[1].pose = Vec3::new(0.0, 0.0, 90.0);
    let posed = m.posed().unwrap();
    for (rest, now) in m.points.iter().zip(&posed.points) {
        if rest.y < -0.5 {
            assert!(close(*rest, *now), "bottom stays: {rest} -> {now}");
        } else {
            assert!(now.y < 0.2 && now.x.abs() > 0.7, "top swings sideways: {rest} -> {now}");
        }
    }
    let joints = m.rig.as_ref().unwrap().posed_joints();
    assert!(close(joints[1].0, Vec3::ZERO));
    assert!(close(joints[1].1, Vec3::new(-1.0, 0.0, 0.0)));
}

#[test]
fn parent_rotation_carries_child_bones() {
    let mut m = arm();
    m.rig.as_mut().unwrap().bones[0].pose = Vec3::new(0.0, 0.0, 90.0);
    let j = m.rig.as_ref().unwrap().posed_joints();
    assert!(close(j[1].1, Vec3::new(-2.0, -1.0, 0.0)), "{:?}", j[1]);
}

#[test]
fn removing_a_bone_reparents_its_children() {
    let mut rig = arm().rig.unwrap();
    let c = rig.add_bone(Some(1));
    assert_eq!(rig.bones[c].parent, Some(1));
    assert!(close(rig.bones[c].head, rig.bones[1].tail));
    rig.remove_bone(1);
    assert_eq!(rig.bones.len(), 2);
    assert_eq!(rig.bones[1].parent, Some(0));
}

fn animated_actor() -> Actor {
    let mut a = Actor::cube("Arm");
    a.mesh.as_mut().unwrap().model = Some(arm());
    let mut walk = Clip { name: "Walk".into(), length: 1.0, looping: true, interp: Interp::Linear, tracks: Vec::new() };
    walk.set_key(&Channel::Bone("Upper".into()), 0.0, Vec3::ZERO);
    walk.set_key(&Channel::Bone("Upper".into()), 0.5, Vec3::new(0.0, 0.0, 40.0));
    walk.set_key(&Channel::Color, 0.0, Vec3::new(1.0, 0.0, 0.0));
    let mut hop = Clip { name: "Hop".into(), length: 0.5, looping: false, interp: Interp::Smooth, tracks: Vec::new() };
    hop.set_key(&Channel::Position, 0.0, Vec3::ZERO);
    hop.set_key(&Channel::Position, 0.5, Vec3::new(0.0, 3.0, 0.0));
    a.animation = Some(AnimationComponent { clips: vec![walk, hop], autoplay: "walk".into(), speed: 1.0, blend: 0.0 });
    a
}

#[test]
fn animation_and_rig_survive_a_level_save_and_load() {
    let mut w = World::new();
    let mut a = animated_actor();
    a.mesh.as_mut().unwrap().model.as_mut().unwrap().rig.as_mut().unwrap().bones[0].pose = Vec3::new(5.0, 0.0, 0.0);
    w.spawn(a);
    let text = ron::ser::to_string_pretty(&w.to_level(), ron::ser::PrettyConfig::default()).unwrap();
    let back: rustez::world::Level = ron::from_str(&text).unwrap();
    let w2 = World::from_level(back);
    let a1 = &w.actors[0];
    let a2 = &w2.actors[0];
    assert_eq!(a1.animation, a2.animation);
    assert_eq!(a1.mesh.as_ref().unwrap().model, a2.mesh.as_ref().unwrap().model);

    let plain = ron::to_string(&Actor::cube("Plain")).unwrap();
    assert!(!plain.contains("animation"), "actors without clips save as before");
}

#[test]
fn autoplay_runs_in_game_and_non_looping_clips_end() {
    let mut w = World::new();
    let id = w.spawn(animated_actor());
    let mut game = Game::start(&mut w, Rc::new(Registry::default()));
    let input = Input::default();
    for _ in 0..15 {
        game.tick(&mut w, &input, 1.0 / 60.0);
    }
    let a = w.get(id).unwrap();
    assert!(anim::is_playing(a, Some("Walk")));
    let bend = anim::read(a, &Channel::Bone("Upper".into())).unwrap().z;
    assert!(bend > 10.0 && bend < 30.0, "bone animates: {bend}");
    assert_eq!(a.mesh.as_ref().unwrap().color, Color::rgb(1.0, 0.0, 0.0));

    assert!(anim::play(w.get_mut(id).unwrap(), "HOP", Some(0.0)));
    for _ in 0..60 {
        game.tick(&mut w, &input, 1.0 / 60.0);
    }
    let a = w.get(id).unwrap();
    assert!(!anim::is_playing(a, None), "a clip without Loop stops at its end");
    assert!(close(a.transform.position, Vec3::new(0.0, 3.0, 0.0)), "{}", a.transform.position);
}

#[test]
fn crossfade_blends_between_clips() {
    let mut a = animated_actor();
    a.animation.as_mut().unwrap().clips[0].set_key(&Channel::Position, 0.0, Vec3::new(10.0, 0.0, 0.0));
    anim::play(&mut a, "Walk", Some(0.0));
    anim::tick(&mut a, 0.01);
    assert!(close(a.transform.position, Vec3::new(10.0, 0.0, 0.0)));
    anim::play(&mut a, "Hop", Some(1.0));
    anim::tick(&mut a, 0.25);
    let x = a.transform.position.x;
    assert!(x > 1.0 && x < 9.5, "halfway through the fade: {x}");
    anim::tick(&mut a, 1.0);
    assert!(a.transform.position.x.abs() < 1e-3);
}

#[test]
fn rhai_controls_animation() {
    const CODE: &str = r#"
fn begin_play() {
    stop_animation();
    set_animation_speed(2.0);
}
fn tick(dt) {
    if time() > 0.2 && animation_name() != "Hop" {
        play_animation(me(), "Hop", 0);
        set_bone_rotation("Lower", vec3(0, 0, 15));
    }
    set_var("playing", if is_animation_playing(me(), "hop") { 1 } else { 0 });
    set_var("bone", bone_rotation("Lower").z);
}
"#;
    let mut reg = Registry::default();
    reg.add_script("AnimTest", || rustez::rhai_script::from_source("AnimTest", CODE).unwrap());
    let mut w = World::new();
    let id = w.spawn(animated_actor().script("AnimTest"));
    let mut game = Game::start(&mut w, Rc::new(reg));
    let input = Input::default();
    for _ in 0..6 {
        game.tick(&mut w, &input, 1.0 / 60.0);
    }
    assert!(!anim::is_playing(w.get(id).unwrap(), None), "stop_animation stopped the autoplay clip");
    for _ in 0..12 {
        game.tick(&mut w, &input, 1.0 / 60.0);
    }
    let a = w.get(id).unwrap();
    assert_eq!(a.vars.get("playing"), Some(&1.0));
    assert_eq!(a.vars.get("bone"), Some(&15.0));
    assert_eq!(a.animation.as_ref().unwrap().speed, 2.0);
    for _ in 0..30 {
        game.tick(&mut w, &input, 1.0 / 60.0);
    }
    assert!(!anim::is_playing(w.get(id).unwrap(), None), "Hop at double speed is over after 0.25 s");
}

#[test]
fn moving_a_bone_drags_its_mesh_and_children() {
    let mut m = arm();
    m.rig.as_mut().unwrap().bones[0].offset = Vec3::new(1.0, 0.0, 0.0);
    let posed = m.posed().unwrap();
    for (rest, now) in m.points.iter().zip(&posed.points) {
        assert!(close(*now, *rest + Vec3::new(1.0, 0.0, 0.0)), "{rest} -> {now}");
    }
    let j = m.rig.as_ref().unwrap().posed_joints();
    assert!(close(j[1].1, Vec3::new(1.0, 1.0, 0.0)), "the child follows: {:?}", j[1]);
    m.rig.as_mut().unwrap().reset_pose();
    assert!(m.posed().is_none(), "Reset Pose clears moves too");
}

#[test]
fn child_offset_is_in_the_parent_space() {
    let mut m = arm();
    let rig = m.rig.as_mut().unwrap();
    rig.bones[0].pose = Vec3::new(0.0, 0.0, 90.0);
    rig.bones[1].offset = Vec3::new(0.0, 0.5, 0.0);
    let j = m.rig.as_ref().unwrap().posed_joints();
    assert!(close(j[1].0, Vec3::new(-1.5, -1.0, 0.0)), "{:?}", j[1]);
}

#[test]
fn bone_moves_key_like_rotations_and_old_rigs_still_load() {
    let mut a = animated_actor();
    let ch = Channel::BoneOffset("Lower".into());
    assert!(anim::channels(&a).contains(&ch));
    let clip = &mut a.animation.as_mut().unwrap().clips[1];
    clip.set_key(&ch, 0.0, Vec3::ZERO);
    clip.set_key(&ch, 0.5, Vec3::new(0.0, 2.0, 0.0));
    anim::play(&mut a, "Hop", Some(0.0));
    anim::tick(&mut a, 0.25);
    let y = anim::read(&a, &ch).unwrap().y;
    assert!(y > 0.5 && y < 1.5, "{y}");
    let text = ron::to_string(&a).unwrap();
    let back: Actor = ron::from_str(&text).unwrap();
    assert_eq!(back.animation, a.animation);

    let old = "(name: \"Bone\", parent: None, head: (0.0, 0.0, 0.0), tail: (0.0, 1.0, 0.0), pose: (0.0, 0.0, 10.0))";
    let b: Bone = ron::from_str(old).unwrap();
    assert_eq!(b.offset, Vec3::ZERO);
    assert!(!ron::to_string(&Bone::default()).unwrap().contains("offset"));
}

#[test]
fn rhai_moves_bones() {
    const CODE: &str = r#"
fn begin_play() {
    stop_animation();
    set_bone_offset("Upper", vec3(0, 1, 0));
    set_bone_offset(me(), "Lower", 2, 0, 0);
    set_var("ux", bone_offset("Upper").y);
}
"#;
    let mut reg = Registry::default();
    reg.add_script("Mover", || rustez::rhai_script::from_source("Mover", CODE).unwrap());
    let mut w = World::new();
    let id = w.spawn(animated_actor().script("Mover"));
    let mut game = Game::start(&mut w, Rc::new(reg));
    game.tick(&mut w, &Input::default(), 1.0 / 60.0);
    let a = w.get(id).unwrap();
    assert_eq!(a.vars.get("ux"), Some(&1.0));
    assert!(close(anim::read(a, &Channel::BoneOffset("Lower".into())).unwrap(), Vec3::new(2.0, 0.0, 0.0)));
}

#[test]
fn vr_take_turns_head_and_hands_into_a_linear_clip_on_a_rigged_player() {
    use rustez::vr::{self, Options, Pose, Sample};
    let mut a = Actor::cube("Player");
    a.transform.position = Vec3::new(5.0, 1.0, 0.0);
    let opt = Options::default();
    vr::ensure_rig(&mut a, &opt).unwrap();
    assert!(vr::has_rig(&a, &opt));
    let turn = Quat::from_rotation_y(90f32.to_radians());
    let head0 = Pose::new(Vec3::new(2.0, 1.7, 3.0), Quat::IDENTITY);
    let head1 = Pose::new(Vec3::new(2.0, 1.7, 2.0), turn);
    let hand1 = Pose::new(head1.pos + turn * Vec3::new(0.0, -0.4, -0.5), turn);
    let samples = vec![
        Sample { t: 10.0, head: head0, left: Pose::default(), right: Pose::default() },
        Sample { t: 11.0, head: head1, left: hand1, right: Pose::default() },
    ];
    let clip = vr::build_clip(&a, "Take", &samples, &opt);
    assert_eq!(clip.interp, Interp::Linear);
    assert!(!clip.looping);
    assert!((clip.length - 1.0).abs() < 1e-4);
    let end = clip.sample(1.0);
    let get = |c: Channel| end.iter().find(|(ch, _)| *ch == c).map(|(_, v)| *v).unwrap();
    assert!(close(get(Channel::Position), Vec3::new(5.0, 1.0, -1.0)));
    assert!((get(Channel::Rotation).y - 90.0).abs() < 1e-2);
    let rig = a.mesh.as_ref().unwrap().model.as_ref().unwrap().rig.clone().unwrap();
    let head = &rig.bones[rig.find(vr::HEAD).unwrap()];
    let hand = &rig.bones[rig.find(vr::HAND_L).unwrap()];
    let eye = head.head.lerp(head.tail, 0.5);
    assert!(close(hand.head + get(Channel::BoneOffset(vr::HAND_L.into())), eye + Vec3::new(0.0, -0.4, -0.5)));
    assert!(close(get(Channel::Bone(vr::HAND_L.into())), Vec3::ZERO));
}

#[test]
fn rigid_hand_bones_move_only_their_hand_block() {
    use rustez::vr::{self, Options};
    let mut a = Actor::cube("Player");
    vr::ensure_rig(&mut a, &Options::default()).unwrap();
    let model = a.mesh.as_ref().unwrap().model.clone().unwrap();
    let mut rig = model.rig.clone().unwrap();
    let i = rig.find(vr::HAND_L).unwrap();
    rig.bones[i].offset = Vec3::new(0.0, 1.0, 0.0);
    let posed = rig.skin(&model.points);
    let mut moved = 0;
    for (p, q) in model.points.iter().zip(&posed) {
        if close(*q, *p + Vec3::Y) {
            moved += 1;
        } else {
            assert!(close(*q, *p));
        }
    }
    assert!(moved >= 8);
}

#[test]
fn reducing_keys_keeps_the_shape_of_a_take() {
    let keys: Vec<Key> = (0..=60).map(|i| {
        let t = i as f32 / 60.0;
        Key { t, v: Vec3::new(t * 2.0, if t > 0.5 { 1.0 } else { 0.0 }, 0.0), ease: None }
    }).collect();
    let out = rustez::vr::reduce_keys(&keys, 0.01);
    assert!(out.len() < 8);
    assert_eq!(out.first(), keys.first());
    assert_eq!(out.last(), keys.last());
    for k in &keys {
        let v = sample_keys(&out, k.t, Interp::Linear, None).unwrap();
        assert!((v - k.v).abs().max_element() <= 0.01 + 1e-4);
    }
}
