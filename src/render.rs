
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use three_d as td;

use crate::actor::*;
use crate::camera::ViewCamera;
use crate::math::*;
use crate::world::World;

type Object3d = td::Gm<td::Mesh, td::PhysicalMaterial>;

#[derive(Clone, Copy)]
enum Ax {
    X,
    Y,
    Z,
    Round,
}

impl Ax {
    fn of(self, s: Vec3) -> f32 {
        match self {
            Ax::X => s.x,
            Ax::Y => s.y,
            Ax::Z => s.z,
            Ax::Round => (s.x.abs() + s.z.abs()) * 0.5,
        }
    }
}

struct ShapeMesh {
    mesh: td::CpuMesh,
    axes: Vec<[Ax; 2]>,
}

#[derive(Clone, PartialEq)]
enum MeshKey {
    Shape {
        shape: Shape,
        uv_scale: Option<[i32; 3]>,
        uv_offset: [i32; 2],
    },
    Model { hash: u64, group: usize },
}

struct GpuTexture {
    color: Option<td::Texture2DRef>,
    normal: Option<td::Texture2DRef>,
    orm: Option<td::Texture2DRef>,
    has_occlusion: bool,
    has_roughness: bool,
    has_metallic: bool,
    emissive: Option<td::Texture2DRef>,
}

struct Sky {
    key: SkyKey,
    ambient: td::AmbientLight,
    skybox: td::Skybox,
    mean: f32,
}

pub struct Renderer {
    context: td::Context,
    shapes: HashMap<Shape, ShapeMesh>,
    objects: HashMap<ActorId, Vec<(MeshKey, Object3d)>>,
    textures: HashMap<String, Option<Rc<GpuTexture>>>,
    suns: HashMap<ActorId, crate::shadow::SunLight>,
    sky: Option<Sky>,
    post: Option<crate::post::Post>,
    grid: td::Gm<td::Mesh, td::ColorMaterial>,
    pub messages: Vec<String>,
}

fn td_vec(v: Vec3) -> td::Vec3 {
    td::vec3(v.x, v.y, v.z)
}

fn td_mat(m: Mat4) -> td::Mat4 {
    td::Mat4::from(m.to_cols_array_2d())
}

fn srgba(c: Color) -> td::Srgba {
    let [r, g, b] = c.to_u8();
    td::Srgba::new(r, g, b, 255)
}

impl Renderer {
    pub fn new(context: &td::Context) -> Self {
        let shapes = Shape::ALL.iter().map(|s| (*s, shape_mesh(*s))).collect();
        let grid = td::Gm::new(
            td::Mesh::new(context, &grid_mesh(50, 1.0)),
            td::ColorMaterial::new_opaque(
                context,
                &td::CpuMaterial { albedo: td::Srgba::new(70, 70, 78, 255), ..Default::default() },
            ),
        );
        Renderer {
            context: context.clone(),
            shapes,
            objects: HashMap::new(),
            textures: HashMap::new(),
            suns: HashMap::new(),
            sky: None,
            post: None,
            grid,
            messages: Vec::new(),
        }
    }

    fn texture(&mut self, path: &str) -> Option<Rc<GpuTexture>> {
        if let Some(t) = self.textures.get(path) {
            return t.clone();
        }
        let ctx = &self.context;
        let up = |t: Option<td::CpuTexture>| t.map(|t| td::Texture2DRef::from_cpu_texture(ctx, &t));
        let loaded = crate::texture::find_maps(path).and_then(|set| crate::texture::load(&set));
        let gpu = match loaded {
            Ok(l) => Some(Rc::new(GpuTexture {
                has_occlusion: l.has_occlusion,
                has_roughness: l.has_roughness,
                has_metallic: l.has_metallic,
                color: up(l.color),
                normal: up(l.normal),
                orm: up(l.orm),
                emissive: up(l.emissive),
            })),
            Err(e) => {
                self.messages.push(format!("Texture: {e}"));
                None
            }
        };
        self.textures.insert(path.to_string(), gpu.clone());
        gpu
    }

    pub fn reload_textures(&mut self) {
        self.textures.clear();
    }

