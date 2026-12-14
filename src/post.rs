
use three_d as td;

use crate::math::*;
use crate::world::{Lighting, ToneMapping};

pub(crate) struct Post {
    size: (u32, u32),
    samples: u32,
    scene: td::RenderTargetMultisample<[td::f16; 4], f32>,
    color: td::Texture2D,
    color2: td::Texture2D,
    liquid_done: bool,
    depth: td::DepthTexture2D,
    bloom: [td::Texture2D; 2],
    bloom_size: (u32, u32),
    pre_depth: td::DepthTexture2D,
    ao_raw: td::Texture2D,
    ao_tmp: td::Texture2D,
    ao: std::sync::Arc<td::Texture2D>,
    ssao_done: bool,
    gi: [td::Texture2D; 2],
}

pub(crate) struct Inside {
    pub color: Vec3,
    pub amount: f32,
    pub inv: Mat4,
    pub shape: i32,
}

pub(crate) struct Liquid {
    pub inv: Mat4,
    pub shape: i32,
    pub color: Vec3,
    pub density: f32,
}

pub(crate) struct Frame {
    pub view_proj: td::Mat4,
    pub sky: Vec3,
    pub liquids: Vec<Liquid>,
    pub inv_view_proj: td::Mat4,
    pub cam_pos: Vec3,
    pub fov: f32,
    pub sun: Option<(Vec3, Vec3)>,
    pub horizon: Vec3,
    pub inside: Option<Inside>,
    pub time: f32,
    pub halos: Vec<(Vec3, Vec3, f32)>,
}

fn tex(ctx: &td::Context, w: u32, h: u32) -> td::Texture2D {
    td::Texture2D::new_empty::<[td::f16; 4]>(
        ctx,
        w,
        h,
        td::Interpolation::Linear,
        td::Interpolation::Linear,
        None,
        td::Wrapping::ClampToEdge,
        td::Wrapping::ClampToEdge,
    )
}

impl Post {
    pub fn new(ctx: &td::Context, w: u32, h: u32, samples: u32) -> Self {
        let bw = (w / 2).max(1);
        let bh = (h / 2).max(1);
        Self {
            size: (w, h),
            samples,
            scene: td::RenderTargetMultisample::new(ctx, w, h, samples),
            color: tex(ctx, w, h),
            color2: tex(ctx, w, h),
            liquid_done: false,
            depth: td::DepthTexture2D::new::<f32>(ctx, w, h, td::Wrapping::ClampToEdge, td::Wrapping::ClampToEdge),
            bloom: [tex(ctx, bw, bh), tex(ctx, bw, bh)],
            bloom_size: (bw, bh),
            pre_depth: td::DepthTexture2D::new::<f32>(ctx, w, h, td::Wrapping::ClampToEdge, td::Wrapping::ClampToEdge),
            ao_raw: tex(ctx, w, h),
            ao_tmp: tex(ctx, w, h),
            ao: std::sync::Arc::new(tex(ctx, w, h)),
            ssao_done: false,
            gi: [tex(ctx, bw, bh), tex(ctx, bw, bh)],
        }
    }

    pub fn fits(&self, w: u32, h: u32, samples: u32) -> bool {
        self.size == (w, h) && self.samples == samples
    }

    pub fn scene(&self) -> &td::RenderTargetMultisample<[td::f16; 4], f32> {
        &self.scene
    }

    pub fn liquid_pass(&mut self, camera: &td::Camera, l: &Lighting, f: &Frame) {
        self.scene.resolve_color_to(&self.color.as_color_target(None));
        self.scene.resolve_depth_to(&self.depth.as_depth_target());
        self.liquid_done = true;
        let n = f.liquids.len().min(4);
        let mut inv = [td::Mat4::from([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]); 4];
        let mut shape = [0i32; 4];
        let mut tint = [td::vec3(1.0, 1.0, 1.0); 4];
        let mut density = [0.0f32; 4];
        for (i, q) in f.liquids.iter().take(4).enumerate() {
            inv[i] = td::Mat4::from(q.inv.to_cols_array_2d());
            shape[i] = q.shape;
            tint[i] = td::vec3(q.color.x, q.color.y, q.color.z);
            density[i] = q.density.max(0.0);
        }
        let (to_sun, sun_col) = f.sun.unwrap_or((Vec3::Y, Vec3::ZERO));
        let ambient = l.exposure.max(0.05);
        let size = self.size;
        let color = &self.color;
        let depth = &self.depth;
        let set = |p: &td::Program| {
            p.use_texture("sceneTex", color);
            p.use_depth_texture("depthTex", depth);
            p.use_uniform("invViewProj", f.inv_view_proj);
            p.use_uniform("viewProj", f.view_proj);
            p.use_uniform("camPos", td::vec3(f.cam_pos.x, f.cam_pos.y, f.cam_pos.z));
            p.use_uniform("time", f.time);
            p.use_uniform("texel", td::vec2(1.0 / size.0 as f32, 1.0 / size.1 as f32));
            p.use_uniform("toSun", td::vec3(to_sun.x, to_sun.y, to_sun.z));
            p.use_uniform("sunColor", td::vec3(sun_col.x, sun_col.y, sun_col.z));
            p.use_uniform("skyCol", td::vec3(f.sky.x, f.sky.y, f.sky.z));
            p.use_uniform("horizonCol", td::vec3(f.horizon.x, f.horizon.y, f.horizon.z));
            p.use_uniform("lightLevel", ambient);
            p.use_uniform("liqCount", n as i32);
            p.use_uniform_array("liqInv", &inv);
            p.use_uniform_array("liqShape", &shape);
            p.use_uniform_array("liqColor", &tint);
            p.use_uniform_array("liqDensity", &density);
        };
        let pass = Pass { id: 0x4103, src: LIQUID, set: &set };
        let mut cam = camera.clone();
        cam.set_viewport(td::Viewport::new_at_origo(size.0, size.1));
        self.color2.as_color_target(None).apply_screen_effect(&pass, &cam, &[], None, None);
    }

