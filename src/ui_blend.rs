
use std::sync::Arc;

use glow::HasContext;
use serde::{Deserialize, Serialize};
use three_d::egui::{self, Rect};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlendMode {
    #[default]
    Normal,
    Add,
    Multiply,
    Screen,
}

impl BlendMode {
    pub const ALL: [BlendMode; 4] = [BlendMode::Normal, BlendMode::Add, BlendMode::Multiply, BlendMode::Screen];

    pub fn name(self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Add => "Add",
            BlendMode::Multiply => "Multiply",
            BlendMode::Screen => "Screen",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            BlendMode::Normal => "Covers what's behind it",
            BlendMode::Add => "Adds its light (glows, fire, light beams). Black disappears",
            BlendMode::Multiply => "Darkens what's behind it, tinting it (shadows, vignettes). White disappears",
            BlendMode::Screen => "Lightens softly. Black disappears",
        }
    }

    fn factors(self) -> (u32, u32) {
        match self {
            BlendMode::Normal => (glow::ONE, glow::ONE_MINUS_SRC_ALPHA),
            BlendMode::Add => (glow::ONE, glow::ONE),
            BlendMode::Multiply => (glow::DST_COLOR, glow::ONE_MINUS_SRC_ALPHA),
            BlendMode::Screen => (glow::ONE, glow::ONE_MINUS_SRC_COLOR),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Quad {
    pub texture: Option<egui::TextureId>,
    pub uv: Rect,
    pub color: [f32; 4],
    pub radius: f32,
    pub angle: f32,
}

pub fn paint(p: &egui::Painter, rect: Rect, quad: Quad, mode: BlendMode) {
    let area = p.clip_rect();
    let callback = egui_glow::CallbackFn::new(move |info, painter| {
        let gl = painter.gl();
        let texture = quad.texture.and_then(|t| painter.texture(t));
        if quad.texture.is_some() && texture.is_none() {
            return;
        }
        let ppp = info.pixels_per_point;
        let [w, h] = info.screen_size_px;
        let place = Place {
            center: [rect.center().x * ppp, rect.center().y * ppp],
            half: [rect.width() * ppp / 2.0, rect.height() * ppp / 2.0],
            screen: [w as f32, h as f32],
            radius: quad.radius * ppp,
        };
        unsafe {
            gl.viewport(0, 0, w as i32, h as i32);
            draw(gl, texture, quad, place, mode)
        };
    });
    p.add(egui::PaintCallback { rect: area, callback: Arc::new(callback) });
}

struct Place {
    center: [f32; 2],
    half: [f32; 2],
    screen: [f32; 2],
    radius: f32,
}

struct Program {
    program: glow::Program,
    vao: glow::VertexArray,
}

thread_local! {
    static PROGRAM: std::cell::RefCell<Option<Option<Program>>> = const { std::cell::RefCell::new(None) };
}

const VERTEX: &str = r#"
out vec2 v_local;
uniform vec2 u_center;
uniform vec2 u_half;
uniform vec2 u_rot;
uniform vec2 u_screen;
void main() {
    vec2 c = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
    v_local = c;
    vec2 q = (c - 0.5) * 2.0 * u_half;
    vec2 p = u_center + vec2(q.x * u_rot.x - q.y * u_rot.y, q.x * u_rot.y + q.y * u_rot.x);
    gl_Position = vec4(p.x / u_screen.x * 2.0 - 1.0, 1.0 - p.y / u_screen.y * 2.0, 0.0, 1.0);
}
"#;

const FRAGMENT: &str = r#"
in vec2 v_local;
out vec4 f_color;
uniform sampler2D u_tex;
uniform int u_textured;
uniform vec4 u_color;
uniform vec4 u_uv;
uniform vec2 u_size;
uniform float u_radius;
void main() {
    vec4 c = u_color;
    if (u_textured == 1) {
        c *= texture(u_tex, u_uv.xy + v_local * u_uv.zw);
    }
    if (u_radius > 0.0) {
        vec2 p = v_local * u_size;
        vec2 q = abs(p - u_size * 0.5) - (u_size * 0.5 - vec2(u_radius));
        float d = length(max(q, 0.0)) - u_radius;
        c *= clamp(0.5 - d, 0.0, 1.0);
    }
    float n = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
    c.rgb += (n - 0.5) / 255.0;
    f_color = c;
}
"#;

unsafe fn compile(gl: &glow::Context) -> Option<Program> {
    unsafe {
        let header = if gl.version().is_embedded { "#version 300 es\nprecision highp float;\n" } else { "#version 330 core\n" };
        let program = gl.create_program().ok()?;
        let mut shaders = Vec::new();
        for (kind, src) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, FRAGMENT)] {
            let s = gl.create_shader(kind).ok()?;
            gl.shader_source(s, &format!("{header}{src}"));
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) {
                eprintln!("UI blend shader: {}", gl.get_shader_info_log(s));
                return None;
            }
            gl.attach_shader(program, s);
            shaders.push(s);
        }
        gl.link_program(program);
        for s in shaders {
            gl.detach_shader(program, s);
            gl.delete_shader(s);
        }
        if !gl.get_program_link_status(program) {
            eprintln!("UI blend shader: {}", gl.get_program_info_log(program));
            return None;
        }
        let vao = gl.create_vertex_array().ok()?;
        Some(Program { program, vao })
    }
}

unsafe fn draw(gl: &glow::Context, texture: Option<glow::Texture>, quad: Quad, place: Place, mode: BlendMode) {
    let size = [place.half[0] * 2.0, place.half[1] * 2.0];
    let radius = place.radius;
    PROGRAM.with(|cell| {
        let mut cell = cell.borrow_mut();
        let Some(prog) = cell.get_or_insert_with(|| unsafe { compile(gl) }) else { return };
        unsafe {
            gl.use_program(Some(prog.program));
            gl.bind_vertex_array(Some(prog.vao));
            let u = |name: &str| gl.get_uniform_location(prog.program, name);
            let c = quad.color;
            gl.uniform_4_f32(u("u_color").as_ref(), c[0], c[1], c[2], c[3]);
            gl.uniform_4_f32(u("u_uv").as_ref(), quad.uv.min.x, quad.uv.min.y, quad.uv.width(), quad.uv.height());
            gl.uniform_2_f32(u("u_size").as_ref(), size[0], size[1]);
            gl.uniform_2_f32(u("u_center").as_ref(), place.center[0], place.center[1]);
            gl.uniform_2_f32(u("u_half").as_ref(), place.half[0], place.half[1]);
            gl.uniform_2_f32(u("u_rot").as_ref(), quad.angle.cos(), quad.angle.sin());
            gl.uniform_2_f32(u("u_screen").as_ref(), place.screen[0], place.screen[1]);
            gl.uniform_1_f32(u("u_radius").as_ref(), radius.min(size[0].min(size[1]) * 0.5));
            gl.uniform_1_i32(u("u_textured").as_ref(), texture.is_some() as i32);
            gl.uniform_1_i32(u("u_tex").as_ref(), 0);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, texture);
            let (src, dst) = mode.factors();
            gl.enable(glow::BLEND);
            gl.blend_equation_separate(glow::FUNC_ADD, glow::FUNC_ADD);
            gl.blend_func_separate(src, dst, glow::ONE_MINUS_DST_ALPHA, glow::ONE);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.bind_vertex_array(None);
        }
    });
}