    fn update_sky(&mut self, sky_color: Color, sun: Option<(Vec3, Vec3)>) {
        let key = (
            sky_color.to_u8(),
            sun.map(|(d, c)| ((d * 30.0).round().as_ivec3().to_array(), (c * 20.0).round().as_ivec3().to_array())),
        );
        if self.sky.as_ref().is_some_and(|s| s.key == key) {
            return;
        }
        let (faces, mean) = sky_faces(sky_color, sun);
        let [right, left, top, bottom, front, back] = &faces;
        let cube = Arc::new(td::TextureCubeMap::new(&self.context, right, left, top, bottom, front, back));
        let ambient = td::AmbientLight::new_with_environment(&self.context, 1.0, td::Srgba::WHITE, &cube);
        let skybox = td::Skybox::new_with_texture(&self.context, cube);
        self.sky = Some(Sky { key, ambient, skybox, mean });
    }

    pub fn render(
        &mut self,
        target: &td::RenderTarget,
        viewport: td::Viewport,
        cam: &ViewCamera,
        world: &World,
        playing: bool,
        grid: bool,
    ) {
        if viewport.width == 0 || viewport.height == 0 {
            return;
        }
        let ctx = self.context.clone();
        let mut visible: Vec<ActorId> = Vec::new();
        let eyes = if playing {
            crate::game::Game::camera_actor(world)
                .filter(|a| a.camera.as_ref().is_some_and(|c| c.mode == CameraMode::Attached))
                .map(|a| a.id)
        } else {
            None
        };
        for a in &world.actors {
            let Some(mesh) = &a.mesh else { continue };
            if playing && (a.hidden_in_game || a.rt.pending_destroy || a.is_template() || Some(a.id) == eyes) {
                continue;
            }
            let posed = mesh.model.as_ref().and_then(|m| m.posed());
            let model_opt = posed.as_ref().or(mesh.model.as_ref());
            let scale = a.transform.scale / mesh.texture_size.max(0.01);
            let parts: Vec<(MeshKey, Option<String>, Color)> = match model_opt {
                None => {
                    let tex = mesh.texture.clone().filter(|t| !t.trim().is_empty());
                    let textured = tex.as_deref().is_some_and(|t| self.texture(t).is_some());
                    let key = MeshKey::Shape {
                        shape: mesh.shape,
                        uv_scale: textured.then(|| (scale * 100.0).round().as_ivec3().to_array()),
                        uv_offset: (mesh.texture_offset * 1000.0).round().as_ivec2().to_array(),
                    };
                    vec![(key, tex, mesh.color)]
                }
                Some(model) => {
                    let hash = model_hash(model, mesh, scale);
                    model_groups(model, mesh)
                        .into_iter()
                        .enumerate()
                        .map(|(i, (tex, tint, _))| (MeshKey::Model { hash, group: i }, tex, tint))
                        .collect()
                }
            };
            let keys: Vec<MeshKey> = parts.iter().map(|p| p.0.clone()).collect();
            let current: Vec<MeshKey> = self.objects.get(&a.id).map(|v| v.iter().map(|p| p.0.clone()).collect()).unwrap_or_default();
            if current != keys {
                let mut old: Vec<Object3d> = self.objects.remove(&a.id).map(|v| v.into_iter().map(|p| p.1).collect()).unwrap_or_default();
                let cpus: Vec<td::CpuMesh> = match model_opt {
                    None => {
                        let shape = &self.shapes[&mesh.shape];
                        let textured = matches!(keys[0], MeshKey::Shape { uv_scale: Some(_), .. });
                        vec![if textured { scaled_uvs(shape, scale, mesh.texture_offset) } else { shape.mesh.clone() }]
                    }
                    Some(model) => model_groups(model, mesh).into_iter().map(|(_, _, faces)| model_mesh(model, &faces, scale, mesh.texture_offset)).collect(),
                };
                let built = cpus
                    .iter()
                    .map(|cpu| match old.pop() {
                        Some(gm) => td::Gm::new(td::Mesh::new(&ctx, cpu), gm.material),
                        None => td::Gm::new(
                            td::Mesh::new(&ctx, cpu),
                            td::PhysicalMaterial::new_opaque(&ctx, &td::CpuMaterial::default()),
                        ),
                    })
                    .collect::<Vec<_>>();
                self.objects.insert(a.id, keys.into_iter().zip(built).collect());
            }
            let texs: Vec<Option<Rc<GpuTexture>>> =
                parts.iter().map(|(_, t, _)| t.as_deref().and_then(|t| self.texture(t))).collect();
            let m4 = td_mat(a.transform.matrix());
            for ((_, gm), ((_, _, tint), tex)) in self.objects.get_mut(&a.id).unwrap().iter_mut().zip(parts.iter().zip(texs)) {
                gm.geometry.set_transformation(m4);
                set_material(&mut gm.material, mesh, *tint, tex.as_deref());
            }
            visible.push(a.id);
        }
        self.objects.retain(|id, _| world.actors.iter().any(|a| a.id == *id && a.mesh.is_some()));

        let s = &world.settings;
        let lighting = s.lighting;
        let sun = world.actors.iter().find_map(|a| {
            let l = a.light.as_ref().filter(|l| l.kind == LightKind::Sun)?;
            let c = Vec3::new(to_linear(l.color.r), to_linear(l.color.g), to_linear(l.color.b)) * l.intensity;
            Some((-a.transform.forward(), c))
        });
        self.update_sky(s.sky_color, sun.filter(|_| lighting.sun_in_sky));
        let sky = self.sky.as_mut().unwrap();
        sky.ambient.intensity = s.ambient_intensity / sky.mean;
        sky.ambient.color = srgba(s.ambient_color);
        let drawn: Vec<&Object3d> = visible.iter().flat_map(|id| self.objects[id].iter().map(|p| &p.1)).collect();
        let mut points = Vec::new();
        let mut sun_ids = Vec::new();
        for a in &world.actors {
            let Some(l) = &a.light else { continue };
            match l.kind {
                LightKind::Sun => {
                    let light = self.suns.entry(a.id).or_insert_with(crate::shadow::SunLight::new);
                    light.intensity = l.intensity;
                    light.color = srgba(l.color);
                    light.direction = td_vec(a.transform.forward());
                    if l.shadows && !drawn.is_empty() {
                        let mut bounds = td::AxisAlignedBoundingBox::EMPTY;
                        for g in &drawn {
                            bounds.expand_with_aabb(td::Geometry::aabb(&g.geometry));
                        }
                        let view = crate::shadow::View {
                            position: cam.position,
                            forward: cam.forward(),
                            fov: cam.fov,
                            aspect: viewport.width as f32 / viewport.height.max(1) as f32,
                        };
                        let casters = drawn.iter().map(|g| &g.geometry as &dyn td::Geometry);
                        light.update_shadows(&ctx, lighting.shadow_quality.resolution(), &view, bounds, casters);
                    } else {
                        light.clear_shadows();
                    }
                    sun_ids.push(a.id);
                }
                LightKind::Point => {
                    let range = l.range.max(0.1);
                    points.push(td::PointLight::new(
                        &ctx,
                        l.intensity,
                        srgba(l.color),
                        td_vec(a.transform.position),
                        td::Attenuation { constant: 1.0, linear: 0.0, quadratic: 25.0 / (range * range) },
                    ));
                }
            }
        }
        self.suns.retain(|id, _| sun_ids.contains(id));
        let sky = self.sky.as_ref().unwrap();
        let mut lights: Vec<&dyn td::Light> = vec![&sky.ambient];
        for id in &sun_ids {
            lights.push(&self.suns[id]);
        }
        for p in &points {
            lights.push(p);
        }

        let mut objects: Vec<&dyn td::Object> = vec![&sky.skybox];
        objects.extend(drawn.iter().map(|g| *g as &dyn td::Object));
        if grid {
            objects.push(&self.grid);
        }
        let c = s.sky_color;
        if !lighting.post_processing {
            let camera = cam.to_three_d(viewport);
            let scissor: td::ScissorBox = viewport.into();
            target.clear_partially(scissor, td::ClearState::color_and_depth(c.r, c.g, c.b, 1.0, 1.0));
            target.render_partially(scissor, &camera, objects, &lights);
            return;
        }

        let (w, h) = (viewport.width, viewport.height);
        if !self.post.as_ref().is_some_and(|p| p.fits(w, h, 4)) {
            self.post = Some(crate::post::Post::new(&ctx, w, h, 4));
        }
        let post = self.post.as_mut().unwrap();
        let mut camera = cam.to_three_d(td::Viewport::new_at_origo(w, h));
        camera.tone_mapping = td::ToneMapping::None;
        camera.color_mapping = td::ColorMapping::None;
        let skyl = Vec3::new(to_linear(c.r), to_linear(c.g), to_linear(c.b));
        post.scene().clear(td::ClearState::color_and_depth(skyl.x, skyl.y, skyl.z, 1.0, 1.0));
        post.scene().render(&camera, objects, &lights);
        use td::SquareMatrix;
        let vp = camera.projection() * camera.view();
        let frame = crate::post::Frame {
            inv_view_proj: vp.invert().unwrap_or(td::Mat4::identity()),
            cam_pos: cam.position,
            fov: cam.fov,
            sun,
            horizon: sky_at(skyl, Vec3::new(1.0, 0.02, 0.0).normalize()),
        };
        post.finish(&ctx, target, viewport, &camera, &lighting, &frame);
    }
}