    pub fn over_target(&self) -> td::RenderTarget<'_> {
        td::RenderTarget::new(self.color2.as_color_target(None), self.depth.as_depth_target())
    }

    pub fn ao_texture(&self) -> std::sync::Arc<td::Texture2D> {
        self.ao.clone()
    }

    pub fn ambient_occlusion<'a>(
        &mut self,
        ctx: &td::Context,
        camera: &td::Camera,
        casters: impl Iterator<Item = &'a dyn td::Geometry>,
        l: &Lighting,
        view_proj: td::Mat4,
        inv_view_proj: td::Mat4,
        cam_pos: Vec3,
    ) {
        let size = self.size;
        let mut cam = camera.clone();
        cam.set_viewport(td::Viewport::new_at_origo(size.0, size.1));
        if l.ambient_occlusion <= 0.001 {
            self.ao.as_color_target(None).clear(td::ClearState::color(1.0, 1.0, 1.0, 1.0));
            return;
        }
        self.ssao_done = true;
        let depth_material = td::DepthMaterial {
            render_states: td::RenderStates { write_mask: td::WriteMask::DEPTH, ..Default::default() },
            ..Default::default()
        };
        let _ = self.pre_depth.as_depth_target().clear(td::ClearState::default()).write::<td::RendererError>(|| {
            for g in casters {
                td::render_with_material(ctx, &cam, g, &depth_material, &[])?;
            }
            Ok(())
        });
        let texel = td::vec2(1.0 / size.0 as f32, 1.0 / size.1 as f32);
        let depth = &self.pre_depth;
        let strength = l.ambient_occlusion.clamp(0.0, 2.0);
        let radius = l.ao_radius.max(0.05);
        let set = |p: &td::Program| {
            p.use_depth_texture("depthTex", depth);
            p.use_uniform("invViewProj", inv_view_proj);
            p.use_uniform("viewProj", view_proj);
            p.use_uniform("camPos", td::vec3(cam_pos.x, cam_pos.y, cam_pos.z));
            p.use_uniform("texel", texel);
            p.use_uniform("radius", radius);
            p.use_uniform("strength", strength);
        };
        let src = format!("{SCREEN_GEOM}{SSAO_MAIN}");
        let pass = Pass { id: 0x4104, src: &src, set: &set };
        self.ao_raw.as_color_target(None).apply_screen_effect(&pass, &cam, &[], None, None);
        for (from, to, dir) in [(0usize, 1usize, td::vec2(texel.x, 0.0)), (1, 2, td::vec2(0.0, texel.y))] {
            let src_tex: &td::Texture2D = if from == 0 { &self.ao_raw } else { &self.ao_tmp };
            let blur = Pass {
                id: 0x4105,
                src: AO_BLUR,
                set: &|p: &td::Program| {
                    p.use_texture("srcTex", src_tex);
                    p.use_uniform("stepUv", dir);
                },
            };
            let out: &td::Texture2D = if to == 1 { &self.ao_tmp } else { &self.ao };
            out.as_color_target(None).apply_screen_effect(&blur, &cam, &[], None, None);
        }
    }

    pub fn finish(&mut self, ctx: &td::Context, target: &td::RenderTarget, viewport: td::Viewport, camera: &td::Camera, l: &Lighting, f: &Frame) {
        let liquid = std::mem::take(&mut self.liquid_done);
        if !liquid {
            self.scene.resolve_color_to(&self.color.as_color_target(None));
            self.scene.resolve_depth_to(&self.depth.as_depth_target());
        }

        let ssao = std::mem::take(&mut self.ssao_done);
        let bounce = l.bounce_light.clamp(0.0, 2.0);
        if bounce > 0.001 {
            let (bw, bh) = self.bloom_size;
            let mut half_cam = camera.clone();
            half_cam.set_viewport(td::Viewport::new_at_origo(bw, bh));
            let color = if liquid { &self.color2 } else { &self.color };
            let depth = &self.depth;
            let texel = td::vec2(1.0 / self.size.0 as f32, 1.0 / self.size.1 as f32);
            let radius = (l.ao_radius * 2.5).max(0.5);
            let set = |p: &td::Program| {
                p.use_texture("sceneTex", color);
                p.use_depth_texture("depthTex", depth);
                p.use_uniform("invViewProj", f.inv_view_proj);
                p.use_uniform("viewProj", f.view_proj);
                p.use_uniform("camPos", td::vec3(f.cam_pos.x, f.cam_pos.y, f.cam_pos.z));
                p.use_uniform("texel", texel);
                p.use_uniform("radius", radius);
            };
            let src = format!("{SCREEN_GEOM}{BOUNCE_MAIN}");
            let pass = Pass { id: 0x4106, src: &src, set: &set };
            self.gi[0].as_color_target(None).apply_screen_effect(&pass, &half_cam, &[], None, None);
            let btexel = td::vec2(1.0 / bw as f32, 1.0 / bh as f32);
            for spread in [1.0f32, 2.5] {
                for (from, to, dir) in [(0usize, 1usize, td::vec2(1.0, 0.0)), (1, 0, td::vec2(0.0, 1.0))] {
                    let src_tex = &self.gi[from];
                    let step = td::vec2(dir.x * btexel.x * spread, dir.y * btexel.y * spread);
                    let blur = Pass {
                        id: 0x4101,
                        src: BLUR,
                        set: &|p: &td::Program| {
                            p.use_texture("srcTex", src_tex);
                            p.use_uniform("stepUv", step);
                        },
                    };
                    self.gi[to].as_color_target(None).apply_screen_effect(&blur, &half_cam, &[], None, None);
                }
            }
        }
        let mut halo_pos = [td::vec3(0.0, 0.0, 0.0); 8];
        let mut halo_col = [td::vec3(0.0, 0.0, 0.0); 8];
        let mut halo_range = [1.0f32; 8];
        for (i, (p, c, r)) in f.halos.iter().take(8).enumerate() {
            halo_pos[i] = td::vec3(p.x, p.y, p.z);
            halo_col[i] = td::vec3(c.x, c.y, c.z);
            halo_range[i] = r.max(0.1);
        }
        let halo_count = f.halos.len().min(8) as i32;
        let halo_strength = l.light_halos.clamp(0.0, 2.0);

        let bloom_on = l.bloom > 0.001;
        if bloom_on {
            let (bw, bh) = self.bloom_size;
            let mut half_cam = camera.clone();
            half_cam.set_viewport(td::Viewport::new_at_origo(bw, bh));
            let texel = td::vec2(1.0 / self.size.0 as f32, 1.0 / self.size.1 as f32);
            let color = if liquid { &self.color2 } else { &self.color };
            let threshold = l.bloom_threshold.max(0.0);
            let bright = Pass {
                id: 0x4100,
                src: BRIGHT,
                set: &|p: &td::Program| {
                    p.use_texture("sceneTex", color);
                    p.use_uniform("texel", texel);
                    p.use_uniform("threshold", threshold);
                },
            };
            self.bloom[0].as_color_target(None).apply_screen_effect(&bright, &half_cam, &[], None, None);
            let btexel = td::vec2(1.0 / bw as f32, 1.0 / bh as f32);
            for spread in [1.0f32, 2.0, 4.0] {
                for (from, to, dir) in [(0usize, 1usize, td::vec2(1.0, 0.0)), (1, 0, td::vec2(0.0, 1.0))] {
                    let src_tex = &self.bloom[from];
                    let step = td::vec2(dir.x * btexel.x * spread, dir.y * btexel.y * spread);
                    let blur = Pass {
                        id: 0x4101,
                        src: BLUR,
                        set: &|p: &td::Program| {
                            p.use_texture("srcTex", src_tex);
                            p.use_uniform("stepUv", step);
                        },
                    };
                    self.bloom[to].as_color_target(None).apply_screen_effect(&blur, &half_cam, &[], None, None);
                }
            }
        }

        let mut final_cam = camera.clone();
        final_cam.set_viewport(viewport);
        let tone = match l.tone_mapping {
            ToneMapping::Aces => td::ToneMapping::Aces,
            ToneMapping::Filmic => td::ToneMapping::Filmic,
            ToneMapping::Reinhard => td::ToneMapping::Reinhard,
            ToneMapping::Off => td::ToneMapping::None,
        };
        let fog_color = match l.fog_color {
            Some(c) => Vec3::new(c.r, c.g, c.b).powf(2.2),
            None => f.horizon,
        };
        let (to_sun, sun_col) = f.sun.unwrap_or((Vec3::Y, Vec3::ZERO));
        let (inside_col, inside_amt, inside_inv, inside_shape) = match &f.inside {
            Some(i) => (i.color, i.amount, td::Mat4::from(i.inv.to_cols_array_2d()), i.shape),
            None => (Vec3::ONE, 0.0, td::Mat4::from([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]), 0),
        };
        let proj_scale = 0.5 / (f.fov.to_radians() * 0.5).tan();
        let color = if liquid { &self.color2 } else { &self.color };
        let depth = &self.depth;
        let gi = &self.gi[0];
        let bloom = &self.bloom[0];
        let size = self.size;
        let set = |p: &td::Program| {
            p.use_texture("sceneTex", color);
            p.use_depth_texture("depthTex", depth);
            p.use_texture("bloomTex", bloom);
            p.use_uniform("invViewProj", f.inv_view_proj);
            p.use_uniform("camPos", td::vec3(f.cam_pos.x, f.cam_pos.y, f.cam_pos.z));
            p.use_uniform("texel", td::vec2(1.0 / size.0 as f32, 1.0 / size.1 as f32));
            p.use_uniform("aspect", size.0 as f32 / size.1.max(1) as f32);
            p.use_uniform("projScale", proj_scale);
            p.use_uniform("exposure", l.exposure.max(0.0));
            p.use_uniform("bloomStrength", if bloom_on { l.bloom } else { 0.0 });
            p.use_uniform("aoStrength", if ssao { 0.0 } else { l.ambient_occlusion.clamp(0.0, 2.0) });
            p.use_texture("giTex", gi);
            p.use_uniform("giStrength", bounce);
            p.use_uniform("haloCount", halo_count);
            p.use_uniform_array("haloPos", &halo_pos);
            p.use_uniform_array("haloCol", &halo_col);
            p.use_uniform_array("haloRange", &halo_range);
            p.use_uniform("haloStrength", halo_strength);
            p.use_uniform("aoRadius", l.ao_radius.max(0.05));
            p.use_uniform("fogDensity", l.fog_density.max(0.0));
            p.use_uniform("fogHeight", l.fog_height.max(0.5));
            p.use_uniform("fogColor", td::vec3(fog_color.x, fog_color.y, fog_color.z));
            p.use_uniform("toSun", td::vec3(to_sun.x, to_sun.y, to_sun.z));
            p.use_uniform("sunColor", td::vec3(sun_col.x, sun_col.y, sun_col.z));
            p.use_uniform("vignette", l.vignette.clamp(0.0, 1.0));
            p.use_uniform("insideColor", td::vec3(inside_col.x, inside_col.y, inside_col.z));
            p.use_uniform("insideAmount", inside_amt);
            p.use_uniform("insideInv", inside_inv);
            p.use_uniform("insideShape", inside_shape);
            p.use_uniform("time", f.time);
            tone.use_uniforms(p);
            td::ColorMapping::ComputeToSrgb.use_uniforms(p);
        };
        let src = composite_source();
        let pass = Pass { id: 0x4102, src: &src, set: &set };
        let _ = ctx;
        target.apply_screen_effect_partially(viewport.into(), &pass, &final_cam, &[], None, None);
    }
}

