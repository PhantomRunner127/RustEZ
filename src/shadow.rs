
use three_d as td;
use td::InnerSpace;

use crate::math::Vec3;

const SPLITS: [f32; 3] = [10.0, 35.0, 130.0];

pub struct View {
    pub position: Vec3,
    pub forward: Vec3,
    pub fov: f32,
    pub aspect: f32,
}

struct Cascade {
    map: td::DepthTexture2D,
    matrix: td::Mat4,
    texel: f32,
}

pub struct SunLight {
    pub color: td::Srgba,
    pub intensity: f32,
    pub direction: td::Vec3,
    cascades: Vec<Cascade>,
}

impl SunLight {
    pub fn new() -> Self {
        Self { color: td::Srgba::WHITE, intensity: 1.0, direction: td::vec3(0.0, -1.0, 0.0), cascades: Vec::new() }
    }

    pub fn clear_shadows(&mut self) {
        self.cascades.clear();
    }

    pub fn update_shadows<'a>(
        &mut self,
        ctx: &td::Context,
        size: u32,
        view: &View,
        bounds: td::AxisAlignedBoundingBox,
        casters: impl Iterator<Item = &'a dyn td::Geometry> + Clone,
    ) {
        if bounds.is_empty() {
            self.cascades.clear();
            return;
        }
        let dir = self.direction.normalize();
        let up = if dir.y.abs() > 0.99 { td::vec3(1.0, 0.0, 0.0) } else { td::vec3(0.0, 1.0, 0.0) };
        let right = dir.cross(up).normalize();
        let up = right.cross(dir).normalize();
        let depth_material = td::DepthMaterial {
            render_states: td::RenderStates { write_mask: td::WriteMask::DEPTH, ..Default::default() },
            ..Default::default()
        };
        let fwd = td::vec3(view.forward.x, view.forward.y, view.forward.z).normalize();
        let eye = td::vec3(view.position.x, view.position.y, view.position.z);
        let tan_y = (view.fov.to_radians() * 0.5).tan();
        let tan_x = tan_y * view.aspect.max(0.1);
        let (lo, hi) = (bounds.min(), bounds.max());
        let corners: Vec<td::Vec3> = (0..8)
            .map(|i| td::vec3(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }))
            .collect();

        let mut old: Vec<Option<td::DepthTexture2D>> = std::mem::take(&mut self.cascades).into_iter().map(|c| Some(c.map)).collect();
        let mut near = 0.05;
        let mut out = Vec::new();
        for (k, &far) in SPLITS.iter().enumerate() {
            let mid = (near + far) * 0.5;
            let corner = |d: f32| ((d * tan_x).powi(2) + (d * tan_y).powi(2) + (d - mid).powi(2)).sqrt();
            let radius = corner(near).max(corner(far)) * 1.02;
            let mut center = eye + fwd * mid;
            let texel = radius * 2.0 / size as f32;
            let (cx, cy) = (center.dot(right), center.dot(up));
            center += right * ((cx / texel).round() * texel - cx) + up * ((cy / texel).round() * texel - cy);
            let along: Vec<f32> = corners.iter().map(|c| (c - center).dot(dir)).collect();
            let z_near = along.iter().cloned().fold(f32::MAX, f32::min).min(-radius) - 1.0;
            let z_far = along.iter().cloned().fold(f32::MIN, f32::max).max(radius) + 1.0;
            let camera = td::Camera::new_orthographic(
                td::Viewport::new_at_origo(size, size),
                center,
                center + dir,
                up,
                radius * 2.0,
                z_near,
                z_far,
            );
            let map = match old.get_mut(k).and_then(|m| m.take()) {
                Some(m) if m.width() == size => m,
                _ => td::DepthTexture2D::new::<f32>(ctx, size, size, td::Wrapping::ClampToEdge, td::Wrapping::ClampToEdge),
            };
            let _ = map.as_depth_target().clear(td::ClearState::default()).write::<td::RendererError>(|| {
                for g in casters.clone() {
                    td::render_with_material(ctx, &camera, g, &depth_material, &[])?;
                }
                Ok(())
            });
            let bias = td::Mat4::new(0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.5, 0.5, 0.5, 1.0);
            out.push(Cascade { map, matrix: bias * camera.projection() * camera.view(), texel });
            near = far;
        }
        self.cascades = out;
    }
}