fn to_linear(c: f32) -> f32 {
    c.clamp(0.0, 1.0).powf(2.2)
}

fn sky_at(sky: Vec3, d: Vec3) -> Vec3 {
    let brightness = sky.dot(Vec3::new(0.2126, 0.7152, 0.0722)).sqrt();
    let horizon = sky.lerp(Vec3::ONE, 0.3 * brightness);
    let ground = horizon * 0.4;
    if d.y >= 0.0 {
        horizon.lerp(sky, d.y.powf(0.6))
    } else {
        horizon.lerp(ground, (-d.y * 5.0).min(1.0))
    }
}

fn sky_faces(color: Color, sun: Option<(Vec3, Vec3)>) -> ([td::CpuTexture; 6], f32) {
    const N: u32 = 64;
    let sky = Vec3::new(to_linear(color.r), to_linear(color.g), to_linear(color.b));
    let dirs: [fn(f32, f32) -> Vec3; 6] = [
        |s, t| Vec3::new(1.0, -t, -s),
        |s, t| Vec3::new(-1.0, -t, s),
        |s, t| Vec3::new(s, 1.0, t),
        |s, t| Vec3::new(s, -1.0, -t),
        |s, t| Vec3::new(s, -t, 1.0),
        |s, t| Vec3::new(-s, -t, -1.0),
    ];
    let mut sum = 0.0;
    let faces = dirs.map(|dir| {
        let mut px = Vec::with_capacity((N * N) as usize);
        for y in 0..N {
            for x in 0..N {
                let s = (x as f32 + 0.5) / N as f32 * 2.0 - 1.0;
                let t = (y as f32 + 0.5) / N as f32 * 2.0 - 1.0;
                let d = dir(s, t).normalize();
                let mut c = sky_at(sky, d);
                sum += c.dot(Vec3::new(0.2126, 0.7152, 0.0722));
                if let Some((to_sun, sun_color)) = sun {
                    let a = d.dot(to_sun).max(0.0);
                    let above = smooth01(d.y * 8.0 + 0.5);
                    let disc = smooth01((a - 0.99955) / 0.0002) * 12.0;
                    let glow = a.powf(220.0) * 0.8 + a.powf(12.0) * 0.12;
                    c += sun_color * (disc + glow) * above;
                }
                px.push([c.x, c.y, c.z]);
            }
        }
        td::CpuTexture {
            data: td::TextureData::RgbF32(px),
            width: N,
            height: N,
            wrap_s: td::Wrapping::ClampToEdge,
            wrap_t: td::Wrapping::ClampToEdge,
            ..Default::default()
        }
    });
    (faces, (sum / (6 * N * N) as f32).max(0.05))
}