struct Pass<'a> {
    id: u16,
    src: &'a str,
    set: &'a dyn Fn(&td::Program),
}

impl td::Effect for Pass<'_> {
    fn fragment_shader_source(&self, _: &[&dyn td::Light], _: Option<td::ColorTexture>, _: Option<td::DepthTexture>) -> String {
        format!("in vec2 uvs;\nlayout (location = 0) out vec4 outColor;\n{}", self.src)
    }

    fn id(&self, _: Option<td::ColorTexture>, _: Option<td::DepthTexture>) -> td::EffectMaterialId {
        td::EffectMaterialId(self.id)
    }

    fn use_uniforms(&self, program: &td::Program, _: &dyn td::Viewer, _: &[&dyn td::Light], _: Option<td::ColorTexture>, _: Option<td::DepthTexture>) {
        (self.set)(program);
    }

    fn render_states(&self) -> td::RenderStates {
        td::RenderStates {
            depth_test: td::DepthTest::Always,
            write_mask: td::WriteMask::COLOR,
            cull: td::Cull::None,
            blend: td::Blend::Disabled,
        }
    }
}

const LIQUID: &str = "
uniform sampler2D sceneTex;
uniform sampler2D depthTex;
uniform mat4 invViewProj;
uniform mat4 viewProj;
uniform vec3 camPos;
uniform float time;
uniform vec2 texel;
uniform vec3 toSun;
uniform vec3 sunColor;
uniform vec3 skyCol;
uniform vec3 horizonCol;
uniform float lightLevel;
uniform int liqCount;
uniform mat4 liqInv[4];
uniform int liqShape[4];
uniform vec3 liqColor[4];
uniform float liqDensity[4];