impl td::Light for SunLight {
    fn shader_source(&self, i: u32) -> String {
        if self.cascades.len() != 3 {
            return format!(
                "
uniform vec3 color{i};
uniform vec3 direction{i};
vec3 calculate_lighting{i}(vec3 surface_color, vec3 position, vec3 normal, vec3 view_direction, float metallic, float roughness, float occlusion)
{{
    return calculate_light(color{i}, -direction{i}, surface_color, view_direction, normal, metallic, roughness) * mix(1.0, occlusion, 0.35);
}}
"
            );
        }
        format!(
            "
uniform vec3 color{i};
uniform vec3 direction{i};
uniform sampler2D sunShadow{i}_0;
uniform sampler2D sunShadow{i}_1;
uniform sampler2D sunShadow{i}_2;
uniform mat4 sunMatrix{i}_0;
uniform mat4 sunMatrix{i}_1;
uniform mat4 sunMatrix{i}_2;
uniform vec3 sunTexel{i};

float sun_lit{i}(sampler2D map, ivec2 t, ivec2 size, float z)
{{
    float d = texelFetch(map, clamp(t, ivec2(0), size - 1), 0).x;
    return (d > 0.9999 || d >= z) ? 1.0 : 0.0;
}}

float sun_cascade{i}(sampler2D map, mat4 m, vec3 p, float edge)
{{
    vec4 c = m * vec4(p, 1.0);
    vec3 s = c.xyz / c.w;
    if (s.x < edge || s.y < edge || s.x > 1.0 - edge || s.y > 1.0 - edge) return -1.0;
    ivec2 size = textureSize(map, 0);
    vec2 st = s.xy * vec2(size) - 0.5;
    vec2 base = floor(st);
    vec2 f = st - base;
    ivec2 b = ivec2(base) - 1;
    float z = s.z - 0.00015;
    float t[16];
    for (int y = 0; y < 4; y++) {{
        for (int x = 0; x < 4; x++) {{
            t[y * 4 + x] = sun_lit{i}(map, b + ivec2(x, y), size, z);
        }}
    }}
    float lit = 0.0;
    for (int y = 0; y < 3; y++) {{
        for (int x = 0; x < 3; x++) {{
            float top = mix(t[y * 4 + x], t[y * 4 + x + 1], f.x);
            float bottom = mix(t[(y + 1) * 4 + x], t[(y + 1) * 4 + x + 1], f.x);
            lit += mix(top, bottom, f.y);
        }}
    }}
    return lit / 9.0;
}}

float sun_shadow{i}(vec3 position, vec3 normal)
{{
    vec3 L = -direction{i};
    float slope = 1.0 + 2.0 * (1.0 - clamp(abs(dot(normal, L)), 0.0, 1.0));
    float v = sun_cascade{i}(sunShadow{i}_0, sunMatrix{i}_0, position + normal * sunTexel{i}.x * slope, 0.02);
    if (v >= 0.0) return v;
    v = sun_cascade{i}(sunShadow{i}_1, sunMatrix{i}_1, position + normal * sunTexel{i}.y * slope, 0.01);
    if (v >= 0.0) return v;
    v = sun_cascade{i}(sunShadow{i}_2, sunMatrix{i}_2, position + normal * sunTexel{i}.z * slope, 0.0);
    return v >= 0.0 ? v : 1.0;
}}

vec3 calculate_lighting{i}(vec3 surface_color, vec3 position, vec3 normal, vec3 view_direction, float metallic, float roughness, float occlusion)
{{
    return calculate_light(color{i}, -direction{i}, surface_color, view_direction, normal, metallic, roughness)
        * sun_shadow{i}(position, normal) * mix(1.0, occlusion, 0.35);
}}
"
        )
    }

    fn use_uniforms(&self, program: &td::Program, i: u32) {
        if self.cascades.len() == 3 {
            for (k, c) in self.cascades.iter().enumerate() {
                program.use_depth_texture(&format!("sunShadow{i}_{k}"), &c.map);
                program.use_uniform(&format!("sunMatrix{i}_{k}"), c.matrix);
            }
            let t = td::vec3(self.cascades[0].texel, self.cascades[1].texel, self.cascades[2].texel);
            program.use_uniform(&format!("sunTexel{i}"), t);
        }
        program.use_uniform(&format!("color{i}"), self.color.to_linear_srgb().truncate() * self.intensity);
        program.use_uniform(&format!("direction{i}"), self.direction.normalize());
    }