#[derive(Default)]
struct MeshBuilder {
    pos: Vec<td::Vec3>,
    nrm: Vec<td::Vec3>,
    uv: Vec<td::Vec2>,
    axes: Vec<[Ax; 2]>,
    idx: Vec<u32>,
}

impl MeshBuilder {
    fn vert(&mut self, p: Vec3, n: Vec3) -> u32 {
        self.vert_uv(p, n, Vec2::ZERO, [Ax::X, Ax::Z])
    }
    fn vert_uv(&mut self, p: Vec3, n: Vec3, uv: Vec2, axes: [Ax; 2]) -> u32 {
        self.pos.push(td_vec(p));
        self.nrm.push(td_vec(n.normalize_or_zero()));
        self.uv.push(td::vec2(uv.x, uv.y));
        self.axes.push(axes);
        (self.pos.len() - 1) as u32
    }
    fn tri(&mut self, a: u32, b: u32, c: u32) {
        self.idx.extend([a, b, c]);
    }
    fn quad(&mut self, v: [u32; 4], n: Vec3) {
        let p = |i: u32| {
            let q = self.pos[i as usize];
            Vec3::new(q.x, q.y, q.z)
        };
        let facing = (p(v[1]) - p(v[0])).cross(p(v[2]) - p(v[0])).dot(n);
        if facing >= 0.0 {
            self.tri(v[0], v[1], v[2]);
            self.tri(v[0], v[2], v[3]);
        } else {
            self.tri(v[0], v[2], v[1]);
            self.tri(v[0], v[3], v[2]);
        }
    }
    fn build(self) -> ShapeMesh {
        let mut mesh = td::CpuMesh {
            positions: td::Positions::F32(self.pos),
            indices: td::Indices::U32(self.idx),
            normals: Some(self.nrm),
            uvs: Some(self.uv),
            ..Default::default()
        };
        mesh.compute_tangents();
        ShapeMesh { mesh, axes: self.axes }
    }
}