vec3 world_at(vec2 uv) {
    float d = texture(depthTex, uv).x;
    vec4 p = invViewProj * vec4(uv * 2.0 - 1.0, d * 2.0 - 1.0, 1.0);
    return p.xyz / p.w;
}

float hash1(vec3 p) {
    p = fract(p * vec3(443.897, 441.423, 437.195));
    p += dot(p, p.yzx + 19.19);
    return fract((p.x + p.y) * p.z);
}

float caustic(vec2 q, float t) {
    float v = 0.0;
    v += sin(dot(q, vec2(0.94, 0.34)) * 3.1 + t * 1.3 + sin(q.y * 1.7 + t * 0.7) * 1.2);
    v += sin(dot(q, vec2(-0.5, 0.87)) * 2.7 - t * 1.1 + sin(q.x * 1.9 - t * 0.9) * 1.2);
    v += sin(dot(q, vec2(-0.44, -0.9)) * 3.4 + t * 0.9 + sin((q.x + q.y) * 1.3 + t * 0.5) * 1.2);
    return pow(clamp(1.0 - abs(v) / 3.0, 0.0, 1.0), 8.0);
}

vec2 ripple(vec2 q, float t) {
    vec2 g = vec2(0.0);
    g += vec2(0.8, 0.6) * cos(dot(q, vec2(0.8, 0.6)) * 9.0 + t * 2.1) * 0.5;
    g += vec2(-0.5, 0.86) * cos(dot(q, vec2(-0.5, 0.86)) * 13.0 - t * 2.7) * 0.35;
    g += vec2(0.3, -0.95) * cos(dot(q, vec2(0.3, -0.95)) * 21.0 + t * 3.4) * 0.2;
    g += vec2(-0.9, -0.4) * cos(dot(q, vec2(-0.9, -0.4)) * 34.0 - t * 4.1) * 0.12;
    return g;
}

bool hit_shape(int s, vec3 o, vec3 d, out float t0, out float t1, out vec3 n0, out vec3 n1) {
    vec3 sg = step(0.0, d) * 2.0 - 1.0;
    vec3 dd = sg * max(abs(d), vec3(1e-7));
    vec3 ta = (-sg * 0.5 - o) / dd;
    vec3 tb = (sg * 0.5 - o) / dd;
    if (s == 1) {
        float ya = ta.y;
        float yb = tb.y;
        float a = d.x * d.x + d.z * d.z;
        float b = o.x * d.x + o.z * d.z;
        float c = o.x * o.x + o.z * o.z - 0.25;
        float ra = -1e9;
        float rb = 1e9;
        if (a > 1e-10) {
            float disc = b * b - a * c;
            if (disc < 0.0) return false;
            float sq = sqrt(disc);
            ra = (-b - sq) / a;
            rb = (-b + sq) / a;
        } else if (c > 0.0) {
            return false;
        }
        t0 = max(ra, ya);
        t1 = min(rb, yb);
        vec3 pa = o + d * ra;
        vec3 pb = o + d * rb;
        n0 = ra > ya ? normalize(vec3(pa.x, 0.0, pa.z)) : vec3(0.0, -sg.y, 0.0);
        n1 = rb < yb ? normalize(vec3(pb.x, 0.0, pb.z)) : vec3(0.0, sg.y, 0.0);
    } else if (s == 2) {
        float a = dot(d, d);
        float b = dot(o, d);
        float c = dot(o, o) - 0.25;
        float disc = b * b - a * c;
        if (disc < 0.0) return false;
        float sq = sqrt(disc);
        t0 = (-b - sq) / a;
        t1 = (-b + sq) / a;
        n0 = normalize(o + d * t0);
        n1 = normalize(o + d * t1);
    } else {
        t0 = max(ta.x, max(ta.y, ta.z));
        t1 = min(tb.x, min(tb.y, tb.z));
        n0 = ta.x >= ta.y && ta.x >= ta.z ? vec3(-sg.x, 0.0, 0.0) : (ta.y >= ta.z ? vec3(0.0, -sg.y, 0.0) : vec3(0.0, 0.0, -sg.z));
        n1 = tb.x <= tb.y && tb.x <= tb.z ? vec3(sg.x, 0.0, 0.0) : (tb.y <= tb.z ? vec3(0.0, sg.y, 0.0) : vec3(0.0, 0.0, sg.z));
    }
    return t1 > max(t0, 0.0);
}

vec3 sky_dir(vec3 r) {
    vec3 c = r.y >= 0.0 ? mix(horizonCol, skyCol, pow(clamp(r.y, 0.0, 1.0), 0.6)) : mix(horizonCol, horizonCol * 0.4, clamp(-r.y * 5.0, 0.0, 1.0));
    float s = max(dot(r, toSun), 0.0);
    return c + sunColor * (pow(s, 900.0) * 30.0 + pow(s, 60.0) * 0.4);
}

vec2 project(vec3 q) {
    vec4 c = viewProj * vec4(q, 1.0);
    return c.xy / max(c.w, 1e-4) * 0.5 + 0.5;
}

