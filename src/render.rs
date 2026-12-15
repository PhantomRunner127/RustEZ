
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use three_d as td;

use crate::actor::*;
use crate::camera::ViewCamera;
use crate::math::*;
use crate::world::World;

type Object3d = td::Gm<td::Mesh, Material>;

struct Material {
    base: td::PhysicalMaterial,
    glass: f32,
    ssao: Option<std::sync::Arc<td::Texture2D>>,
    tex_mix: Option<[f32; 3]>,
}

impl Material {
    fn new(ctx: &td::Context) -> Self {
        Self { base: td::PhysicalMaterial::new_opaque(ctx, &td::CpuMaterial::default()), glass: 0.0, ssao: None, tex_mix: None }
    }
}

impl std::ops::Deref for Material {
    type Target = td::PhysicalMaterial;
    fn deref(&self) -> &td::PhysicalMaterial {
        &self.base
    }
}

impl std::ops::DerefMut for Material {
    fn deref_mut(&mut self) -> &mut td::PhysicalMaterial {
        &mut self.base
    }
}

const GLASS_SHADE: &str = "{
        vec3 gv = normalize(cameraPosition - pos);
        float gf = pow(1.0 - clamp(abs(dot(gv, normal)), 0.0, 1.0), 4.0);
        vec3 gr = reflect(-gv, normal);
        vec2 gh = normalize(gr.xz + vec2(1e-5));
        float gs = pow(max(dot(gh, normalize(vec2(0.8, 0.6))), 0.0), 900.0) * 1.6
                 + pow(max(dot(gh, normalize(vec2(-0.7, 0.7))), 0.0), 2500.0) * 0.9
                 + pow(max(dot(gh, normalize(vec2(0.1, -1.0))), 0.0), 300.0) * 0.35;
        gs *= smoothstep(-0.6, 0.3, gr.y + 0.4);
        outColor.rgb += glassShine * (vec3(0.85, 0.95, 0.9) * gf * 0.7 + vec3(1.0) * gs);
        outColor.a = clamp(mix(surface_color.a, 1.0, glassShine * gf * 0.85) + glassShine * gs, 0.0, 1.0);
    }
    outColor.rgb = tone_mapping(outColor.rgb);";

impl td::Material for Material {
    fn fragment_shader_source(&self, lights: &[&dyn td::Light]) -> String {
        let mut src = self.base.fragment_shader_source(lights);
        let ssao = self.ssao.is_some();
        if self.glass <= 0.0 && !ssao && self.tex_mix.is_none() {
            return src;
        }
        let mut head = String::new();
        if self.glass > 0.0 {
            head.push_str("uniform float glassShine;\n");
            src = src
                .replacen("outColor.a = surface_color.a;", "", 1)
                .replacen("outColor.rgb = tone_mapping(outColor.rgb);", GLASS_SHADE, 1);
        }
        if self.tex_mix.is_some() {
            head.push_str("uniform vec3 texMix;\n");
            src = src
                .replacen("surface_color *= c;", "surface_color *= mix(vec4(1.0), c, texMix.x);", 1)
                .replacen("roughness_factor *= t.x;", "roughness_factor = mix(texMix.y, roughness_factor * t.x, texMix.x);", 1)
                .replacen("metallic_factor *= t.y;", "metallic_factor = mix(texMix.z, metallic_factor * t.y, texMix.x);", 1);
        }
        if ssao {
            head.push_str("uniform sampler2D ssaoTex;\n");
            src = src
                .replacen("float occlusion = 1.0;", "float occlusion = texelFetch(ssaoTex, ivec2(gl_FragCoord.xy), 0).r;", 1)
                .replacen("occlusion = mix(1.0,", "occlusion *= mix(1.0,", 1);
        }
        src.replacen("void main()", &format!("{head}void main()"), 1)
    }

    fn id(&self) -> td::EffectMaterialId {
        let id = self.base.id();
        if self.glass <= 0.0 && self.ssao.is_none() && self.tex_mix.is_none() {
            return id;
        }
        let glass = if self.glass > 0.0 { 0x20 } else { 0 };
        let ssao = if self.ssao.is_some() { 0x40 } else { 0 };
        let mix = if self.tex_mix.is_some() { 0x80 } else { 0 };
        td::EffectMaterialId(0x4200 | glass | ssao | mix | (id.0 & 0x1f))
    }

    fn use_uniforms(&self, program: &td::Program, viewer: &dyn td::Viewer, lights: &[&dyn td::Light]) {
        self.base.use_uniforms(program, viewer, lights);
        if self.glass > 0.0 {
            program.use_uniform_if_required("glassShine", self.glass);
        }
        if let Some(t) = &self.ssao {
            program.use_texture("ssaoTex", t);
        }
        if let Some([s, r, m]) = self.tex_mix {
            program.use_uniform_if_required("texMix", td::vec3(s, r, m));
        }
    }

    fn render_states(&self) -> td::RenderStates {
        self.base.render_states()
    }