fn scaled_uvs(shape: &ShapeMesh, scale: Vec3, offset: Vec2) -> td::CpuMesh {
    let mut mesh = shape.mesh.clone();
    if let Some(uvs) = &mut mesh.uvs {
        for (uv, [au, av]) in uvs.iter_mut().zip(&shape.axes) {
            uv.x *= au.of(scale);
            uv.y *= av.of(scale);
            uv.x += offset.x;
            uv.y += offset.y;
        }
    }
    mesh
}

const SEGMENTS: u32 = 32;
const CIRCUMFERENCE: f32 = std::f32::consts::PI;

fn ring(j: u32) -> (f32, f32) {
    let a = std::f32::consts::TAU * j as f32 / SEGMENTS as f32;
    (a.cos(), a.sin())
}

fn around(j: f32) -> f32 {
    j / SEGMENTS as f32 * CIRCUMFERENCE
}

fn cube_mesh() -> ShapeMesh {
    let mut m = MeshBuilder::default();
    let faces = [
        (Vec3::X, Vec3::NEG_Z, Vec3::NEG_Y, [Ax::Z, Ax::Y]),
        (Vec3::NEG_X, Vec3::Z, Vec3::NEG_Y, [Ax::Z, Ax::Y]),
        (Vec3::Z, Vec3::X, Vec3::NEG_Y, [Ax::X, Ax::Y]),
        (Vec3::NEG_Z, Vec3::NEG_X, Vec3::NEG_Y, [Ax::X, Ax::Y]),
        (Vec3::Y, Vec3::X, Vec3::Z, [Ax::X, Ax::Z]),
        (Vec3::NEG_Y, Vec3::X, Vec3::NEG_Z, [Ax::X, Ax::Z]),
    ];
    for (n, u, v, axes) in faces {
        let corner = |a: f32, b: f32, m: &mut MeshBuilder| {
            let p = n * 0.5 + u * (a - 0.5) + v * (b - 0.5);
            m.vert_uv(p, n, Vec2::new(a, b), axes)
        };
        let q = [corner(0.0, 0.0, &mut m), corner(1.0, 0.0, &mut m), corner(1.0, 1.0, &mut m), corner(0.0, 1.0, &mut m)];
        m.quad(q, n);
    }
    m.build()
}

fn cap(m: &mut MeshBuilder, r: f32, y: f32, n: Vec3) {
    let cap_uv = |x: f32, z: f32| Vec2::new(x + 0.5, if n.y > 0.0 { z + 0.5 } else { 0.5 - z });
    for j in 0..SEGMENTS {
        let (c0, s0) = ring(j);
        let (c1, s1) = ring(j + 1);
        let ct = m.vert_uv(Vec3::new(0.0, y, 0.0), n, cap_uv(0.0, 0.0), [Ax::X, Ax::Z]);
        let a = m.vert_uv(Vec3::new(c0 * r, y, s0 * r), n, cap_uv(c0 * r, s0 * r), [Ax::X, Ax::Z]);
        let b = m.vert_uv(Vec3::new(c1 * r, y, s1 * r), n, cap_uv(c1 * r, s1 * r), [Ax::X, Ax::Z]);
        if n.y > 0.0 {
            m.tri(ct, b, a);
        } else {
            m.tri(ct, a, b);
        }
    }
}