void main() {
    vec3 base = texture(sceneTex, uvs).rgb;
    float depth = texture(depthTex, uvs).x;
    bool sky = depth >= 0.99999;
    vec3 p = world_at(uvs);
    vec3 d = normalize(p - camPos);
    float sd = sky ? 1e5 : length(p - camPos);

    int k = -1;
    float best = 1e9;
    float t0 = 0.0;
    float t1 = 0.0;
    vec3 ln0 = vec3(0.0);
    vec3 ln1 = vec3(0.0);
    for (int i = 0; i < 4; i++) {
        if (i >= liqCount) break;
        vec3 o = (liqInv[i] * vec4(camPos, 1.0)).xyz;
        vec3 ld = (liqInv[i] * vec4(d, 0.0)).xyz;
        float a0; float a1; vec3 m0; vec3 m1;
        if (hit_shape(liqShape[i], o, ld, a0, a1, m0, m1) && max(a0, 0.0) < sd && max(a0, 0.0) < best) {
            best = max(a0, 0.0);
            k = i;
            t0 = a0; t1 = a1; ln0 = m0; ln1 = m1;
        }
    }
    if (k < 0) {
        outColor = vec4(base, 1.0);
        return;
    }

    mat4 inv = liqInv[k];
    mat3 nm = transpose(mat3(inv));
    vec3 tint = liqColor[k];
    float dens = liqDensity[k];
    bool inside = t0 <= 0.0;
    t0 = max(t0, 0.0);
    float tEnd = min(t1, sd);
    float path = max(tEnd - t0, 0.0);
    vec3 P0 = camPos + d * t0;
    vec3 P1 = camPos + d * t1;
    vec3 o = (inv * vec4(camPos, 1.0)).xyz;
    vec3 ld = (inv * vec4(d, 0.0)).xyz;

    vec3 n0 = normalize(nm * ln0);
    vec3 n1 = normalize(nm * ln1);
    bool topIn = ln0.y > 0.5;
    bool topOut = ln1.y > 0.5;
    vec2 w0 = ripple(P0.xz * 1.0, time);
    vec2 w1 = ripple(P1.xz * 1.0, time);
    n0 = normalize(n0 + vec3(w0.x, 0.0, w0.y) * (topIn ? 0.22 : 0.015) + (topIn ? vec3(0.0) : vec3(0.0, w0.x * 0.01, 0.0)));
    n1 = normalize(n1 + vec3(w1.x, 0.0, w1.y) * (topOut ? 0.22 : 0.015));

    vec3 env = vec3(0.0);
    float fres = 0.0;
    vec2 buv = uvs;
    bool tir = false;
    if (!inside) {
        vec3 r = refract(d, n0, 1.0 / 1.333);
        vec3 q = P0 + r * min(sd - t0, 30.0);
        buv = project(q);
        float cosi = clamp(dot(-d, n0), 0.0, 1.0);
        fres = 0.02 + 0.98 * pow(1.0 - cosi, 5.0);
        env = sky_dir(reflect(d, n0));
    } else {
        vec2 wob = vec2(sin(uvs.y * 23.0 + time * 1.7) + sin(uvs.y * 41.0 - time * 2.3) * 0.5,
                        cos(uvs.x * 19.0 + time * 1.3) + cos(uvs.x * 37.0 + time * 2.9) * 0.5) * 0.0018;
        if (sd > t1) {
            vec3 r = refract(d, -n1, 1.1);
            if (dot(r, r) < 1e-4) {
                tir = true;
            } else {
                buv = project(P1 + r * min(sd - t1, 30.0));
                float cost = clamp(dot(d, n1), 0.0, 1.0);
                fres = (0.02 + 0.98 * pow(1.0 - cost, 5.0)) * 0.6;
            }
        }
        buv += wob;
    }
    vec2 off = buv - uvs;
    float room = max(min(min(uvs.x, 1.0 - uvs.x), min(uvs.y, 1.0 - uvs.y)) - 2.0 * max(texel.x, texel.y), 0.0);
    float olen = length(off);
    if (olen > room) off *= room / max(olen, 1e-5);
    buv = clamp(uvs + off, texel, 1.0 - texel);
    vec3 bg = texture(sceneTex, buv).rgb;
    float bd = texture(depthTex, buv).x;
    if (bd < 0.99999) {
        vec3 bp = world_at(buv);
        if (length(bp - camPos) < t0 - 0.02) bg = base;
    }
    if (tir) bg = vec3(0.0);

    float clear = inside ? 0.5 : 1.0;
    vec3 absorb = ((vec3(1.0) - tint) * 2.2 + 0.06) * dens * clear;
    vec3 T = exp(-absorb * path);
    vec3 light = horizonCol * 0.55 + skyCol * 0.25 + sunColor * 0.12 * max(toSun.y, 0.0);
    vec3 scatter = tint * light * lightLevel * 0.8 * clear;

    float shafts = 0.0;
    float specks = 0.0;
    int steps = 14;
    float span = min(path, 6.0);
    for (int i = 0; i < 14; i++) {
        float t = t0 + span * (float(i) + 0.5 + 0.5 * hash1(vec3(uvs * 913.0, float(i)))) / float(steps);
        vec3 wp = camPos + d * t;
        vec3 lp = (inv * vec4(wp, 1.0)).xyz;
        float below = clamp(0.5 - lp.y, 0.0, 1.0);
        vec2 sq = wp.xz * 2.2 + vec2(wp.y * 0.35, -wp.y * 0.25);
        shafts += caustic(sq, time * 0.8) * exp(-below * 2.5);
        vec3 g = wp * 26.0 + vec3(0.0, -time * 4.0, 0.0);
        vec3 id = floor(g);
        float h = hash1(id);
        vec3 c = id + 0.2 + 0.6 * vec3(hash1(id + 7.1), hash1(id + 3.7), hash1(id + 1.3));
        float dist = length(cross(c - g, normalize(d)));
        specks += step(0.965, h) * (1.0 - smoothstep(0.0, 0.08, dist));
    }
    shafts *= span / float(steps) * clear;
    specks *= span / float(steps) * 3.0;

    vec3 tr = bg * T;
    vec3 col = tr + scatter * (vec3(1.0) - T);
    col += tint * light * lightLevel * shafts * 0.22 * (vec3(1.0) - T * 0.5);
    col += (tint * 0.5 + 0.5) * light * lightLevel * specks * 0.35;

    if (!sky && sd < t1 + 0.02) {
        vec3 sp = p;
        vec3 lp = (inv * vec4(sp, 1.0)).xyz;
        float below = clamp(0.5 - lp.y, 0.0, 1.0);
        float c = caustic(sp.xz * 5.0 + vec2(sp.y * 1.3, -sp.y * 0.9), time);
        col += bg * T * tint * c * 1.4 * exp(-below * 1.2);
    }

    if (tir) {
        vec3 down = reflect(d, -n1);
        col = mix(col, scatter * 1.3 + tint * light * lightLevel * caustic(P1.xz * 3.0 + down.xz, time) * 0.4, 0.85);
    }

    if (!inside) {
        col = mix(col, env, fres);
        vec3 h = normalize(toSun - d);
        col += sunColor * pow(max(dot(n0, h), 0.0), topIn ? 700.0 : 300.0) * (topIn ? 6.0 : 2.0);
    } else if (fres > 0.0) {
        col = mix(col, scatter * 1.2, fres);
    }

    outColor = vec4(col, 1.0);
}
";

