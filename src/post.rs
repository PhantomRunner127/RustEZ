
use three_d as td;

use crate::math::*;
use crate::world::{Lighting, ToneMapping};

pub(crate) struct Post {
    size: (u32, u32),
    samples: u32,
    scene: td::RenderTargetMultisample<[td::f16; 4], f32>,
    color: td::Texture2D,
    depth: td::DepthTexture2D,
    bloom: [td::Texture2D; 2],
    bloom_size: (u32, u32),
}

pub(crate) struct Frame {
    pub inv_view_proj: td::Mat4,
    pub cam_pos: Vec3,
    pub fov: f32,
    pub sun: Option<(Vec3, Vec3)>,
    pub horizon: Vec3,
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
            depth: td::DepthTexture2D::new::<f32>(ctx, w, h, td::Wrapping::ClampToEdge, td::Wrapping::ClampToEdge),
            bloom: [tex(ctx, bw, bh), tex(ctx, bw, bh)],
            bloom_size: (bw, bh),
        }
    }

    pub fn fits(&self, w: u32, h: u32, samples: u32) -> bool {
        self.size == (w, h) && self.samples == samples
    }

    pub fn scene(&self) -> &td::RenderTargetMultisample<[td::f16; 4], f32> {
        &self.scene
    }

    pub fn finish(&mut self, ctx: &td::Context, target: &td::RenderTarget, viewport: td::Viewport, camera: &td::Camera, l: &Lighting, f: &Frame) {
        self.scene.resolve_color_to(&self.color.as_color_target(None));
        self.scene.resolve_depth_to(&self.depth.as_depth_target());

        let bloom_on = l.bloom > 0.001;
        if bloom_on {
            let (bw, bh) = self.bloom_size;
            let mut half_cam = camera.clone();
            half_cam.set_viewport(td::Viewport::new_at_origo(bw, bh));
            let texel = td::vec2(1.0 / self.size.0 as f32, 1.0 / self.size.1 as f32);
            let color = &self.color;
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
        let proj_scale = 0.5 / (f.fov.to_radians() * 0.5).tan();
        let color = &self.color;
        let depth = &self.depth;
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
            p.use_uniform("aoStrength", l.ambient_occlusion.clamp(0.0, 2.0));
            p.use_uniform("aoRadius", l.ao_radius.max(0.05));
            p.use_uniform("fogDensity", l.fog_density.max(0.0));
            p.use_uniform("fogHeight", l.fog_height.max(0.5));
            p.use_uniform("fogColor", td::vec3(fog_color.x, fog_color.y, fog_color.z));
            p.use_uniform("toSun", td::vec3(to_sun.x, to_sun.y, to_sun.z));
            p.use_uniform("sunColor", td::vec3(sun_col.x, sun_col.y, sun_col.z));
            p.use_uniform("vignette", l.vignette.clamp(0.0, 1.0));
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

void main() {
    vec3 col = texture(sceneTex, uvs).rgb;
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

    col += texture(bloomTex, uvs).rgb * bloomStrength;
    col *= exposure;
    col = tone_mapping(col);
    float v = length((uvs - 0.5) * vec2(aspect, 1.0)) / length(vec2(aspect, 1.0) * 0.5);
    col *= 1.0 - vignette * smoothstep(0.45, 1.0, v);
    col = color_mapping(col);
    outColor = vec4(col, 1.0);
}
";