fn cylinder_mesh() -> ShapeMesh {
    let (r, h) = (0.5, 0.5);
    let mut m = MeshBuilder::default();
    let side = [Ax::Round, Ax::Y];
    for j in 0..SEGMENTS {
        let (c0, s0) = ring(j);
        let (c1, s1) = ring(j + 1);
        let (u0, u1) = (around(j as f32), around(j as f32 + 1.0));
        let b0 = m.vert_uv(Vec3::new(c0 * r, -h, s0 * r), Vec3::new(c0, 0.0, s0), Vec2::new(u0, 1.0), side);
        let t0 = m.vert_uv(Vec3::new(c0 * r, h, s0 * r), Vec3::new(c0, 0.0, s0), Vec2::new(u0, 0.0), side);
        let b1 = m.vert_uv(Vec3::new(c1 * r, -h, s1 * r), Vec3::new(c1, 0.0, s1), Vec2::new(u1, 1.0), side);
        let t1 = m.vert_uv(Vec3::new(c1 * r, h, s1 * r), Vec3::new(c1, 0.0, s1), Vec2::new(u1, 0.0), side);
        m.tri(b0, t0, b1);
        m.tri(b1, t0, t1);
    }
    cap(&mut m, r, h, Vec3::Y);
    cap(&mut m, r, -h, Vec3::NEG_Y);
    m.build()
}

fn cone_mesh() -> ShapeMesh {
    let (r, h) = (0.5, 0.5);
    let mut m = MeshBuilder::default();
    let slope = r / (2.0 * h);
    let side = [Ax::Round, Ax::Y];
    for j in 0..SEGMENTS {
        let (c0, s0) = ring(j);
        let (c1, s1) = ring(j + 1);
        let (cm, sm) = {
            let a = std::f32::consts::TAU * (j as f32 + 0.5) / SEGMENTS as f32;
            (a.cos(), a.sin())
        };
        let b0 = m.vert_uv(Vec3::new(c0 * r, -h, s0 * r), Vec3::new(c0, slope, s0), Vec2::new(around(j as f32), 1.0), side);
        let apex =
            m.vert_uv(Vec3::new(0.0, h, 0.0), Vec3::new(cm, slope, sm), Vec2::new(around(j as f32 + 0.5), 0.0), side);
        let b1 =
            m.vert_uv(Vec3::new(c1 * r, -h, s1 * r), Vec3::new(c1, slope, s1), Vec2::new(around(j as f32 + 1.0), 1.0), side);
        m.tri(b0, apex, b1);
    }
    cap(&mut m, r, -h, Vec3::NEG_Y);
    m.build()
}

fn sphere_mesh(stretch: f32) -> ShapeMesh {
    let r = 0.5;
    let rings = 24u32;
    let mut m = MeshBuilder::default();
    let mut rows: Vec<Vec<u32>> = Vec::new();
    let mut add_row = |m: &mut MeshBuilder, i: u32, offset: f32| {
        let theta = std::f32::consts::PI * i as f32 / rings as f32;
        let (st, ct) = (theta.sin(), theta.cos());
        let v = theta * r + if offset < 0.0 { 2.0 * stretch } else { 0.0 };
        let row: Vec<u32> = (0..=SEGMENTS)
            .map(|j| {
                let (c, s) = ring(j);
                let n = Vec3::new(st * c, ct, st * s);
                m.vert_uv(n * r + Vec3::Y * offset, n, Vec2::new(around(j as f32), v), [Ax::Round, Ax::Y])
            })
            .collect();
        rows.push(row);
    };
    for i in 0..=rings / 2 {
        add_row(&mut m, i, stretch);
    }
    for i in rings / 2..=rings {
        add_row(&mut m, i, -stretch);
    }
    for w in rows.windows(2) {
        let (top, bot) = (&w[0], &w[1]);
        for j in 0..SEGMENTS as usize {
            m.tri(bot[j], top[j], bot[j + 1]);
            m.tri(bot[j + 1], top[j], top[j + 1]);
        }
    }
    m.build()
}