const SCREEN_GEOM: &str = "
uniform sampler2D depthTex;
uniform mat4 invViewProj;
uniform mat4 viewProj;
uniform vec3 camPos;
uniform vec2 texel;
uniform float radius;

vec3 world_at(vec2 uv) {
    float d = texture(depthTex, uv).x;
    vec4 p = invViewProj * vec4(uv * 2.0 - 1.0, d * 2.0 - 1.0, 1.0);
    return p.xyz / p.w;
}

vec3 normal_at(vec2 uv, vec3 p) {
    vec3 l = world_at(uv - vec2(texel.x, 0.0));
    vec3 r = world_at(uv + vec2(texel.x, 0.0));
    vec3 d = world_at(uv - vec2(0.0, texel.y));
    vec3 u = world_at(uv + vec2(0.0, texel.y));
    vec3 dx = (distance(r, p) < distance(l, p)) ? r - p : p - l;
    vec3 dy = (distance(u, p) < distance(d, p)) ? u - p : p - d;
    vec3 n = normalize(cross(dx, dy));
    if (dot(n, camPos - p) < 0.0) n = -n;
    return n;
}

vec2 to_screen(vec3 q) {
    vec4 c = viewProj * vec4(q, 1.0);
    return c.xy / max(c.w, 1e-4) * 0.5 + 0.5;
}

float ign(vec2 px) {
    return fract(52.9829189 * fract(dot(px, vec2(0.06711056, 0.00583715))));
}
";

const SSAO_MAIN: &str = "
uniform float strength;

void main() {
    float d = texture(depthTex, uvs).x;
    if (d >= 0.99999) {
        outColor = vec4(1.0, 60000.0, 0.0, 1.0);
        return;
    }
    vec3 p = world_at(uvs);
    float dist = length(p - camPos);
    vec3 n = normal_at(uvs, p);
    vec3 t = normalize(abs(n.y) < 0.95 ? cross(n, vec3(0.0, 1.0, 0.0)) : cross(n, vec3(1.0, 0.0, 0.0)));
    vec3 b = cross(n, t);
    float noise = ign(gl_FragCoord.xy);
    float spin = ign(gl_FragCoord.yx + 17.0) * 6.2831853;
    vec3 base = p + n * (0.01 + dist * 0.0015);
    float occ = 0.0;
    const int N = 16;
    for (int i = 0; i < N; i++) {
        float fi = (float(i) + noise) / float(N);
        float a = float(i) * 2.3999632 + spin;
        float s = sqrt(fi);
        vec3 dir = t * (cos(a) * s) + b * (sin(a) * s) + n * sqrt(max(1.0 - fi, 0.0));
        float scale = mix(0.08, 1.0, fi * fi);
        vec3 q = base + dir * radius * scale;
        vec2 uv = to_screen(q);
        if (uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0) continue;
        if (texture(depthTex, uv).x >= 0.99999) continue;
        vec3 sp = world_at(uv);
        float dq = length(q - camPos);
        float ds = length(sp - camPos);
        float gap = dq - ds;
        if (gap > 0.01 + dq * 0.002) {
            float range = 1.0 - smoothstep(0.0, 1.0, (gap - radius) / radius);
            occ += clamp(range, 0.0, 1.0);
        }
    }
    float ao = 1.0 - occ / float(N);
    ao = pow(clamp(ao, 0.0, 1.0), 0.6 + strength * 1.4);
    outColor = vec4(ao, dist, 0.0, 1.0);
}
";

const AO_BLUR: &str = "
uniform sampler2D srcTex;
uniform vec2 stepUv;
void main() {
    vec2 c = texture(srcTex, uvs).rg;
    float sum = c.r;
    float w = 1.0;
    for (int i = -5; i <= 5; i++) {
        if (i == 0) continue;
        vec2 s = texture(srcTex, uvs + stepUv * float(i)).rg;
        float wd = exp(-abs(s.g - c.g) / (0.03 * c.g + 0.02)) * exp(-float(i * i) / 18.0);
        sum += s.r * wd;
        w += wd;
    }
    outColor = vec4(sum / w, c.g, 0.0, 1.0);
}
";

const BOUNCE_MAIN: &str = "
uniform sampler2D sceneTex;