    fn material_type(&self) -> td::MaterialType {
        self.base.material_type()
    }
}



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
        low: bool,
    },
    Model { hash: u64, group: usize },
    Terrain { hash: u64 },
    EyeBar,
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
    low_shapes: HashMap<Shape, ShapeMesh>,
    sparks: HashMap<ActorId, td::Gm<td::InstancedMesh, td::ColorMaterial>>,
    dot: td::Texture2DRef,
    preview: HashMap<ActorId, crate::particles::Emitter>,
    last_frame: std::time::Instant,
    probes: HashMap<ActorId, (u64, f32, td::AmbientLight)>,
    objects: HashMap<ActorId, Vec<(MeshKey, Object3d)>>,
    groups: HashMap<ActorId, (u64, ModelGroups)>,
    skins: HashMap<ActorId, SkinCache>,
    geometry_rev: u64,
    textures: HashMap<String, Option<Rc<GpuTexture>>>,
    suns: HashMap<ActorId, crate::shadow::SunLight>,
    points: HashMap<ActorId, crate::shadow::PointLight>,
    sky: Option<Sky>,
    post: Option<crate::post::Post>,
    eye_post: Option<crate::post::Post>,
    eye: Option<td::Camera>,
    hide: Option<ActorId>,
    fast: bool,
    pub quick: bool,
    hand_cubes: Vec<Object3d>,
    hand_poses: Vec<(Mat4, Color)>,
    grid: td::Gm<td::Mesh, td::ColorMaterial>,
    pub messages: Vec<String>,
    start: std::time::Instant,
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
            low_shapes: Shape::ALL.iter().map(|s| (*s, low_shape_mesh(*s))).collect(),
            sparks: HashMap::new(),
            dot: soft_dot(context),
            preview: HashMap::new(),
            last_frame: std::time::Instant::now(),
            probes: HashMap::new(),
            objects: HashMap::new(),
            groups: HashMap::new(),
            skins: HashMap::new(),
            geometry_rev: 0,
            textures: HashMap::new(),
            suns: HashMap::new(),
            points: HashMap::new(),
            sky: None,
            post: None,
            eye_post: None,
            eye: None,
            hide: None,
            fast: false,
            quick: false,
            hand_cubes: Vec::new(),
            hand_poses: Vec::new(),
            grid,
            messages: Vec::new(),
            start: std::time::Instant::now(),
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

    #[allow(clippy::too_many_arguments)]
    pub fn render_eye(
        &mut self,
        target: &td::RenderTarget,
        w: u32,
        h: u32,
        cam: &ViewCamera,
        eye: td::Camera,
        world: &World,
        hide: Option<ActorId>,
        fast: bool,
        hands: &[(Mat4, Color)],
    ) {
        self.hand_poses = hands.to_vec();
        std::mem::swap(&mut self.post, &mut self.eye_post);
        self.eye = Some(eye);
        self.hide = hide;
        self.fast = fast;
        self.render(target, td::Viewport::new_at_origo(w, h), cam, world, false, false);
        self.eye = None;
        self.hide = None;
        self.fast = false;
        self.hand_poses.clear();
        std::mem::swap(&mut self.post, &mut self.eye_post);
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
        let eye_cam = self.eye.clone();
        let hide = self.hide;
        let mk = |vp: td::Viewport| match &eye_cam {
            Some(c) => {
                let mut c = c.clone();
                c.set_viewport(vp);
                c
            }
            None => cam.to_three_d(vp),
        };
        let eyes = if playing {
            crate::game::Game::camera_actor(world)
                .filter(|a| a.camera.as_ref().is_some_and(|c| c.mode == CameraMode::Attached))
                .map(|a| a.id)
        } else {
            None
        };
        let post_on = world.settings.lighting.post_processing && !self.fast && !self.quick;
        if post_on && !self.post.as_ref().is_some_and(|p| p.fits(viewport.width, viewport.height, 4)) {
            self.post = Some(crate::post::Post::new(&ctx, viewport.width, viewport.height, 4));
        }
        let ao_tex = self.post.as_ref().filter(|_| post_on && world.settings.lighting.ambient_occlusion > 0.001).map(|p| p.ao_texture());
        let mut halos: Vec<(Vec3, Vec3, f32)> = Vec::new();
        let mut liquids: Vec<crate::post::Liquid> = Vec::new();
        let eye = {
            let p = mk(viewport).position();
            Vec3::new(p.x, p.y, p.z)
        };
        for a in &world.actors {
            let Some(mesh) = &a.mesh else { continue };
            if Some(a.id) == hide {
                continue;
            }
            if playing && (a.hidden_in_game || a.rt.pending_destroy || a.is_template() || Some(a.id) == eyes) {
                continue;
            }
            let far = a.transform.position.distance(eye);
            if playing && mesh.draw_distance > 0.0 && far > mesh.draw_distance {
                continue;
            }
            let low = a.terrain.is_none()
                && matches!(mesh.shape, Shape::Sphere | Shape::Capsule | Shape::Cylinder | Shape::Cone)
                && a.transform.scale.abs().max_element() / far.max(1e-3) < 0.035;
            if post_on && mesh.liquid > 0.0 && mesh.model.is_none() {
                let shape = match mesh.shape {
                    Shape::Cube => Some(0),
                    Shape::Cylinder => Some(1),
                    Shape::Sphere => Some(2),
                    _ => None,
                };
                if let Some(shape) = shape {
                    let c = mesh.color;
                    liquids.push(crate::post::Liquid {
                        inv: a.transform.matrix().inverse(),
                        shape,
                        color: Vec3::new(to_linear(c.r), to_linear(c.g), to_linear(c.b)),
                        density: mesh.liquid,
                    });
                    continue;
                }
            }
            let model_opt = mesh.model.as_ref();
            let scale = a.transform.scale / mesh.texture_size.max(0.01);
            let parts: Vec<(MeshKey, Option<String>, Color)> = if let Some(t) = a.terrain.as_ref() {
                let tex = mesh.texture.clone().filter(|t| !t.trim().is_empty());
                vec![(MeshKey::Terrain { hash: terrain_hash(t, a.transform.scale, mesh.texture_size) }, tex, mesh.color)]
            } else {
                match model_opt {
                None => {
                    let tex = mesh.texture.clone().filter(|t| !t.trim().is_empty());
                    let textured = tex.as_deref().is_some_and(|t| self.texture(t).is_some());
                    let key = MeshKey::Shape {
                        shape: mesh.shape,
                        uv_scale: textured.then(|| (scale * 100.0).round().as_ivec3().to_array()),
                        uv_offset: (mesh.texture_offset * 1000.0).round().as_ivec2().to_array(),
                        low,
                    };
                    let mut v = vec![(key, tex, mesh.color)];
                    if mesh.shape == Shape::Capsule && a.is_player() {
                        v.push((MeshKey::EyeBar, None, Color::rgb(0.04, 0.05, 0.07)));
                    }
                    v
                }
                Some(model) => {
                    let hash = model_hash(model, mesh, scale);
                    let cached = self.groups.entry(a.id).or_insert_with(|| (hash ^ 1, Vec::new()));
                    if cached.0 != hash {
                        *cached = (hash, model_groups(model, mesh));
                    }
                    cached
                        .1
                        .iter()
                        .enumerate()
                        .map(|(i, (tex, tint, _, _))| (MeshKey::Model { hash, group: i }, tex.clone(), *tint))
                        .collect()
                }
            }
            };
            let keys: Vec<MeshKey> = parts.iter().map(|p| p.0.clone()).collect();
            let current: Vec<MeshKey> = self.objects.get(&a.id).map(|v| v.iter().map(|p| p.0.clone()).collect()).unwrap_or_default();
            if current != keys {
                self.geometry_rev += 1;
                let mut old: Vec<Object3d> = self.objects.remove(&a.id).map(|v| v.into_iter().map(|p| p.1).collect()).unwrap_or_default();
                let cpus: Vec<td::CpuMesh> = if let Some(t) = a.terrain.as_ref() {
                    self.skins.remove(&a.id);
                    vec![terrain_mesh(t, a.transform.scale, mesh.texture_size)]
                } else {
                    match model_opt {
                    None => {
                        let shape = if low { &self.low_shapes[&mesh.shape] } else { &self.shapes[&mesh.shape] };
                        let textured = matches!(keys[0], MeshKey::Shape { uv_scale: Some(_), .. });
                        let mut v = vec![if textured { scaled_uvs(shape, scale, mesh.texture_offset) } else { shape.mesh.clone() }];
                        if keys.contains(&MeshKey::EyeBar) {
                            v.push(eye_bar_mesh());
                        }
                        v
                    }
                    Some(model) => {
                        let own = !texture_overridden(model, mesh);
                        let groups = self.groups.get(&a.id).map(|g| &g.1);
                        let made: Vec<(td::CpuMesh, Vec<u32>)> =
                            groups.into_iter().flatten().map(|(_, _, faces, _)| model_mesh(model, faces, scale, mesh.texture_offset, own)).collect();
                        if model.rig.as_ref().is_some_and(|r| !r.bones.is_empty()) {
                            let groups = made
                                .iter()
                                .map(|(c, s)| SkinGroup { src: s.clone(), normals: c.normals.clone().unwrap_or_default(), tangents: c.tangents.clone().unwrap_or_default() })
                                .collect();
                            self.skins.insert(a.id, SkinCache { key: 0, weights: Vec::new(), posed: false, groups });
                        } else {
                            self.skins.remove(&a.id);
                        }
                        made.into_iter().map(|(c, _)| c).collect()
                    }
                }
                };
                let built = cpus
                    .iter()
                    .map(|cpu| match old.pop() {
                        Some(gm) => td::Gm::new(td::Mesh::new(&ctx, cpu), gm.material),
                        None => td::Gm::new(
                            td::Mesh::new(&ctx, cpu),
                            Material::new(&ctx),
                        ),
                    })
                    .collect::<Vec<_>>();
                self.objects.insert(a.id, keys.into_iter().zip(built).collect());
            }
            let opac: Vec<f32> = match (model_opt.is_some() && a.terrain.is_none(), self.groups.get(&a.id)) {
                (true, Some((_, g))) => g.iter().map(|x| x.3).collect(),
                _ => Vec::new(),
            };
            let texs: Vec<Option<Rc<GpuTexture>>> =
                parts.iter().map(|(_, t, _)| t.as_deref().and_then(|t| self.texture(t))).collect();
            let m4 = td_mat(a.transform.matrix());
            for (pi, ((_, gm), ((_, _, tint), tex))) in self.objects.get_mut(&a.id).unwrap().iter_mut().zip(parts.iter().zip(texs)).enumerate() {
                gm.geometry.set_transformation(m4);
                set_material(&mut gm.material, mesh, *tint, tex.as_deref());
                if let Some(op) = opac.get(pi).copied().filter(|o| *o < 0.999) {
                    let a = (gm.material.albedo.a as f32 * op).round() as u8;
                    gm.material.albedo.a = a;
                    gm.material.is_transparent = true;
                    gm.material.render_states = td::RenderStates { write_mask: td::WriteMask::COLOR, blend: td::Blend::TRANSPARENCY, cull: td::Cull::None, ..Default::default() };
                }
                gm.material.glass = mesh.glass.clamp(0.0, 2.0);
                let strength = mesh.texture_strength.clamp(0.0, 1.0);
                gm.material.tex_mix = ((gm.material.albedo_texture.is_some() || gm.material.metallic_roughness_texture.is_some()) && strength < 0.999)
                    .then(|| [strength, mesh.roughness.clamp(0.02, 1.0), mesh.metallic.clamp(0.0, 1.0)]);
                gm.material.ssao = ao_tex.clone().filter(|_| !gm.material.is_transparent);
            }
            if let (Some(model), Some(sk)) = (mesh.model.as_ref(), self.skins.get_mut(&a.id)) {
                if let Some(rig) = model.rig.as_ref() {
                    let posed = !rig.hold && rig.is_posed();
                    if posed || sk.posed {
                        let key = rig_key(rig, model.points.len());
                        if sk.key != key || sk.weights.len() != model.points.len() {
                            sk.weights = rig.weights(&model.points);
                            sk.key = key;
                        }
                        let mats = if posed { rig.matrices() } else { vec![Mat4::IDENTITY; rig.bones.len()] };
                        let (pos, rot) = skin_points(&model.points, &sk.weights, &mats);
                        for ((_, gm), g) in self.objects.get_mut(&a.id).unwrap().iter_mut().zip(&sk.groups) {
                            if g.src.is_empty() || g.src.len() != gm.geometry.vertex_count() as usize {
                                continue;
                            }
                            let ps: Vec<td::Vec3> = g.src.iter().map(|&s| td_vec(pos[s as usize])).collect();
                            let _ = gm.geometry.set_positions(&ps);
                            if g.normals.len() == g.src.len() {
                                let ns: Vec<td::Vec3> = g
                                    .src
                                    .iter()
                                    .zip(&g.normals)
                                    .map(|(&s, n)| td_vec((rot[s as usize] * Vec3::new(n.x, n.y, n.z)).normalize_or_zero()))
                                    .collect();
                                let _ = gm.geometry.set_normals(&ns);
                            }
                            if g.tangents.len() == g.src.len() {
                                let ts: Vec<td::Vec4> = g
                                    .src
                                    .iter()
                                    .zip(&g.tangents)
                                    .map(|(&s, t)| {
                                        let v = (rot[s as usize] * Vec3::new(t.x, t.y, t.z)).normalize_or_zero();
                                        td::vec4(v.x, v.y, v.z, t.w)
                                    })
                                    .collect();
                                let _ = gm.geometry.set_tangents(&ts);
                            }
                        }
                        sk.posed = posed;
                        self.geometry_rev += 1;
                    }
                }
            }
            visible.push(a.id);
        }
        self.objects.retain(|id, _| world.actors.iter().any(|a| a.id == *id && a.mesh.is_some()));
        self.groups.retain(|id, _| self.objects.contains_key(id));
        self.skins.retain(|id, _| self.objects.contains_key(id));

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
        let mut hand_poses = self.hand_poses.clone();
        if let Some(me) = eyes.and_then(|id| world.get(id)) {
            hand_poses.extend(crate::vr::hand_blocks(me));
        }
        while self.hand_cubes.len() < hand_poses.len() {
            let cube = td::Gm::new(td::Mesh::new(&ctx, &self.shapes[&Shape::Cube].mesh), Material::new(&ctx));
            self.hand_cubes.push(cube);
        }
        for (gm, (m, c)) in self.hand_cubes.iter_mut().zip(&hand_poses) {
            gm.geometry.set_transformation(td_mat(*m));
            gm.material.albedo = srgba(*c);
            gm.material.metallic = 0.0;
            gm.material.roughness = 0.6;
            gm.material.ssao = ao_tex.clone();
        }
        let shown = hand_poses.len();
        let mut drawn: Vec<&Object3d> = visible.iter().flat_map(|id| self.objects[id].iter().map(|p| &p.1)).collect();
        drawn.extend(self.hand_cubes.iter().take(shown));
        let mut point_ids = Vec::new();
        let mut shadowed = 0;
        let mut sun_ids = Vec::new();
        for a in &world.actors {
            let Some(l) = &a.light else { continue };
            match l.kind {
                LightKind::Sun => {
                    let light = self.suns.entry(a.id).or_insert_with(crate::shadow::SunLight::new);
                    light.intensity = l.intensity;
                    light.color = srgba(l.color);
                    light.direction = td_vec(a.transform.forward());
                    if self.fast {
                    } else if l.shadows && !drawn.is_empty() {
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
                        let casters = drawn.iter().filter(|g| !g.material.is_transparent).map(|g| &g.geometry as &dyn td::Geometry);
                        light.update_shadows(&ctx, lighting.shadow_quality.resolution(), &view, bounds, casters);
                    } else {
                        light.clear_shadows();
                    }
                    sun_ids.push(a.id);
                }
                LightKind::Point => {
                    let range = l.range.max(0.1);
                    halos.push((a.transform.position, Vec3::new(to_linear(l.color.r), to_linear(l.color.g), to_linear(l.color.b)) * l.intensity, range));
                    let light = self.points.entry(a.id).or_insert_with(crate::shadow::PointLight::new);
                    light.intensity = l.intensity;
                    light.color = srgba(l.color);
                    light.position = td_vec(a.transform.position);
                    light.attenuation = td::vec3(1.0, 0.0, 25.0 / (range * range));
                    if self.fast {
                    } else if l.shadows && shadowed < 4 && !drawn.is_empty() {
                        let p = a.transform.position;
                        let reach = range * 1.5;
                        let casters: Vec<&Object3d> = drawn
                            .iter()
                            .filter(|g| !g.material.is_transparent)
                            .filter(move |g| {
                                let bb = td::Geometry::aabb(&g.geometry);
                                let (lo, hi) = (bb.min(), bb.max());
                                let q = Vec3::new(p.x.clamp(lo.x, hi.x), p.y.clamp(lo.y, hi.y), p.z.clamp(lo.z, hi.z));
                                let inside = q == p;
                                !inside && q.distance(p) < reach
                            })
                            .copied()
                            .collect();
                        let size = (lighting.shadow_quality.resolution() / 3).max(256);
                        let sig = {
                            let mut h = FastHash(0x9e37_79b9);
                            for v in [p.x, p.y, p.z, range, l.intensity] {
                                h.mix(v.to_bits() as u64);
                            }
                            h.mix(size as u64);
                            h.mix(self.geometry_rev);
                            for g in &casters {
                                let m = g.geometry.transformation();
                                for c in [m.x, m.y, m.z, m.w] {
                                    h.mix(((c.x.to_bits() as u64) << 32) | c.y.to_bits() as u64);
                                    h.mix(((c.z.to_bits() as u64) << 32) | c.w.to_bits() as u64);
                                }
                            }
                            h.0.max(1)
                        };
                        light.update_shadows(&ctx, size, range, sig, casters.iter().map(|g| &g.geometry as &dyn td::Geometry));
                        shadowed += 1;
                    } else {
                        light.clear_shadows();
                    }
                    point_ids.push(a.id);
                }
            }
        }
        self.suns.retain(|id, _| sun_ids.contains(id));
        self.points.retain(|id, _| point_ids.contains(id));
        let now = std::time::Instant::now();
        let edt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        if self.eye.is_none() {
            self.last_frame = now;
        }
        let mut live = Vec::new();
        for a in &world.actors {
            let Some(pc) = a.particles.as_ref() else { continue };
            if playing && (a.hidden_in_game || a.rt.pending_destroy || a.is_template()) {
                continue;
            }
            let mut list = if playing {
                crate::particles::sprites(pc, &a.transform, &a.rt.emitter)
            } else {
                let e = self.preview.entry(a.id).or_default();
                if self.eye.is_none() {
                    e.tick(pc, &a.transform, edt);
                }
                crate::particles::sprites(pc, &a.transform, e)
            };
            if list.is_empty() {
                continue;
            }
            list.sort_by(|x, y| y.pos.distance_squared(eye).total_cmp(&x.pos.distance_squared(eye)));
            let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
            let inst = td::Instances {
                transformations: list.iter().map(|s| td_mat(billboard(s.pos, s.size * 0.5, s.stretch, eye))).collect(),
                colors: Some(list.iter().map(|s| td::Srgba::new(to8(s.color[0]), to8(s.color[1]), to8(s.color[2]), to8(s.color[3]))).collect()),
                ..Default::default()
            };
            let states = td::RenderStates {
                write_mask: td::WriteMask::COLOR,
                blend: if pc.glow { td::Blend::ADD } else { td::Blend::TRANSPARENCY },
                cull: td::Cull::None,
                ..Default::default()
            };
            let dot = self.dot.clone();
            let gm = self.sparks.entry(a.id).or_insert_with(|| {
                td::Gm::new(
                    td::InstancedMesh::new(&ctx, &inst, &td::CpuMesh::square()),
                    td::ColorMaterial { color: td::Srgba::WHITE, texture: Some(dot), render_states: states, is_transparent: true },
                )
            });
            gm.geometry.set_instances(&inst);
            gm.material.render_states = states;
            live.push(a.id);
        }
        self.sparks.retain(|id, _| live.contains(id));
        self.preview.retain(|id, _| world.actors.iter().any(|a| a.id == *id && a.particles.is_some()));
        self.probes.retain(|id, _| world.actors.iter().any(|a| a.id == *id && a.probe.is_some()));
        let sky = self.sky.as_ref().unwrap();
        let mut lights: Vec<&dyn td::Light> = vec![&sky.ambient];
        for id in &sun_ids {
            lights.push(&self.suns[id]);
        }
        for id in &point_ids {
            lights.push(&self.points[id]);
        }

        let split = !liquids.is_empty();
        let mut objects: Vec<&dyn td::Object> = vec![&sky.skybox];
        objects.extend(drawn.iter().filter(|g| !split || !g.material.is_transparent).map(|g| *g as &dyn td::Object));
        let see_through: Vec<&dyn td::Object> = drawn.iter().filter(|g| split && g.material.is_transparent).map(|g| *g as &dyn td::Object).collect();
        objects.extend(self.sparks.values().filter(|_| !split).map(|g| g as &dyn td::Object));
        let mut see_through = see_through;
        see_through.extend(self.sparks.values().filter(|_| split).map(|g| g as &dyn td::Object));
        let probe = world
            .actors
            .iter()
            .filter(|a| a.probe.as_ref().is_some_and(|p| a.transform.position.distance(eye) <= p.radius) && !a.rt.pending_destroy)
            .min_by(|x, y| x.transform.position.distance(eye).total_cmp(&y.transform.position.distance(eye)));
        if let Some(pa) = probe {
            let pr = pa.probe.as_ref().unwrap();
            let mut h = FastHash(0x7f4a_7c15);
            for v in [pa.transform.position.x, pa.transform.position.y, pa.transform.position.z] {
                h.mix(v.to_bits() as u64);
            }
            h.mix(pr.resolution as u64);
            let key = h.0;
            let t = self.start.elapsed().as_secs_f32();
            let stale = match self.probes.get(&pa.id) {
                Some((k, at, _)) => *k != key || (pr.refresh > 0.0 && t - at > pr.refresh),
                None => true,
            };
            if stale && !self.fast {
                let c = s.sky_color;
                let skyl = Vec3::new(to_linear(c.r), to_linear(c.g), to_linear(c.b));
                let cube = capture_probe(&ctx, pa.transform.position, pr.resolution, &objects, &lights, skyl);
                let amb = td::AmbientLight::new_with_environment(&ctx, 1.0, td::Srgba::WHITE, &cube);
                self.probes.insert(pa.id, (key, t, amb));
            }
            if let Some((_, _, amb)) = self.probes.get_mut(&pa.id) {
                amb.intensity = sky.ambient.intensity;
                amb.color = sky.ambient.color;
            }
            if let Some((_, _, amb)) = self.probes.get(&pa.id) {
                lights[0] = amb;
            }
        }
        if grid {
            objects.push(&self.grid);
        }
        let eye_pos = { let p = mk(viewport).position(); Vec3::new(p.x, p.y, p.z) };
        let inside = inside_tint(world, eye_pos, playing, eyes, hide);
        let c = s.sky_color;
        if !lighting.post_processing || self.fast || self.quick {
            let camera = mk(viewport);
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
        let mut camera = mk(td::Viewport::new_at_origo(w, h));
        camera.tone_mapping = td::ToneMapping::None;
        camera.color_mapping = td::ColorMapping::None;
        {
            use td::SquareMatrix;
            let vp = camera.projection() * camera.view();
            let casters = drawn.iter().filter(|g| !g.material.is_transparent).map(|g| &g.geometry as &dyn td::Geometry);
            post.ambient_occlusion(&ctx, &camera, casters, &lighting, vp, vp.invert().unwrap_or(td::Mat4::identity()), eye_pos);
        }
        let skyl = Vec3::new(to_linear(c.r), to_linear(c.g), to_linear(c.b));
        post.scene().clear(td::ClearState::color_and_depth(skyl.x, skyl.y, skyl.z, 1.0, 1.0));
        post.scene().render(&camera, objects, &lights);
        use td::SquareMatrix;
        let vp = camera.projection() * camera.view();
        let frame = crate::post::Frame {
            view_proj: vp,
            sky: skyl,
            liquids,
            inv_view_proj: vp.invert().unwrap_or(td::Mat4::identity()),
            cam_pos: eye_pos,
            fov: cam.fov,
            sun,
            horizon: sky_at(skyl, Vec3::new(1.0, 0.02, 0.0).normalize()),
            inside,
            time: self.start.elapsed().as_secs_f32(),
            halos,
        };
        if split {
            post.liquid_pass(&camera, &lighting, &frame);
            post.over_target().render(&camera, see_through, &lights);
        }
        post.finish(&ctx, target, viewport, &camera, &lighting, &frame);
    }
}