    fn id(&self) -> td::LightId {
        td::LightId(if self.cascades.len() == 3 { 0x31 } else { 0x30 })
    }
}

const FACES: [([f32; 3], [f32; 3]); 6] = [
    ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
    ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
    ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
    ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
];

pub struct PointLight {
    pub color: td::Srgba,
    pub intensity: f32,
    pub position: td::Vec3,
    pub attenuation: td::Vec3,
    atlas: Option<td::DepthTexture2D>,
    faces: Vec<td::Mat4>,
    near: f32,
    far: f32,
    sig: u64,
}

impl PointLight {
    pub fn new() -> Self {
        Self {
            color: td::Srgba::WHITE,
            intensity: 1.0,
            position: td::vec3(0.0, 0.0, 0.0),
            attenuation: td::vec3(1.0, 0.0, 0.0),
            atlas: None,
            faces: Vec::new(),
            near: 0.05,
            far: 10.0,
            sig: 0,
        }
    }

    pub fn clear_shadows(&mut self) {
        self.faces.clear();
        self.sig = 0;
    }

    pub fn update_shadows<'a>(&mut self, ctx: &td::Context, size: u32, range: f32, sig: u64, casters: impl Iterator<Item = &'a dyn td::Geometry> + Clone) {
        if sig != 0 && sig == self.sig && self.atlas.is_some() && !self.faces.is_empty() {
            return;
        }
        self.sig = sig;
        let depth_material = td::DepthMaterial {
            render_states: td::RenderStates { write_mask: td::WriteMask::DEPTH, cull: td::Cull::None, ..Default::default() },
            ..Default::default()
        };
        self.near = 0.05;
        self.far = (range * 2.0).max(1.0);
        let bias = td::Mat4::new(0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.5, 0.5, 0.5, 1.0);
        let atlas = match self.atlas.take() {
            Some(m) if m.width() == size * 3 => m,
            _ => td::DepthTexture2D::new::<f32>(ctx, size * 3, size * 2, td::Wrapping::ClampToEdge, td::Wrapping::ClampToEdge),
        };
        let target = atlas.as_depth_target();
        let _ = target.clear(td::ClearState::default());
        let mut out = Vec::with_capacity(6);
        for (k, (dir, up)) in FACES.iter().enumerate() {
            let dir = td::vec3(dir[0], dir[1], dir[2]);
            let up = td::vec3(up[0], up[1], up[2]);
            let tile = td::Viewport { x: (k as u32 % 3 * size) as i32, y: (k as u32 / 3 * size) as i32, width: size, height: size };
            let camera = td::Camera::new_perspective(
                tile,
                self.position,
                self.position + dir,
                up,
                td::degrees(96.0),
                self.near,
                self.far,
            );
            let _ = target.write::<td::RendererError>(|| {
                for g in casters.clone() {
                    td::render_with_material(ctx, &camera, g, &depth_material, &[])?;
                }
                Ok(())
            });
            out.push(bias * camera.projection() * camera.view());
        }
        self.faces = out;
        self.atlas = Some(atlas);
    }
}