void main() {
    float d = texture(depthTex, uvs).x;
    if (d >= 0.99999) {
        outColor = vec4(0.0, 0.0, 0.0, 1.0);
        return;
    }
    vec3 p = world_at(uvs);
    vec3 n = normal_at(uvs, p);
    vec3 t = normalize(abs(n.y) < 0.95 ? cross(n, vec3(0.0, 1.0, 0.0)) : cross(n, vec3(1.0, 0.0, 0.0)));
    vec3 b = cross(n, t);
    float noise = ign(gl_FragCoord.xy);
    float spin = ign(gl_FragCoord.yx + 31.0) * 6.2831853;
    vec3 sum = vec3(0.0);
    const int N = 14;
    for (int i = 0; i < N; i++) {
        float fi = (float(i) + noise) / float(N);
        float a = float(i) * 2.3999632 + spin;
        float s = sqrt(fi);
        vec3 dir = t * (cos(a) * s) + b * (sin(a) * s) + n * sqrt(max(1.0 - fi, 0.0));
        vec3 q = p + n * 0.02 + dir * radius * mix(0.15, 1.0, fi);
        vec2 uv = to_screen(q);
        if (uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0) continue;
        if (texture(depthTex, uv).x >= 0.99999) continue;
        vec3 sp = world_at(uv);
        vec3 v = sp - p;
        float len = length(v);
        if (len < 0.02) continue;
        vec3 l = v / len;
        float facing = max(dot(n, l), 0.0);
        float back = clamp(dot(normal_at(uv, sp), -l) * 0.5 + 0.5, 0.0, 1.0);
        float fall = 1.0 / (1.0 + len * len / (radius * radius * 0.25));
        vec3 c = min(texture(sceneTex, uv).rgb, vec3(8.0));
        sum += c * facing * back * fall;
    }
    outColor = vec4(sum * (2.0 / float(N)), 1.0);
}
";

const BRIGHT: &str = "
uniform sampler2D sceneTex;
uniform vec2 texel;
uniform float threshold;
void main() {
    vec3 c = 0.25 * (texture(sceneTex, uvs + texel * vec2(-1.0, -1.0)).rgb
                   + texture(sceneTex, uvs + texel * vec2( 1.0, -1.0)).rgb
                   + texture(sceneTex, uvs + texel * vec2(-1.0,  1.0)).rgb
                   + texture(sceneTex, uvs + texel * vec2( 1.0,  1.0)).rgb);
    c = min(c, vec3(64.0));
    float l = max(c.r, max(c.g, c.b));
    outColor = vec4(c * (max(l - threshold, 0.0) / max(l, 1e-4)), 1.0);
}
";

const BLUR: &str = "
uniform sampler2D srcTex;
uniform vec2 stepUv;
void main() {
    vec3 c = texture(srcTex, uvs).rgb * 0.2270270270;
    c += texture(srcTex, uvs + stepUv * 1.3846153846).rgb * 0.3162162162;
    c += texture(srcTex, uvs - stepUv * 1.3846153846).rgb * 0.3162162162;
    c += texture(srcTex, uvs + stepUv * 3.2307692308).rgb * 0.0702702703;
    c += texture(srcTex, uvs - stepUv * 3.2307692308).rgb * 0.0702702703;
    outColor = vec4(c, 1.0);
}
";

fn composite_source() -> String {
    format!(
        "{}\n{}\n{}",
        td::ToneMapping::fragment_shader_source(),
        td::ColorMapping::fragment_shader_source(),
        COMPOSITE
    )
}

const COMPOSITE: &str = "
uniform sampler2D sceneTex;
uniform sampler2D depthTex;
uniform sampler2D bloomTex;
uniform mat4 invViewProj;
uniform vec3 camPos;
uniform vec2 texel;
uniform float aspect;
uniform float projScale;
uniform float exposure;
uniform float bloomStrength;
uniform float aoStrength;
uniform float aoRadius;
uniform float fogDensity;
uniform float fogHeight;
uniform vec3 fogColor;
uniform vec3 toSun;
uniform vec3 sunColor;
uniform float vignette;
uniform sampler2D giTex;
uniform float giStrength;
uniform int haloCount;
uniform vec3 haloPos[8];
uniform vec3 haloCol[8];
uniform float haloRange[8];
uniform float haloStrength;
uniform vec3 insideColor;
uniform float insideAmount;
uniform mat4 insideInv;
uniform int insideShape;
uniform float time;

vec3 world_at(vec2 uv) {
    float d = texture(depthTex, uv).x;
    vec4 p = invViewProj * vec4(uv * 2.0 - 1.0, d * 2.0 - 1.0, 1.0);
    return p.xyz / p.w;
}

vec3 normal_at(vec2 uv, vec3 p) {
    vec3 l = world_at(uv - vec2(texel.x, 0.0));
    vec3 r = world_at(uv + vec2(texel.x, 0.0));
    vec3 d = world_at(uv - vec2(0.0, texel.y));
    vec3 u = world_at(uv + vec2(0.0, texel.y));
    vec3 dx = (distance(r, p) < distance(l, p)) ? r - p : p - l;
    vec3 dy = (distance(u, p) < distance(d, p)) ? u - p : p - d;
    vec3 n = normalize(cross(dx, dy));
    if (dot(n, camPos - p) < 0.0) n = -n;
    return n;
}

float ambient_occlusion(vec2 uv, vec3 p, float dist) {
    vec3 n = normal_at(uv, p);
    float r = aoRadius * projScale / dist;
    if (r < texel.y * 1.5) return 1.0;
    r = min(r, 0.12);
    ivec2 pix = ivec2(gl_FragCoord.xy) % 4;
    float rot = float(pix.x * 4 + pix.y) * 0.3927;
    float occ = 0.0;
    const int N = 14;
    for (int i = 0; i < N; i++) {
        float t = (float(i) + 0.5) / float(N);
        float a = float(i) * 2.39996 + rot;
        vec2 off = vec2(cos(a) / aspect, sin(a)) * r * sqrt(t);
        vec3 q = world_at(uv + off);
        vec3 v = q - p;
        float vv = dot(v, v);
        float h = dot(v, n) - 0.015 * dist;
        float falloff = 1.0 - smoothstep(aoRadius * aoRadius, 4.0 * aoRadius * aoRadius, vv);
        occ += max(h, 0.0) / (vv + 0.02) * falloff;
    }
    occ *= aoRadius / float(N);
    return clamp(1.0 - occ, 0.0, 1.0);
}