fn plane_mesh() -> ShapeMesh {
    let mut m = MeshBuilder::default();
    let h = 0.5;
    let axes = [Ax::X, Ax::Z];
    let a = m.vert_uv(Vec3::new(-h, 0.0, -h), Vec3::Y, Vec2::new(0.0, 0.0), axes);
    let b = m.vert_uv(Vec3::new(h, 0.0, -h), Vec3::Y, Vec2::new(1.0, 0.0), axes);
    let c = m.vert_uv(Vec3::new(h, 0.0, h), Vec3::Y, Vec2::new(1.0, 1.0), axes);
    let d = m.vert_uv(Vec3::new(-h, 0.0, h), Vec3::Y, Vec2::new(0.0, 1.0), axes);
    m.quad([a, b, c, d], Vec3::Y);
    m.build()
}

fn shape_mesh(shape: Shape) -> ShapeMesh {
    match shape {
        Shape::Cube => cube_mesh(),
        Shape::Sphere => sphere_mesh(0.0),
        Shape::Capsule => sphere_mesh(0.5),
        Shape::Cylinder => cylinder_mesh(),
        Shape::Cone => cone_mesh(),
        Shape::Plane => plane_mesh(),
    }
}

fn grid_mesh(half_count: i32, spacing: f32) -> td::CpuMesh {
    let mut m = MeshBuilder::default();
    let extent = half_count as f32 * spacing;
    let y = 0.01;
    for i in -half_count..=half_count {
        let p = i as f32 * spacing;
        let w = if i == 0 { 0.06 } else if i % 5 == 0 { 0.035 } else { 0.015 };
        let a = m.vert(Vec3::new(p - w, y, -extent), Vec3::Y);
        let b = m.vert(Vec3::new(p + w, y, -extent), Vec3::Y);
        let c = m.vert(Vec3::new(p + w, y, extent), Vec3::Y);
        let d = m.vert(Vec3::new(p - w, y, extent), Vec3::Y);
        m.tri(a, d, c);
        m.tri(a, c, b);
        let a = m.vert(Vec3::new(-extent, y, p - w), Vec3::Y);
        let b = m.vert(Vec3::new(extent, y, p - w), Vec3::Y);
        let c = m.vert(Vec3::new(extent, y, p + w), Vec3::Y);
        let d = m.vert(Vec3::new(-extent, y, p + w), Vec3::Y);
        m.tri(a, d, c);
        m.tri(a, c, b);
    }
    m.build().mesh
}


fn set_material(m: &mut td::PhysicalMaterial, mesh: &MeshComponent, tint: Color, tex: Option<&GpuTexture>) {
    m.albedo = srgba(tint);
    m.metallic = mesh.metallic.clamp(0.0, 1.0);
    m.roughness = mesh.roughness.clamp(0.02, 1.0);
    m.emissive = srgba(tint.scaled(mesh.glow.clamp(0.0, 1.0)));
    m.albedo_texture = None;
    m.normal_texture = None;
    m.metallic_roughness_texture = None;
    m.occlusion_texture = None;
    m.emissive_texture = None;
    let Some(t) = tex else { return };
    m.albedo_texture = t.color.clone();
    m.normal_texture = t.normal.clone();
    m.normal_scale = 1.0;
    m.metallic_roughness_texture = t.orm.clone();
    if t.has_occlusion {
        m.occlusion_texture = t.orm.clone();
        m.occlusion_strength = 1.0;
    }
    if t.has_metallic {
        m.metallic = 1.0;
    }
    if t.has_roughness {
        m.roughness = 1.0;
    }
    if t.emissive.is_some() {
        m.emissive_texture = t.emissive.clone();
        let glow = if mesh.glow > 0.0 { mesh.glow.clamp(0.0, 1.0) } else { 1.0 };
        m.emissive = srgba(Color::WHITE.scaled(glow));
    }
}

fn model_groups(model: &crate::model::Model, mesh: &MeshComponent) -> Vec<(Option<String>, Color, Vec<usize>)> {
    let mut groups: Vec<(Option<String>, Color, Vec<usize>)> = Vec::new();
    for (i, f) in model.faces.iter().enumerate() {
        let tex = f.texture.clone().or_else(|| mesh.texture.clone()).filter(|t| !t.trim().is_empty());
        let tint = f.color.unwrap_or(mesh.color);
        match groups.iter_mut().find(|g| g.0 == tex && g.1 == tint) {
            Some(g) => g.2.push(i),
            None => groups.push((tex, tint, vec![i])),
        }
    }
    groups
}