impl td::Light for PointLight {
    fn shader_source(&self, i: u32) -> String {
        let head = format!(
            "
uniform vec3 color{i};
uniform vec3 attenuation{i};
uniform vec3 position{i};
"
        );
        if self.faces.len() != 6 {
            return format!(
                "{head}
vec3 calculate_lighting{i}(vec3 surface_color, vec3 position, vec3 normal, vec3 view_direction, float metallic, float roughness, float occlusion)
{{
    vec3 light_direction = position{i} - position;
    float distance = length(light_direction);
    light_direction = light_direction / distance;
    return calculate_light(attenuate(color{i}, attenuation{i}, distance), light_direction, surface_color, view_direction, normal, metallic, roughness) * mix(1.0, occlusion, 0.35);
}}
"
            );
        }
        format!(
            "{head}
uniform sampler2D ptShadow{i};
uniform mat4 ptMatrix{i}_0;
uniform mat4 ptMatrix{i}_1;
uniform mat4 ptMatrix{i}_2;
uniform mat4 ptMatrix{i}_3;
uniform mat4 ptMatrix{i}_4;
uniform mat4 ptMatrix{i}_5;
uniform vec2 ptRange{i};

float pt_linear{i}(float d)
{{
    float n = ptRange{i}.x;
    float f = ptRange{i}.y;
    float z = d * 2.0 - 1.0;
    return 2.0 * n * f / (f + n - z * (f - n));
}}

float pt_face{i}(int k, mat4 m, vec3 p, float axis)
{{
    vec4 c = m * vec4(p, 1.0);
    vec3 s = c.xyz / c.w;
    ivec2 size = textureSize(ptShadow{i}, 0) / ivec2(3, 2);
    ivec2 tile = ivec2(k - (k / 3) * 3, k / 3) * size;
    vec2 st = clamp(s.xy, 0.0, 1.0) * vec2(size) - 0.5;
    ivec2 b = ivec2(floor(st));
    vec2 f = st - floor(st);
    float bias = 0.015 + axis * 0.012;
    float t[16];
    for (int y = 0; y < 4; y++) {{
        for (int x = 0; x < 4; x++) {{
            float d = texelFetch(ptShadow{i}, tile + clamp(b + ivec2(x - 1, y - 1), ivec2(0), size - 1), 0).x;
            t[y * 4 + x] = (d > 0.99999 || pt_linear{i}(d) >= axis - bias) ? 1.0 : 0.0;
        }}
    }}
    float lit = 0.0;
    for (int y = 0; y < 3; y++) {{
        for (int x = 0; x < 3; x++) {{
            float top = mix(t[y * 4 + x], t[y * 4 + x + 1], f.x);
            float bottom = mix(t[(y + 1) * 4 + x], t[(y + 1) * 4 + x + 1], f.x);
            lit += mix(top, bottom, f.y);
        }}
    }}
    return lit / 9.0;
}}

float pt_shadow{i}(vec3 position, vec3 normal, vec3 to_light)
{{
    float dist = length(position{i} - position);
    float slope = 1.0 + 2.0 * (1.0 - clamp(abs(dot(normal, to_light)), 0.0, 1.0));
    vec3 p = position + normal * (0.004 + dist * 0.004) * slope;
    vec3 v = p - position{i};
    vec3 a = abs(v);
    if (a.x >= a.y && a.x >= a.z) {{
        return v.x > 0.0 ? pt_face{i}(0, ptMatrix{i}_0, p, a.x) : pt_face{i}(1, ptMatrix{i}_1, p, a.x);
    }}
    if (a.y >= a.z) {{
        return v.y > 0.0 ? pt_face{i}(2, ptMatrix{i}_2, p, a.y) : pt_face{i}(3, ptMatrix{i}_3, p, a.y);
    }}
    return v.z > 0.0 ? pt_face{i}(4, ptMatrix{i}_4, p, a.z) : pt_face{i}(5, ptMatrix{i}_5, p, a.z);
}}

vec3 calculate_lighting{i}(vec3 surface_color, vec3 position, vec3 normal, vec3 view_direction, float metallic, float roughness, float occlusion)
{{
    vec3 light_direction = position{i} - position;
    float distance = length(light_direction);
    light_direction = light_direction / distance;
    vec3 lit = calculate_light(attenuate(color{i}, attenuation{i}, distance), light_direction, surface_color, view_direction, normal, metallic, roughness);
    return lit * pt_shadow{i}(position, normal, light_direction) * mix(1.0, occlusion, 0.35);
}}
"
        )
    }

    fn use_uniforms(&self, program: &td::Program, i: u32) {
        if self.faces.len() == 6 {
            if let Some(atlas) = &self.atlas {
                program.use_depth_texture(&format!("ptShadow{i}"), atlas);
            }
            for (k, m) in self.faces.iter().enumerate() {
                program.use_uniform(&format!("ptMatrix{i}_{k}"), *m);
            }
            program.use_uniform(&format!("ptRange{i}"), td::vec2(self.near, self.far));
        }
        program.use_uniform(&format!("color{i}"), self.color.to_linear_srgb().truncate() * self.intensity);
        program.use_uniform(&format!("attenuation{i}"), self.attenuation);
        program.use_uniform(&format!("position{i}"), self.position);
    }

    fn id(&self) -> td::LightId {
        td::LightId(if self.faces.len() == 6 { 0x33 } else { 0x32 })
    }
}