float inside_exit(vec3 dir) {
    vec3 o = (insideInv * vec4(camPos, 1.0)).xyz;
    vec3 d = (insideInv * vec4(dir, 0.0)).xyz;
    vec3 s = step(0.0, d) * 2.0 - 1.0;
    vec3 slab = (s * 0.5 - o) / (s * max(abs(d), vec3(1e-6)));
    float t = 1e4;
    if (insideShape == 0) {
        t = min(slab.x, min(slab.y, slab.z));
    } else if (insideShape == 1) {
        t = slab.y;
        float a = d.x * d.x + d.z * d.z;
        if (a > 1e-10) {
            float b = o.x * d.x + o.z * d.z;
            float c = o.x * o.x + o.z * o.z - 0.25;
            t = min(t, (-b + sqrt(max(b * b - a * c, 0.0))) / a);
        }
    } else {
        float a = dot(d, d);
        float b = dot(o, d);
        float c = dot(o, o) - 0.25;
        t = (-b + sqrt(max(b * b - a * c, 0.0))) / a;
    }
    return max(t, 0.0);
}

float caustic(vec2 q, float t) {
    float v = 0.0;
    v += sin(dot(q, vec2(0.94, 0.34)) * 3.1 + t * 1.3 + sin(q.y * 1.7 + t * 0.7) * 1.2);
    v += sin(dot(q, vec2(-0.5, 0.87)) * 2.7 - t * 1.1 + sin(q.x * 1.9 - t * 0.9) * 1.2);
    v += sin(dot(q, vec2(-0.44, -0.9)) * 3.4 + t * 0.9 + sin((q.x + q.y) * 1.3 + t * 0.5) * 1.2);
    float l = 1.0 - abs(v) / 3.0;
    return pow(clamp(l, 0.0, 1.0), 9.0);
}

void main() {

    vec2 suv = uvs;
    if (insideAmount > 0.0) {
        vec2 w = vec2(sin(uvs.y * 23.0 + time * 1.7) + sin(uvs.y * 41.0 - time * 2.3) * 0.5,
                      cos(uvs.x * 19.0 + time * 1.3) + cos(uvs.x * 37.0 + time * 2.9) * 0.5);
        suv = clamp(uvs + w * 0.0022 * insideAmount, vec2(0.0), vec2(1.0));
    }
    vec3 col = texture(sceneTex, suv).rgb;
    float depth = texture(depthTex, uvs).x;
    bool sky = depth >= 0.99999;
    vec3 p = world_at(uvs);
    vec3 view = p - camPos;
    float dist = length(view);
    vec3 dir = view / max(dist, 1e-4);

    if (!sky && aoStrength > 0.0) {
        float ao = ambient_occlusion(uvs, p, dist);
        col *= mix(1.0, ao, min(aoStrength, 1.0)) * (aoStrength > 1.0 ? mix(1.0, ao, aoStrength - 1.0) : 1.0);
    }

    if (!sky && giStrength > 0.0) {
        float peak = max(max(col.r, col.g), max(col.b, 0.04));
        vec3 albedo = clamp(col / peak, 0.0, 1.0) * 0.55;
        col += texture(giTex, uvs).rgb * albedo * giStrength;
    }

    if (fogDensity > 0.0) {
        float h = fogHeight;
        float d = sky ? 2000.0 : dist;
        float dy = dir.y * d;
        float start = exp(-max(camPos.y, 0.0) / h);
        float along = abs(dy) > 1e-3 ? (1.0 - exp(-dy / h)) / (dy / h) : 1.0;
        float amount = fogDensity * d * start * along;
        float fog = 1.0 - exp(-max(amount, 0.0));
        if (sky) fog *= 0.35;
        float s = max(dot(dir, toSun), 0.0);
        vec3 haze = fogColor + sunColor * (pow(s, 10.0) * 0.35 + pow(s, 64.0) * 0.6);
        col = mix(col, haze, clamp(fog, 0.0, 1.0));
    }

    if (haloStrength > 0.0) {
        float far = sky ? 1e4 : dist;
        for (int i = 0; i < 8; i++) {
            if (i >= haloCount) break;
            vec3 L = haloPos[i] - camPos;
            float tc = dot(L, dir);
            float h = sqrt(max(dot(L, L) - tc * tc, 1e-4));
            float glow = (atan((far - tc) / h) - atan(-tc / h)) / h;
            float win = 1.0 - smoothstep(0.0, haloRange[i], h);
            col += haloCol[i] * min(glow, 25.0) * win * haloStrength * 0.012;
        }
    }

    if (insideAmount > 0.0) {
        float through = inside_exit(dir);
        float inWater = sky ? through : min(dist, through);
        float peak = max(max(insideColor.r, insideColor.g), max(insideColor.b, 1e-4));
        vec3 tint = sqrt(insideColor / peak);
        vec3 absorb = mix(vec3(1.0), tint, clamp(insideAmount * 0.55 + inWater * insideAmount * 0.25, 0.0, 0.8));
        col *= absorb;
        if (!sky && dist <= through + 0.02) {
            vec2 q = p.xz * 5.0 + vec2(p.y * 1.3, -p.y * 0.9);
            float c = caustic(q, time) * smoothstep(0.0, 0.6, normal_at(uvs, p).y + 0.3);
            col += col * tint * c * 0.9 * insideAmount + insideColor * c * 0.05 * insideAmount;
        }
        float murk = 1.0 - exp(-inWater * insideAmount * 0.45);
        vec3 murkCol = insideColor * 0.28 * (0.75 + 0.25 * clamp(dir.y + 0.5, 0.0, 1.0));
        col = mix(col, murkCol, clamp(murk, 0.0, 0.6));
        float edge = length((uvs - 0.5) * vec2(aspect, 1.0)) / length(vec2(aspect, 1.0) * 0.5);
        col *= mix(vec3(1.0), tint * 0.6, smoothstep(0.55, 1.1, edge) * insideAmount * 0.6);
    }

    col += texture(bloomTex, uvs).rgb * bloomStrength;
    col *= exposure;
    col = tone_mapping(col);
    float v = length((uvs - 0.5) * vec2(aspect, 1.0)) / length(vec2(aspect, 1.0) * 0.5);
    col *= 1.0 - vignette * smoothstep(0.45, 1.0, v);
    col = color_mapping(col);
    outColor = vec4(col, 1.0);
}
";
