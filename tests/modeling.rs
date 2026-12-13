use rustez::actor::{Actor, Shape};
use rustez::camera::ViewCamera;
use rustez::math::*;
use rustez::model::Model;
use std::collections::BTreeSet;

#[test]
fn screen_picking_finds_the_face_under_the_cursor() {
    let mut a = Actor::cube("Box").at(-8.5, 0.5, -11.0);
    a.mesh.as_mut().unwrap().model = Some(Model::from_shape(Shape::Cube));
    let model = a.mesh.as_ref().unwrap().model.clone().unwrap();
    let m4 = a.transform.matrix();
    let inv = m4.inverse();
    for cam_pos in [Vec3::new(-6.0, 3.0, -8.0), Vec3::new(-12.0, 2.5, -7.0), Vec3::new(-8.0, 6.0, -13.5)] {
        let mut cam = ViewCamera::default();
        cam.position = cam_pos;
        cam.look_at(a.transform.position);
        let aspect = 16.0 / 9.0;
        for f in 0..model.faces.len() {
            let center = m4.transform_point3(model.face_center(f));
            let normal = model.face_normal(f);
            if normal.dot(cam_pos - center) <= 0.1 {
                continue;
            }
            let ndc = cam.world_to_ndc(center, aspect).unwrap();
            let (o, d) = cam.ray_from_ndc(ndc, aspect);
            let (hit, _) = model.ray_pick(inv.transform_point3(o), inv.transform_vector3(d)).unwrap();
            assert_eq!(hit, f, "camera at {cam_pos:?}: aimed at face {f} (normal {normal:?}), picked {hit}");
        }
    }
}

#[test]
fn extruding_the_top_of_a_placed_cube_makes_it_taller() {
    let mut a = Actor::cube("Box").at(2.0, 0.5, 3.0).scaled(2.0, 1.0, 2.0);
    let mut model = Model::from_shape(Shape::Cube);
    let top = (0..model.faces.len()).find(|f| model.face_normal(*f).y > 0.9).unwrap();
    model.extrude(&BTreeSet::from([top]), 0.5);
    a.mesh.as_mut().unwrap().model = Some(model);
    let (c, h) = a.local_bounds();
    assert!((c.y - 0.25).abs() < 1e-4 && (h.y - 0.75).abs() < 1e-4);
    match rustez::physics::bounds_of(&a).unwrap() {
        rustez::physics::Bounds::Box { center, half } => {
            assert!((center.y - 0.75).abs() < 1e-4, "{center:?}");
            assert!((half - Vec3::new(1.0, 0.75, 1.0)).length() < 1e-4, "{half:?}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_custom_mesh_falls_and_rests_on_the_floor() {
    use rustez::world::World;
    let mut w = World::new();
    w.spawn(Actor::cube("Floor").at(0.0, -0.5, 0.0).scaled(20.0, 1.0, 20.0));
    let mut model = Model::from_shape(Shape::Cube);
    let top = (0..model.faces.len()).find(|f| model.face_normal(*f).y > 0.9).unwrap();
    model.extrude(&BTreeSet::from([top]), 1.0);
    let mut a = Actor::cube("Tower").at(0.0, 3.0, 0.0).with_physics();
    a.mesh.as_mut().unwrap().model = Some(model);
    let id = w.spawn(a);
    let mut game = rustez::game::Game::start(&mut w, std::rc::Rc::new(rustez::script::Registry::default()));
    let input = rustez::input::Input::default();
    for _ in 0..240 {
        game.tick(&mut w, &input, 1.0 / 60.0);
    }
    let y = w.get(id).unwrap().transform.position.y;
    assert!((y - 0.5).abs() < 0.05, "pivot at {y}");
}

#[test]
fn models_save_and_load() {
    let mut m = Model::from_shape(Shape::Cylinder);
    m.faces[0].texture = Some("Textures/bricks".into());
    let path = std::env::temp_dir().join("rustez_model_test.ron");
    let path = path.to_string_lossy().to_string();
    m.save(&path).unwrap();
    assert_eq!(Model::load(&path).unwrap(), m);
}

fn closed(m: &Model) -> bool {
    let mut count = std::collections::HashMap::new();
    for f in &m.faces {
        for i in 0..f.v.len() {
            let (a, b) = (f.v[i], f.v[(i + 1) % f.v.len()]);
            *count.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    count.values().all(|c| *c == 2)
}

#[test]
fn smoothing_rounds_a_cube_into_a_closed_ball() {
    let mut m = Model::from_shape(rustez::actor::Shape::Cube);
    m.smooth_subdivide();
    assert_eq!((m.points.len(), m.faces.len()), (26, 24));
    m.smooth_subdivide();
    assert_eq!(m.faces.len(), 96);
    assert!(closed(&m));
    assert!(m.smooth > 0.0);
    let d: Vec<f32> = m.points.iter().map(|p| p.length()).collect();
    let (lo, hi) = (d.iter().cloned().fold(f32::MAX, f32::min), d.iter().cloned().fold(0.0, f32::max));
    assert!(hi / lo < 1.35, "{lo} .. {hi}");
}

#[test]
fn round_edges_keeps_the_box_shape() {
    let mut m = Model::from_shape(rustez::actor::Shape::Cube);
    m.round_edges(0.8);
    assert!(closed(&m));
    let (_, half) = m.bounds();
    assert!(half.x > 0.45 && half.y > 0.45, "{half:?}");
}

#[test]
fn spherize_relax_and_shapes() {
    let mut m = Model::from_shape(rustez::actor::Shape::Cube);
    m.subdivide(&(0..6).collect());
    m.subdivide(&(0..m.faces.len()).collect());
    let all = (0..m.points.len() as u32).collect();
    m.spherize(&all, 1.0);
    let d: Vec<f32> = m.points.iter().map(|p| p.length()).collect();
    let r = d[0];
    assert!(d.iter().all(|x| (x - r).abs() < 1e-4));
    m.relax(&all, 0.5);
    assert!(closed(&m));

    for sides in [3, 8, 24] {
        let s = Model::primitive(rustez::actor::Shape::Sphere, sides);
        assert!(closed(&s), "sphere {sides}");
        assert!(s.smooth > 0.0);
        assert!(closed(&Model::primitive(rustez::actor::Shape::Cylinder, sides)), "cylinder {sides}");
        assert!(closed(&Model::torus(sides, 0.4)), "torus {sides}");
    }
    let mut box_ = Model::from_shape(rustez::actor::Shape::Cube);
    let added = box_.append(&Model::torus(12, 0.4), glam::Vec3::new(2.0, 0.0, 0.0));
    assert_eq!(added.len(), 12 * 6);
    assert_eq!(box_.faces.len(), 6 + 72);
    assert!(closed(&box_));
}

#[test]
fn smooth_shading_normals() {
    let mut m = Model::from_shape(rustez::actor::Shape::Cube);
    let normals: Vec<_> = (0..m.faces.len()).map(|f| m.face_normal(f)).collect();
    let around = m.faces_around_points();
    for smooth in [0.0, 50.0] {
        m.smooth = smooth;
        assert!(m.corner_normals(0, &around, &normals).iter().all(|n| (*n - normals[0]).length() < 1e-5));
    }
    m.smooth = 180.0;
    let c = m.corner_normals(0, &around, &normals);
    assert!(c.iter().all(|n| (n.abs() - glam::Vec3::splat(1.0 / 3f32.sqrt())).length() < 1e-4), "{c:?}");
}