fn model_hash(model: &crate::model::Model, mesh: &MeshComponent, uv_scale: Vec3) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for p in &model.points {
        p.to_array().map(f32::to_bits).hash(&mut h);
    }
    for f in &model.faces {
        f.v.hash(&mut h);
        f.texture.hash(&mut h);
        f.color.map(|c| c.to_u8()).hash(&mut h);
        f.uv_offset.map(|o| (o * 1000.0).round().as_ivec2().to_array()).hash(&mut h);
    }
    model.smooth.to_bits().hash(&mut h);
    mesh.texture.hash(&mut h);
    mesh.color.to_u8().hash(&mut h);
    (mesh.texture_offset * 1000.0).round().as_ivec2().to_array().hash(&mut h);
    (uv_scale * 100.0).round().as_ivec3().to_array().hash(&mut h);
    h.finish()
}

fn model_mesh(model: &crate::model::Model, faces: &[usize], uv_scale: Vec3, offset: Vec2) -> td::CpuMesh {
    let mut m = MeshBuilder::default();
    let face_normals: Vec<Vec3> = (0..model.faces.len()).map(|f| model.face_normal(f)).collect();
    let around = if model.smooth > 0.0 { model.faces_around_points() } else { Vec::new() };
    for &f in faces {
        let n = face_normals[f];
        let corner = if model.smooth > 0.0 { model.corner_normals(f, &around, &face_normals) } else { Vec::new() };
        let v = &model.faces[f].v;
        let off = model.faces[f].uv_offset.unwrap_or(offset);
        let ns = (n / uv_scale.abs().max(Vec3::splat(1e-4))).normalize_or_zero();
        let a = ns.abs();
        let uv = |p: Vec3| {
            let s = p * uv_scale;
            let flat = if a.y >= a.x && a.y >= a.z {
                Vec2::new(s.x, if ns.y > 0.0 { s.z } else { -s.z })
            } else if a.x >= a.z {
                Vec2::new(if ns.x > 0.0 { -s.z } else { s.z }, -s.y)
            } else {
                Vec2::new(if ns.z > 0.0 { s.x } else { -s.x }, -s.y)
            };
            flat + off
        };
        for tri in model.triangles(f) {
            let idx = tri.map(|i| {
                let p = model.points[i as usize];
                let normal = v.iter().position(|q| *q == i).and_then(|k| corner.get(k).copied()).unwrap_or(n);
                m.vert_uv(p, normal, uv(p), [Ax::X, Ax::X])
            });
            m.tri(idx[0], idx[1], idx[2]);
        }
    }
    if m.pos.is_empty() {
        let z = m.vert(Vec3::ZERO, Vec3::Y);
        m.tri(z, z, z);
    }
    m.build().mesh
}

type SkyKey = ([u8; 3], Option<([i32; 3], [i32; 3])>);

fn smooth01(x: f32) -> f32 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod uv_offset_tests {
    use super::*;

    #[test]
    fn texture_offset_slides_shape_uvs() {
        let cube = cube_mesh();
        let plain = scaled_uvs(&cube, Vec3::ONE, Vec2::ZERO);
        let moved = scaled_uvs(&cube, Vec3::ONE, Vec2::new(0.25, -0.5));
        for (a, b) in plain.uvs.unwrap().iter().zip(moved.uvs.unwrap().iter()) {
            assert!((b.x - a.x - 0.25).abs() < 1e-5 && (b.y - a.y + 0.5).abs() < 1e-5);
        }
    }

    #[test]
    fn a_face_offset_overrides_the_mesh_offset() {
        let mut model = crate::model::Model::from_shape(Shape::Cube);
        model.faces[0].uv_offset = Some(Vec2::new(0.5, 0.0));
        let all: Vec<usize> = (0..model.faces.len()).collect();
        let base = model_mesh(&model, &all, Vec3::ONE, Vec2::ZERO).uvs.unwrap();
        let moved = model_mesh(&model, &all, Vec3::ONE, Vec2::new(0.0, 0.1)).uvs.unwrap();
        let n0 = model.triangles(0).count() * 3;
        for (i, (a, b)) in base.iter().zip(moved.iter()).enumerate() {
            let expect = if i < n0 { 0.0 } else { 0.1 };
            assert!((b.y - a.y - expect).abs() < 1e-5, "vertex {i}");
        }
    }
}