fn inside_tint(world: &World, p: Vec3, playing: bool, eyes: Option<ActorId>, hide: Option<ActorId>) -> Option<crate::post::Inside> {
    let mut best: Option<crate::post::Inside> = None;
    for a in &world.actors {
        let Some(m) = &a.mesh else { continue };
        if m.inside_tint <= 0.0 || Some(a.id) == hide || Some(a.id) == eyes {
            continue;
        }
        if playing && (a.hidden_in_game || a.rt.pending_destroy || a.is_template()) {
            continue;
        }
        let inv = a.transform.matrix().inverse();
        let l = inv.transform_point3(p);
        let (inside, kind) = match (m.model.is_some(), m.shape) {
            (false, Shape::Cylinder) => (l.x * l.x + l.z * l.z <= 0.25 && l.y.abs() <= 0.5, 1),
            (false, Shape::Sphere) => (l.length() <= 0.5, 2),
            (false, Shape::Capsule) => (Vec3::new(l.x, (l.y.abs() - 0.5).max(0.0), l.z).length() <= 0.5, 0),
            _ => (l.abs().max_element() <= 0.5, 0),
        };
        if inside && best.as_ref().is_none_or(|b| m.inside_tint > b.amount) {
            let c = m.color;
            best = Some(crate::post::Inside {
                color: Vec3::new(to_linear(c.r), to_linear(c.g), to_linear(c.b)),
                amount: m.inside_tint.min(1.0),
                inv,
                shape: kind,
            });
        }
    }
    best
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

thread_local! {
    static SEGS: std::cell::Cell<u32> = const { std::cell::Cell::new(32) };
}

fn segs() -> u32 {
    SEGS.with(|s| s.get())
}
const CIRCUMFERENCE: f32 = std::f32::consts::PI;

fn ring(j: u32) -> (f32, f32) {
    let a = std::f32::consts::TAU * j as f32 / segs() as f32;
    (a.cos(), a.sin())
}

fn around(j: f32) -> f32 {
    j / segs() as f32 * CIRCUMFERENCE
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
    for j in 0..segs() {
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
    for j in 0..segs() {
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
    for j in 0..segs() {
        let (c0, s0) = ring(j);
        let (c1, s1) = ring(j + 1);
        let (cm, sm) = {
            let a = std::f32::consts::TAU * (j as f32 + 0.5) / segs() as f32;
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
    let rings = (segs() * 3 / 4).max(4) & !1;
    let mut m = MeshBuilder::default();
    let mut rows: Vec<Vec<u32>> = Vec::new();
    let mut add_row = |m: &mut MeshBuilder, i: u32, offset: f32| {
        let theta = std::f32::consts::PI * i as f32 / rings as f32;
        let (st, ct) = (theta.sin(), theta.cos());
        let v = theta * r + if offset < 0.0 { 2.0 * stretch } else { 0.0 };
        let row: Vec<u32> = (0..=segs())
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
        for j in 0..segs() as usize {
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

fn low_shape_mesh(shape: Shape) -> ShapeMesh {
    SEGS.with(|s| s.set(10));
    let m = shape_mesh(shape);
    SEGS.with(|s| s.set(32));
    m
}

fn soft_dot(ctx: &td::Context) -> td::Texture2DRef {
    let n = 64u32;
    let data: Vec<[u8; 4]> = (0..n * n)
        .map(|i| {
            let (x, y) = ((i % n) as f32 + 0.5, (i / n) as f32 + 0.5);
            let d = ((x / n as f32 - 0.5).powi(2) + (y / n as f32 - 0.5).powi(2)).sqrt() * 2.0;
            let a = (1.0 - d).clamp(0.0, 1.0);
            [255, 255, 255, (a * a * (3.0 - 2.0 * a) * 255.0) as u8]
        })
        .collect();
    let cpu = td::CpuTexture { data: td::TextureData::RgbaU8(data), width: n, height: n, ..Default::default() };
    td::Texture2DRef::from_cpu_texture(ctx, &cpu)
}

fn terrain_mesh(t: &crate::terrain::TerrainComponent, scale: Vec3, tile: f32) -> td::CpuMesh {
    let g = crate::terrain::grid(t, scale, tile);
    let mut mesh = td::CpuMesh {
        positions: td::Positions::F32(g.positions.iter().map(|p| td_vec(*p)).collect()),
        indices: td::Indices::U32(g.indices),
        normals: Some(g.normals.iter().map(|n| td_vec(*n)).collect()),
        uvs: Some(g.uvs.iter().map(|u| td::vec2(u.x, u.y)).collect()),
        ..Default::default()
    };
    mesh.compute_tangents();
    mesh
}

fn terrain_hash(t: &crate::terrain::TerrainComponent, scale: Vec3, tile: f32) -> u64 {
    let mut h = FastHash(0x51ed_270b);
    h.mix(t.resolution as u64);
    for v in &t.heights {
        h.mix(v.to_bits() as u64);
    }
    for v in [scale.x, scale.z, tile] {
        h.mix(v.to_bits() as u64);
    }
    h.0
}

fn capture_probe(ctx: &td::Context, pos: Vec3, size: u32, objects: &[&dyn td::Object], lights: &[&dyn td::Light], sky: Vec3) -> td::TextureCubeMap {
    let size = size.clamp(16, 1024);
    let cube = td::TextureCubeMap::new_empty::<[td::f16; 4]>(
        ctx,
        size,
        size,
        td::Interpolation::Linear,
        td::Interpolation::Linear,
        Some(td::Mipmap::default()),
        td::Wrapping::ClampToEdge,
        td::Wrapping::ClampToEdge,
        td::Wrapping::ClampToEdge,
    );
    let depth = td::DepthTexture2D::new::<f32>(ctx, size, size, td::Wrapping::ClampToEdge, td::Wrapping::ClampToEdge);
    use td::CubeMapSide as S;
    for side in [S::Right, S::Left, S::Top, S::Bottom, S::Front, S::Back] {
        let p = td_vec(pos);
        let mut cam = td::Camera::new_perspective(td::Viewport::new_at_origo(size, size), p, p + side.direction(), side.up(), td::degrees(90.0), 0.05, 2000.0);
        cam.tone_mapping = td::ToneMapping::None;
        cam.color_mapping = td::ColorMapping::None;
        td::RenderTarget::new(cube.as_color_target(&[side], None), depth.as_depth_target())
            .clear(td::ClearState::color_and_depth(sky.x, sky.y, sky.z, 1.0, 1.0))
            .render(&cam, objects.iter().copied(), lights);
    }
    cube
}

fn billboard(pos: Vec3, size: f32, stretch: Vec3, eye: Vec3) -> Mat4 {
    let to_eye = (eye - pos).normalize_or(Vec3::Z);
    let (right, up) = if stretch.length_squared() > 1e-8 {
        let up = stretch.normalize();
        let right = up.cross(to_eye).normalize_or(Vec3::X);
        (right * size, up * (size + stretch.length()))
    } else {
        let right = Vec3::Y.cross(to_eye).normalize_or(Vec3::X);
        (right * size, to_eye.cross(right) * size)
    };
    Mat4::from_cols(right.extend(0.0), up.extend(0.0), to_eye.extend(0.0), pos.extend(1.0))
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
    let opacity = if mesh.liquid > 0.0 { mesh.opacity.min(0.35) } else { mesh.opacity }.clamp(0.0, 1.0);
    m.albedo = srgba(tint);
    m.is_transparent = opacity < 0.999;
    if m.is_transparent {
        m.albedo.a = (opacity * 255.0).round() as u8;
        m.render_states = td::RenderStates { write_mask: td::WriteMask::COLOR, blend: td::Blend::TRANSPARENCY, cull: td::Cull::None, ..Default::default() };
    } else {
        m.render_states = td::RenderStates::default();
    }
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
    let strength = mesh.texture_strength.clamp(0.0, 1.0);
    m.normal_scale = strength;
    m.metallic_roughness_texture = t.orm.clone();
    if t.has_occlusion {
        m.occlusion_texture = t.orm.clone();
        m.occlusion_strength = strength;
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

fn texture_overridden(model: &crate::model::Model, mesh: &MeshComponent) -> bool {
    mesh.texture.as_ref().is_some_and(|t| !t.trim().is_empty())
        && model.faces.first().is_some_and(|first| first.texture.is_some() && model.faces.iter().all(|f| f.texture == first.texture))
}

struct SkinGroup {
    src: Vec<u32>,
    normals: Vec<td::Vec3>,
    tangents: Vec<td::Vec4>,
}

struct SkinCache {
    key: u64,
    weights: Vec<Vec<(usize, f32)>>,
    posed: bool,
    groups: Vec<SkinGroup>,
}

fn rig_key(rig: &crate::rig::Rig, points: usize) -> u64 {
    let mut h = FastHash(points as u64);
    h.mix(rig.falloff.to_bits() as u64);
    h.mix(rig.skin.len() as u64);
    for b in &rig.bones {
        h.mix(b.parent.map_or(u64::MAX, |p| p as u64));
        for v in [b.head, b.tail] {
            h.mix(((v.x.to_bits() as u64) << 32) | v.y.to_bits() as u64);
            h.mix(v.z.to_bits() as u64);
        }
        h.mix(b.reach.to_bits() as u64);
    }
    h.0
}

fn skin_points(points: &[Vec3], weights: &[Vec<(usize, f32)>], mats: &[Mat4]) -> (Vec<Vec3>, Vec<Mat3>) {
    let mut pos = Vec::with_capacity(points.len());
    let mut rot = Vec::with_capacity(points.len());
    for (p, ws) in points.iter().zip(weights) {
        if ws.is_empty() {
            pos.push(*p);
            rot.push(Mat3::IDENTITY);
            continue;
        }
        let mut m = Mat4::ZERO;
        for &(b, w) in ws {
            if let Some(bm) = mats.get(b) {
                m += *bm * w;
            }
        }
        pos.push(m.transform_point3(*p));
        rot.push(Mat3::from_mat4(m));
    }
    (pos, rot)
}

type ModelGroups = Vec<(Option<String>, Color, Vec<usize>, f32)>;

fn model_groups(model: &crate::model::Model, mesh: &MeshComponent) -> ModelGroups {
    let mut groups: ModelGroups = Vec::new();
    let overridden = texture_overridden(model, mesh);
    for (i, f) in model.faces.iter().enumerate() {
        let own = if overridden { None } else { f.texture.clone() };
        let tex = own.or_else(|| mesh.texture.clone()).filter(|t| !t.trim().is_empty());
        let tint = f.color.unwrap_or(mesh.color);
        let op = f.opacity.unwrap_or(1.0).clamp(0.0, 1.0);
        match groups.iter_mut().find(|g| g.0 == tex && g.1 == tint && (g.3 - op).abs() < 1e-3) {
            Some(g) => g.2.push(i),
            None => groups.push((tex, tint, vec![i], op)),
        }
    }
    groups
}

struct FastHash(u64);

impl FastHash {
    fn mix(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl std::hash::Hasher for FastHash {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            self.mix(u64::from_le_bytes(c.try_into().unwrap()));
        }
        let rest = chunks.remainder();
        if !rest.is_empty() {
            let mut b = [0u8; 8];
            b[..rest.len()].copy_from_slice(rest);
            self.mix(u64::from_le_bytes(b));
        }
    }
    fn write_u8(&mut self, i: u8) {
        self.mix(i as u64);
    }
    fn write_u32(&mut self, i: u32) {
        self.mix(i as u64);
    }
    fn write_u64(&mut self, i: u64) {
        self.mix(i);
    }
    fn write_usize(&mut self, i: usize) {
        self.mix(i as u64);
    }
}

fn model_hash(model: &crate::model::Model, mesh: &MeshComponent, uv_scale: Vec3) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = FastHash(0);
    for p in &model.points {
        h.mix(((p.x.to_bits() as u64) << 32) | p.y.to_bits() as u64);
        h.mix(p.z.to_bits() as u64);
    }
    for f in &model.faces {
        f.v.hash(&mut h);
        f.texture.hash(&mut h);
        f.color.map(|c| c.to_u8()).hash(&mut h);
        f.opacity.map(|o| (o * 1000.0) as i32).hash(&mut h);
        f.uv_offset.map(|o| (o * 1000.0).round().as_ivec2().to_array()).hash(&mut h);
        if let Some(u) = &f.uv {
            for p in u {
                h.mix(((p.x.to_bits() as u64) << 32) | p.y.to_bits() as u64);
            }
        }
    }
    model.smooth.to_bits().hash(&mut h);
    mesh.texture.hash(&mut h);
    mesh.color.to_u8().hash(&mut h);
    (mesh.texture_offset * 1000.0).round().as_ivec2().to_array().hash(&mut h);
    (uv_scale * 100.0).round().as_ivec3().to_array().hash(&mut h);
    h.finish()
}

fn model_mesh(model: &crate::model::Model, faces: &[usize], uv_scale: Vec3, offset: Vec2, own_uv: bool) -> (td::CpuMesh, Vec<u32>) {
    let mut m = MeshBuilder::default();
    let mut src: Vec<u32> = Vec::new();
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
        let own = model.faces[f].uv.as_ref().filter(|u| own_uv && u.len() == v.len());
        for k in 1..v.len().saturating_sub(1) {
            let idx = [0, k, k + 1].map(|c| {
                let p = model.points[v[c] as usize];
                let normal = corner.get(c).copied().unwrap_or(n);
                let t = own.map(|u| u[c] + off).unwrap_or_else(|| uv(p));
                src.push(v[c]);
                m.vert_uv(p, normal, t, [Ax::X, Ax::X])
            });
            m.tri(idx[0], idx[1], idx[2]);
        }
    }
    if m.pos.is_empty() {
        let z = m.vert(Vec3::ZERO, Vec3::Y);
        m.tri(z, z, z);
        src.clear();
    }
    (m.build().mesh, src)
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
        let base = model_mesh(&model, &all, Vec3::ONE, Vec2::ZERO, true).0.uvs.unwrap();
        let moved = model_mesh(&model, &all, Vec3::ONE, Vec2::new(0.0, 0.1), true).0.uvs.unwrap();
        let n0 = model.triangles(0).count() * 3;
        for (i, (a, b)) in base.iter().zip(moved.iter()).enumerate() {
            let expect = if i < n0 { 0.0 } else { 0.1 };
            assert!((b.y - a.y - expect).abs() < 1e-5, "vertex {i}");
        }
    }
}

fn eye_bar_mesh() -> td::CpuMesh {
    let (y0, y1, ri, ro, half) = (0.18f32, 0.36f32, 0.46f32, 0.535f32, 0.95f32);
    let steps = 14;
    let dir = |t: f32| {
        let a = -half + 2.0 * half * t;
        Vec3::new(a.sin(), 0.0, -a.cos())
    };
    let mut m = MeshBuilder::default();
    for i in 0..steps {
        let (d0, d1) = (dir(i as f32 / steps as f32), dir((i + 1) as f32 / steps as f32));
        let a = m.vert(d0 * ro + Vec3::Y * y0, d0);
        let b = m.vert(d1 * ro + Vec3::Y * y0, d1);
        let c = m.vert(d1 * ro + Vec3::Y * y1, d1);
        let d = m.vert(d0 * ro + Vec3::Y * y1, d0);
        m.quad([a, b, c, d], (d0 + d1) * 0.5);
        for (y, n) in [(y1, Vec3::Y), (y0, Vec3::NEG_Y)] {
            let a = m.vert(d0 * ri + Vec3::Y * y, n);
            let b = m.vert(d1 * ri + Vec3::Y * y, n);
            let c = m.vert(d1 * ro + Vec3::Y * y, n);
            let d = m.vert(d0 * ro + Vec3::Y * y, n);
            m.quad([a, b, c, d], n);
        }
    }
    for (t, side) in [(0.0f32, -1.0f32), (1.0, 1.0)] {
        let d = dir(t);
        let n = Vec3::new(-d.z, 0.0, d.x) * side;
        let a = m.vert(d * ri + Vec3::Y * y0, n);
        let b = m.vert(d * ro + Vec3::Y * y0, n);
        let c = m.vert(d * ro + Vec3::Y * y1, n);
        let e = m.vert(d * ri + Vec3::Y * y1, n);
        m.quad([a, b, c, e], n);
    }
    m.build().mesh
}
