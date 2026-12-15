
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use rhai::{AST, Array, CallFnOptions, Dynamic, Engine, INT, Scope};

use crate::actor::{Actor, ActorId};
use crate::input::{Key, MouseButton};
use crate::math::{Color, Vec3};
use crate::script::{Ctx, Script};

pub use crate::paths::SCRIPT_DIR;
pub const EXT: &str = "rhai";

const CALLBACKS: [&str; 8] = ["begin_play", "tick", "on_hit", "on_overlap", "end_play", "on_hover_start", "on_hover_end", "on_click"];

thread_local! {
    static CTX: Cell<*mut ()> = const { Cell::new(std::ptr::null_mut()) };
    static ENGINE: Engine = make_engine();
    static VARS: Cell<*const HashMap<String, Dynamic>> = const { Cell::new(std::ptr::null()) };
    static CACHE: RefCell<HashMap<String, (Option<SystemTime>, Result<Rc<AST>, String>)>> = RefCell::new(HashMap::new());
    static REPORTED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static SEED: Cell<u64> = Cell::new(
        SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1) | 1,
    );
}

pub fn file(name: &str) -> PathBuf {
    Path::new(SCRIPT_DIR).join(format!("{name}.{EXT}"))
}

pub fn names() -> Vec<String> {
    let mut v: Vec<String> = crate::pack::list(SCRIPT_DIR)
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT)))
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    v.sort();
    v.dedup();
    v
}

pub fn new_game() {
    REPORTED.with(|r| r.borrow_mut().clear());
}

pub fn load(name: &str) -> Option<Box<dyn Script>> {
    let path = file(name);
    if !crate::pack::is_file(&path) {
        return None;
    }
    let stamp = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    let compiled = CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((s, r)) = c.get(name) {
            if *s == stamp {
                return r.clone();
            }
        }
        let r = match crate::pack::read_to_string(&path) {
            Ok(code) => compile(&code).map(Rc::new).map_err(|(e, _)| e),
            Err(e) => Err(format!("can't read {}: {e}", path.display())),
        };
        c.insert(name.to_string(), (stamp, r.clone()));
        r
    });
    Some(match compiled {
        Ok(ast) => Box::new(RhaiScript::new(name, ast)),
        Err(error) => Box::new(Broken { name: name.to_string(), error }),
    })
}

pub fn from_source(name: &str, code: &str) -> Result<Box<dyn Script>, String> {
    compile(code).map(|ast| Box::new(RhaiScript::new(name, Rc::new(ast))) as Box<dyn Script>).map_err(|e| e.0)
}

pub fn check(code: &str) -> Result<(), (String, Option<usize>)> {
    compile(code).map(|_| ())
}

fn compile(code: &str) -> Result<AST, (String, Option<usize>)> {
    ENGINE.with(|e| e.compile(code)).map_err(|e| (e.to_string(), e.position().line()))
}

pub struct RhaiScript {
    name: String,
    ast: Rc<AST>,
    this: Dynamic,
    arity: [Option<usize>; CALLBACKS.len()],
    vars: HashMap<String, Dynamic>,
    started: bool,
    broken: bool,
}

impl RhaiScript {
    fn new(name: &str, ast: Rc<AST>) -> Self {
        let mut arity = [None; CALLBACKS.len()];
        for f in ast.iter_functions() {
            if let Some(i) = CALLBACKS.iter().position(|c| *c == f.name) {
                arity[i] = Some(f.params.len());
            }
        }
        RhaiScript { name: name.to_string(), ast, this: Dynamic::from_map(Default::default()), arity, broken: false, started: false, vars: HashMap::new() }
    }

    fn call(&mut self, ctx: &mut Ctx, which: usize, args: Vec<Dynamic>) {
        if self.broken {
            return;
        }
        let prev = CTX.with(|c| c.replace(ctx as *mut Ctx<'_> as *mut ()));
        let result = self.run(which, args);
        CTX.with(|c| c.set(prev));
        if let Err(e) = result {
            self.broken = true;
            report(ctx, &self.name, &e);
        }
    }

    fn run(&mut self, which: usize, args: Vec<Dynamic>) -> Result<(), String> {
        let prev_vars = VARS.with(|v| v.replace(&self.vars as *const _));
        let result = ENGINE.with(|e| -> Result<(), String> {
            if !self.started {
                self.started = true;
                let mut scope = Scope::new();
                e.run_ast_with_scope(&mut scope, &self.ast).map_err(|e| e.to_string())?;
                for (name, _, value) in scope.iter() {
                    self.vars.insert(name.to_string(), value.into_shared());
                }
            }
            let Some(n) = self.arity[which] else { return Ok(()) };
            if n > args.len() {
                return Err(format!("{}() should take at most {} value(s)", CALLBACKS[which], args.len()));
            }
            let args: Vec<Dynamic> = args.into_iter().take(n).collect();
            let options = CallFnOptions::new().eval_ast(false).bind_this_ptr(&mut self.this);
            e.call_fn_with_options::<Dynamic>(options, &mut Scope::new(), &self.ast, CALLBACKS[which], args).map(|_| ()).map_err(|e| e.to_string())
        });
        VARS.with(|v| v.set(prev_vars));
        result
    }
}

impl Script for RhaiScript {
    fn begin_play(&mut self, ctx: &mut Ctx) {
        self.call(ctx, 0, vec![]);
    }
    fn tick(&mut self, ctx: &mut Ctx) {
        let dt = Dynamic::from_float(ctx.dt);
        self.call(ctx, 1, vec![dt]);
    }
    fn on_hit(&mut self, ctx: &mut Ctx, other: ActorId) {
        self.call(ctx, 2, vec![Dynamic::from_int(other.0 as INT)]);
    }
    fn on_overlap(&mut self, ctx: &mut Ctx, other: ActorId) {
        self.call(ctx, 3, vec![Dynamic::from_int(other.0 as INT)]);
    }
    fn end_play(&mut self, ctx: &mut Ctx) {
        self.call(ctx, 4, vec![]);
    }
    fn on_hover_start(&mut self, ctx: &mut Ctx) {
        self.call(ctx, 5, vec![]);
    }
    fn on_hover_end(&mut self, ctx: &mut Ctx) {
        self.call(ctx, 6, vec![]);
    }
    fn on_click(&mut self, ctx: &mut Ctx, button: MouseButton) {
        let name = match button {
            MouseButton::Left => "left",
            MouseButton::Right => "right",
            MouseButton::Middle => "middle",
        };
        self.call(ctx, 7, vec![Dynamic::from(name.to_string())]);
    }
}

struct Broken {
    name: String,
    error: String,
}

impl Script for Broken {
    fn begin_play(&mut self, ctx: &mut Ctx) {
        report(ctx, &self.name, &self.error);
    }
}

fn report(ctx: &mut Ctx, name: &str, error: &str) {
    let text = format!("Script {name}: {error}");
    if REPORTED.with(|r| r.borrow_mut().insert(text.clone())) {
        ctx.world.print(format!("ERROR: {text}"));
    }
}


fn with<R: Default>(f: impl FnOnce(&mut Ctx) -> R) -> R {
    let p = CTX.with(|c| c.get());
    if p.is_null() {
        return R::default();
    }
    f(unsafe { &mut *(p as *mut Ctx<'static>) })
}

fn me() -> INT {
    with(|c| c.id.0 as INT)
}

fn id(i: INT) -> ActorId {
    ActorId(i.max(0) as u64)
}

fn some_id(id: Option<ActorId>) -> INT {
    id.map_or(-1, |i| i.0 as INT)
}

fn num(d: &Dynamic) -> f32 {
    d.as_float().ok().or_else(|| d.as_int().ok().map(|i| i as f32)).unwrap_or(0.0)
}

fn actor<R: Default>(i: INT, f: impl FnOnce(&Actor) -> R) -> R {
    with(|c| c.world.get(id(i)).map(f).unwrap_or_default())
}

fn bone_tip(a: &Actor, name: &str) -> Vec3 {
    let Some(rig) = a.mesh.as_ref().and_then(|m| m.model.as_ref()).and_then(|m| m.rig.as_ref()) else { return a.transform.position };
    let Some(i) = rig.find(name) else { return a.transform.position };
    let mats = rig.matrices();
    (a.transform.matrix() * mats[i]).transform_point3(rig.bones[i].tail)
}

fn actor_mut(i: INT, f: impl FnOnce(&mut Actor)) {
    with(|c| {
        if let Some(a) = c.world.get_mut(id(i)) {
            f(a)
        }
    })
}

fn key(name: &str) -> Option<Key> {
    let mut cap = name.to_string();
    if let Some(f) = cap.get(0..1) {
        cap.replace_range(0..1, &f.to_uppercase());
    }
    Key::from_name(name).or_else(|| Key::from_name(&cap)).or_else(|| Key::from_name(&name.to_uppercase())).or_else(|| match name.to_lowercase().as_str() {
        "up" => Some(Key::ArrowUp),
        "down" => Some(Key::ArrowDown),
        "left" => Some(Key::ArrowLeft),
        "right" => Some(Key::ArrowRight),
        "esc" => Some(Key::Escape),
        "return" => Some(Key::Enter),
        _ => None,
    })
}

fn mouse(name: &str) -> Option<MouseButton> {
    match name.to_lowercase().as_str() {
        "left" => Some(MouseButton::Left),
        "right" => Some(MouseButton::Right),
        "middle" => Some(MouseButton::Middle),
        _ => None,
    }
}

fn mix(a: &Dynamic, b: &Dynamic, t: f32) -> Dynamic {
    match (a.clone().try_cast::<Vec3>(), b.clone().try_cast::<Vec3>()) {
        (Some(a), Some(b)) => Dynamic::from(a.lerp(b, t)),
        _ => {
            let (a, b) = (num(a), num(b));
            Dynamic::from_float(a + (b - a) * t)
        }
    }
}

fn random() -> f32 {
    SEED.with(|s| {
        let mut x = s.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        s.set(x);
        (x >> 40) as f32 / (1u64 << 24) as f32
    })
}

fn v3(v: &Vec3) -> String {
    format!("({:.2}, {:.2}, {:.2})", v.x, v.y, v.z)
}

fn make_engine() -> Engine {
    let mut e = Engine::new();
    e.set_max_operations(20_000_000);
    e.set_max_expr_depths(64, 32);
    e.set_fail_on_invalid_map_property(true);
    #[allow(deprecated)]
    e.on_var(|name, index, mut context| {
        if index > 0 || context.scope().contains(name) {
            return Ok(None);
        }
        let p = VARS.with(|v| v.get());
        if let Some(v) = (!p.is_null()).then(|| unsafe { &*p }).and_then(|m| m.get(name)) {
            context.scope_mut().push_dynamic(name.to_string(), v.clone());
        }
        Ok(None)
    });
    e.on_print(|s| with(|c| c.print(s.to_string())));
    e.on_debug(|s, _, _| {
        let s = s.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(s);
        with(|c| c.world.log(s.to_string()))
    });

    e.register_type_with_name::<Vec3>("Vec3")
        .register_get_set("x", |v: &mut Vec3| v.x, |v: &mut Vec3, x: f32| v.x = x)
        .register_get_set("y", |v: &mut Vec3| v.y, |v: &mut Vec3, y: f32| v.y = y)
        .register_get_set("z", |v: &mut Vec3| v.z, |v: &mut Vec3, z: f32| v.z = z)
        .register_fn("vec3", |x: Dynamic, y: Dynamic, z: Dynamic| Vec3::new(num(&x), num(&y), num(&z)))
        .register_fn("+", |a: Vec3, b: Vec3| a + b)
        .register_fn("-", |a: Vec3, b: Vec3| a - b)
        .register_fn("-", |a: Vec3| -a)
        .register_fn("*", |a: Vec3, b: Vec3| a * b)
        .register_fn("*", |a: Vec3, b: f32| a * b)
        .register_fn("*", |a: Vec3, b: INT| a * b as f32)
        .register_fn("*", |a: f32, b: Vec3| a * b)
        .register_fn("*", |a: INT, b: Vec3| a as f32 * b)
        .register_fn("/", |a: Vec3, b: f32| a / b)
        .register_fn("/", |a: Vec3, b: INT| a / b as f32)
        .register_fn("==", |a: Vec3, b: Vec3| a == b)
        .register_fn("!=", |a: Vec3, b: Vec3| a != b)
        .register_fn("length", |v: &mut Vec3| v.length())
        .register_fn("normalize", |v: &mut Vec3| v.normalize_or_zero())
        .register_fn("dot", |a: Vec3, b: Vec3| a.dot(b))
        .register_fn("cross", |a: Vec3, b: Vec3| a.cross(b))
        .register_fn("distance", |a: Vec3, b: Vec3| a.distance(b))
        .register_fn("to_string", |v: &mut Vec3| v3(v))
        .register_fn("to_debug", |v: &mut Vec3| v3(v));

    e.register_fn("lerp", |a: Dynamic, b: Dynamic, ratio: Dynamic| {
        let t = crate::math::lerp_factor(num(&ratio), with(|c| c.dt));
        mix(&a, &b, t)
    })
    .register_fn("clamp", |v: Dynamic, lo: Dynamic, hi: Dynamic| num(&v).clamp(num(&lo), num(&hi).max(num(&lo))))
    .register_fn("random", random)
    .register_fn("random", |lo: Dynamic, hi: Dynamic| num(&lo) + (num(&hi) - num(&lo)) * random());

    e.register_fn("me", me)
        .register_fn("time", || with(|c| c.time()))
        .register_fn("name", || actor(me(), |a| a.name.clone()))
        .register_fn("name", |i: INT| actor(i, |a| a.name.clone()))
        .register_fn("exists", |i: INT| with(|c| c.world.alive(id(i))))
        .register_fn("has_tag", |tag: &str| actor(me(), |a| a.has_tag(tag)))
        .register_fn("has_tag", |i: INT, tag: &str| actor(i, |a| a.has_tag(tag)))
        .register_fn("is_player", |i: INT| actor(i, |a| a.is_player()))
        .register_fn("position", || actor(me(), |a| a.transform.position))
        .register_fn("position", |i: INT| actor(i, |a| a.transform.position))
        .register_fn("set_position", |p: Vec3| actor_mut(me(), |a| a.transform.position = p))
        .register_fn("set_position", |i: INT, p: Vec3| actor_mut(i, |a| a.transform.position = p))
        .register_fn("translate", |p: Vec3| actor_mut(me(), |a| a.transform.position += p))
        .register_fn("translate", |i: INT, p: Vec3| actor_mut(i, |a| a.transform.position += p))
        .register_fn("rotation", || actor(me(), |a| a.transform.rotation))
        .register_fn("rotation", |i: INT| actor(i, |a| a.transform.rotation))
        .register_fn("set_rotation", |r: Vec3| actor_mut(me(), |a| a.transform.rotation = r))
        .register_fn("set_rotation", |i: INT, r: Vec3| actor_mut(i, |a| a.transform.rotation = r))
        .register_fn("rotate", |r: Vec3| actor_mut(me(), |a| a.transform.rotation += r))
        .register_fn("rotate", |i: INT, r: Vec3| actor_mut(i, |a| a.transform.rotation += r))
        .register_fn("scale", || actor(me(), |a| a.transform.scale))
        .register_fn("scale", |i: INT| actor(i, |a| a.transform.scale))
        .register_fn("set_scale", |s: Vec3| actor_mut(me(), |a| a.transform.scale = s))
        .register_fn("set_scale", |i: INT, s: Vec3| actor_mut(i, |a| a.transform.scale = s))
        .register_fn("forward", || actor(me(), |a| a.transform.forward()))
        .register_fn("forward", |i: INT| actor(i, |a| a.transform.forward()))
        .register_fn("right", || actor(me(), |a| a.transform.right()))
        .register_fn("right", |i: INT| actor(i, |a| a.transform.right()))
        .register_fn("up", || actor(me(), |a| a.transform.up()))
        .register_fn("up", |i: INT| actor(i, |a| a.transform.up()))
        .register_fn("distance_to", |i: INT| with(|c| c.world.position(id(i)).map_or(-1.0, |p| p.distance(c.position()))))
        .register_fn("hide", || actor_mut(me(), |a| a.hidden_in_game = true))
        .register_fn("hide", |i: INT| actor_mut(i, |a| a.hidden_in_game = true))
        .register_fn("show", || actor_mut(me(), |a| a.hidden_in_game = false))
        .register_fn("show", |i: INT| actor_mut(i, |a| a.hidden_in_game = false))
        .register_fn("is_hidden", || actor(me(), |a| a.hidden_in_game))
        .register_fn("set_color", |r: Dynamic, g: Dynamic, b: Dynamic| {
            let col = Color::rgb(num(&r), num(&g), num(&b));
            actor_mut(me(), |a| a.mesh.get_or_insert_with(Default::default).color = col)
        })
        .register_fn("set_color", |i: INT, r: Dynamic, g: Dynamic, b: Dynamic| {
            let col = Color::rgb(num(&r), num(&g), num(&b));
            actor_mut(i, |a| a.mesh.get_or_insert_with(Default::default).color = col)
        })
        .register_fn("set_glow", |g: Dynamic| actor_mut(me(), |a| a.mesh.get_or_insert_with(Default::default).glow = num(&g)))
        .register_fn("set_glow", |i: INT, g: Dynamic| actor_mut(i, |a| a.mesh.get_or_insert_with(Default::default).glow = num(&g)))
        .register_fn("texture_offset", || actor(me(), |a| a.mesh.as_ref().map(|m| Vec3::new(m.texture_offset.x, m.texture_offset.y, 0.0)).unwrap_or_default()))
        .register_fn("set_texture_offset", |x: Dynamic, y: Dynamic| actor_mut(me(), |a| a.mesh.get_or_insert_with(Default::default).texture_offset = crate::math::Vec2::new(num(&x), num(&y))))
        .register_fn("set_texture_offset", |i: INT, x: Dynamic, y: Dynamic| actor_mut(i, |a| a.mesh.get_or_insert_with(Default::default).texture_offset = crate::math::Vec2::new(num(&x), num(&y))));

    fn play_anim(i: INT, name: &str, fade: Option<f32>) -> bool {
        let mut ok = false;
        actor_mut(i, |a| ok = crate::anim::play(a, name, fade));
        if !ok {
            with(|c| {
                let who = c.world.get(id(i)).map(|a| a.name.clone()).unwrap_or_default();
                c.world.print(format!("play_animation: {who} has no clip named '{name}'"));
            });
        }
        ok
    }
    fn set_bone(i: INT, bone: &str, r: Vec3) {
        actor_mut(i, |a| crate::anim::write(a, &crate::anim::Channel::Bone(bone.to_string()), r))
    }
    e.register_fn("play_animation", |n: &str| play_anim(me(), n, None))
        .register_fn("play_animation", |i: INT, n: &str| play_anim(i, n, None))
        .register_fn("play_animation", |i: INT, n: &str, fade: Dynamic| play_anim(i, n, Some(num(&fade))))
        .register_fn("transition_animation", |n: &str, secs: Dynamic| play_anim(me(), n, Some(num(&secs))))
        .register_fn("transition_animation", |i: INT, n: &str, secs: Dynamic| play_anim(i, n, Some(num(&secs))))
        .register_fn("stop_animation", || actor_mut(me(), crate::anim::stop))
        .register_fn("stop_animation", |i: INT| actor_mut(i, crate::anim::stop))
        .register_fn("set_animation_speed", |s: Dynamic| actor_mut(me(), |a| if let Some(c) = a.animation.as_mut() { c.speed = num(&s) }))
        .register_fn("set_animation_speed", |i: INT, s: Dynamic| actor_mut(i, |a| if let Some(c) = a.animation.as_mut() { c.speed = num(&s) }))
        .register_fn("is_animation_playing", || actor(me(), |a| crate::anim::is_playing(a, None)))
        .register_fn("is_animation_playing", |i: INT| actor(i, |a| crate::anim::is_playing(a, None)))
        .register_fn("is_animation_playing", |i: INT, n: &str| actor(i, |a| crate::anim::is_playing(a, Some(n))))
        .register_fn("animation_name", || actor(me(), |a| a.rt.anim.clip.clone().unwrap_or_default()))
        .register_fn("animation_name", |i: INT| actor(i, |a| a.rt.anim.clip.clone().unwrap_or_default()))
        .register_fn("animation_time", || actor(me(), |a| a.rt.anim.time))
        .register_fn("animation_time", |i: INT| actor(i, |a| a.rt.anim.time))
        .register_fn("set_bone_rotation", |b: &str, r: Vec3| set_bone(me(), b, r))
        .register_fn("set_bone_rotation", |i: INT, b: &str, r: Vec3| set_bone(i, b, r))
        .register_fn("set_bone_offset", |b: &str, v: Vec3| actor_mut(me(), |a| crate::anim::write(a, &crate::anim::Channel::BoneOffset(b.to_string()), v)))
        .register_fn("set_bone_offset", |i: INT, b: &str, v: Vec3| actor_mut(i, |a| crate::anim::write(a, &crate::anim::Channel::BoneOffset(b.to_string()), v)))
        .register_fn("set_bone_offset", |i: INT, b: &str, x: Dynamic, y: Dynamic, z: Dynamic| {
            let v = Vec3::new(num(&x), num(&y), num(&z));
            actor_mut(i, |a| crate::anim::write(a, &crate::anim::Channel::BoneOffset(b.to_string()), v))
        })
        .register_fn("bone_offset", |b: &str| actor(me(), |a| crate::anim::read(a, &crate::anim::Channel::BoneOffset(b.to_string())).unwrap_or_default()))
        .register_fn("bone_offset", |i: INT, b: &str| actor(i, |a| crate::anim::read(a, &crate::anim::Channel::BoneOffset(b.to_string())).unwrap_or_default()))
        .register_fn("bone_rotation", |b: &str| actor(me(), |a| crate::anim::read(a, &crate::anim::Channel::Bone(b.to_string())).unwrap_or_default()))
        .register_fn("bone_rotation", |i: INT, b: &str| actor(i, |a| crate::anim::read(a, &crate::anim::Channel::Bone(b.to_string())).unwrap_or_default()))
        .register_fn("bone_position", |b: &str| actor(me(), |a| bone_tip(a, b)))
        .register_fn("bone_position", |i: INT, b: &str| actor(i, |a| bone_tip(a, b)));

    fn ui_mut(i: INT, f: impl FnOnce(&mut crate::ui_actor::UiComponent)) {
        actor_mut(i, |a| {
            if let Some(u) = a.ui.as_mut() {
                f(u)
            }
        })
    }
    e.register_fn("set_text", |t: Dynamic| ui_mut(me(), |u| u.text = t.to_string()))
        .register_fn("set_text", |i: INT, t: Dynamic| ui_mut(i, |u| u.text = t.to_string()))
        .register_fn("get_text", || actor(me(), |a| a.ui.as_ref().map(|u| u.text.clone()).unwrap_or_default()))
        .register_fn("get_text", |i: INT| actor(i, |a| a.ui.as_ref().map(|u| u.text.clone()).unwrap_or_default()))
        .register_fn("set_ui_offset", |x: Dynamic, y: Dynamic| ui_mut(me(), |u| u.offset = crate::math::Vec2::new(num(&x), num(&y))))
        .register_fn("set_ui_offset", |i: INT, x: Dynamic, y: Dynamic| ui_mut(i, |u| u.offset = crate::math::Vec2::new(num(&x), num(&y))))
        .register_fn("ui_offset", || actor(me(), |a| a.ui.as_ref().map(|u| Vec3::new(u.offset.x, u.offset.y, 0.0)).unwrap_or_default()))
        .register_fn("ui_offset", |i: INT| actor(i, |a| a.ui.as_ref().map(|u| Vec3::new(u.offset.x, u.offset.y, 0.0)).unwrap_or_default()))
        .register_fn("set_ui_size", |w: Dynamic, h: Dynamic| ui_mut(me(), |u| u.size = crate::math::Vec2::new(num(&w), num(&h))))
        .register_fn("set_ui_size", |i: INT, w: Dynamic, h: Dynamic| ui_mut(i, |u| u.size = crate::math::Vec2::new(num(&w), num(&h))))
        .register_fn("set_ui_color", |r: Dynamic, g: Dynamic, b: Dynamic| ui_mut(me(), |u| u.color = Color::rgb(num(&r), num(&g), num(&b))))
        .register_fn("set_ui_color", |i: INT, r: Dynamic, g: Dynamic, b: Dynamic| ui_mut(i, |u| u.color = Color::rgb(num(&r), num(&g), num(&b))))
        .register_fn("set_opacity", |o: Dynamic| ui_mut(me(), |u| u.opacity = num(&o).clamp(0.0, 1.0)))
        .register_fn("set_opacity", |i: INT, o: Dynamic| ui_mut(i, |u| u.opacity = num(&o).clamp(0.0, 1.0)))
        .register_fn("set_image", |p: &str| ui_mut(me(), |u| u.image = Some(p.to_string())))
        .register_fn("set_image", |i: INT, p: &str| ui_mut(i, |u| u.image = Some(p.to_string())))
        .register_fn("set_ui_velocity", |x: Dynamic, y: Dynamic| ui_mut(me(), |u| u.velocity = crate::math::Vec2::new(num(&x), num(&y))))
        .register_fn("set_ui_velocity", |i: INT, x: Dynamic, y: Dynamic| ui_mut(i, |u| u.velocity = crate::math::Vec2::new(num(&x), num(&y))))
        .register_fn("set_ui_tiling", |x: bool, y: bool| ui_mut(me(), |u| (u.tile_x, u.tile_y) = (x, y)))
        .register_fn("set_ui_tiling", |i: INT, x: bool, y: bool| ui_mut(i, |u| (u.tile_x, u.tile_y) = (x, y)))
        .register_fn("set_ui_flip", |x: bool, y: bool| ui_mut(me(), |u| (u.flip_x, u.flip_y) = (x, y)))
        .register_fn("set_ui_flip", |i: INT, x: bool, y: bool| ui_mut(i, |u| (u.flip_x, u.flip_y) = (x, y)))
        .register_fn("set_ui_angle", |d: Dynamic| ui_mut(me(), |u| u.angle = num(&d)))
        .register_fn("set_ui_angle", |i: INT, d: Dynamic| ui_mut(i, |u| u.angle = num(&d)))
        .register_fn("ui_angle", || actor(me(), |a| a.ui.as_ref().map_or(0.0, |u| u.angle)))
        .register_fn("ui_angle", |i: INT| actor(i, |a| a.ui.as_ref().map_or(0.0, |u| u.angle)))
        .register_fn("set_ui_blur", |b: Dynamic| ui_mut(me(), |u| u.blur = num(&b).max(0.0)))
        .register_fn("set_ui_blur", |i: INT, b: Dynamic| ui_mut(i, |u| u.blur = num(&b).max(0.0)))
        .register_fn("set_ui_layer", |n: INT| ui_mut(me(), |u| u.layer = n as i32))
        .register_fn("set_ui_layer", |i: INT, n: INT| ui_mut(i, |u| u.layer = n as i32))
        .register_fn("ui_layer", || actor(me(), |a| a.ui.as_ref().map_or(0, |u| u.layer as INT)))
        .register_fn("ui_layer", |i: INT| actor(i, |a| a.ui.as_ref().map_or(0, |u| u.layer as INT)))
        .register_fn("set_ui_blend", |m: &str| {
            let m = blend_mode(m);
            ui_mut(me(), |u| u.blend = m)
        })
        .register_fn("set_ui_blend", |i: INT, m: &str| {
            let m = blend_mode(m);
            ui_mut(i, |u| u.blend = m)
        })
        .register_fn("set_ui_radius", |r: Dynamic| ui_mut(me(), |u| u.corner_radius = num(&r).max(0.0)))
        .register_fn("set_ui_radius", |i: INT, r: Dynamic| ui_mut(i, |u| u.corner_radius = num(&r).max(0.0)));
    fn blend_mode(name: &str) -> crate::ui_blend::BlendMode {
        use crate::ui_blend::BlendMode;
        match name.to_lowercase().as_str() {
            "add" => BlendMode::Add,
            "multiply" => BlendMode::Multiply,
            "screen" => BlendMode::Screen,
            _ => BlendMode::Normal,
        }
    }

    e.register_fn("velocity", || with(|c| c.velocity()))
        .register_fn("velocity", |i: INT| actor(i, |a| a.physics.as_ref().map(|p| p.velocity).unwrap_or_default()))
        .register_fn("set_velocity", |v: Vec3| with(|c| c.set_velocity(v)))
        .register_fn("set_velocity", |i: INT, v: Vec3| {
            actor_mut(i, |a| {
                if let Some(p) = a.physics.as_mut() {
                    p.velocity = v
                }
            })
        })
        .register_fn("grounded", || with(|c| c.grounded()))
        .register_fn("grounded", |i: INT| actor(i, |a| a.rt.grounded));

    e.register_fn("get_var", |n: &str, d: Dynamic| with(|c| c.var(n, num(&d))))
        .register_fn("get_var", |i: INT, n: &str, d: Dynamic| {
            let d = num(&d);
            actor(i, |a| a.vars.get(n).copied().unwrap_or(d))
        })
        .register_fn("set_var", |n: &str, v: Dynamic| with(|c| c.set_var(n, num(&v))))
        .register_fn("set_var", |i: INT, n: &str, v: Dynamic| actor_mut(i, |a| _ = a.vars.insert(n.to_string(), num(&v))))
        .register_fn("get_global", |n: &str| with(|c| c.world.var(n)))
        .register_fn("set_global", |n: &str, v: Dynamic| with(|c| c.world.set_var(n, num(&v))));

    e.register_fn("key_down", |k: &str| key(k).is_some_and(|k| with(|c| c.key_down(k))))
        .register_fn("key_pressed", |k: &str| key(k).is_some_and(|k| with(|c| c.key_pressed(k))))
        .register_fn("mouse_down", |b: &str| mouse(b).is_some_and(|b| with(|c| c.mouse_down(b))))
        .register_fn("mouse_pressed", |b: &str| mouse(b).is_some_and(|b| with(|c| c.input.mouse_pressed(b))))
        .register_fn("action_down", |a: &str| with(|c| c.action_down(a)))
        .register_fn("action_pressed", |a: &str| with(|c| c.action_pressed(a)));

    fn under_cursor(c: &Ctx) -> Vec<ActorId> {
        let p = c.input.mouse_pos;
        let v = c.world.view_size;
        if c.input.captured || p.x < 0.0 || p.y < 0.0 || p.x > v.x || p.y > v.y {
            return Vec::new();
        }
        c.world.ui_at(p).collect()
    }
    e.register_fn("mouse_position", || {
        with(|c| {
            let s = (c.world.view_size.y / 1080.0).max(1e-3);
            Vec3::new(c.input.mouse_pos.x / s, c.input.mouse_pos.y / s, 0.0)
        })
    })
    .register_fn("is_hovered", || with(|c| under_cursor(c).contains(&c.id)))
    .register_fn("is_hovered", |i: INT| with(|c| under_cursor(c).contains(&id(i))))
    .register_fn("hovered", || with(|c| some_id(under_cursor(c).first().copied())))
    .register_fn("show_cursor", || with(|c| c.world.cursor_override = Some(true)))
    .register_fn("hide_cursor", || with(|c| c.world.cursor_override = Some(false)))
    .register_fn("cursor_visible", || with(|c| c.world.cursor_shown()));

    fn sound(path: &str, volume: f32, pitch: f32) -> INT {
        match crate::audio::play(path, volume, pitch, false) {
            Ok(id) => id as INT,
            Err(e) => {
                with(|c| c.world.print(e));
                -1
            }
        }
    }
    fn music(path: &str, fade: f32, volume: f32) {
        if let Err(e) = crate::audio::play_music(path, volume, fade, true) {
            with(|c| c.world.print(e));
        }
    }
    fn play_own(i: INT) {
        with(|c| {
            let Some(a) = c.world.get(id(i)) else { return };
            let Some(comp) = a.audio.clone() else {
                let name = a.name.clone();
                c.world.print(format!("play_audio: {name} has no Sound component"));
                return;
            };
            if let Err(e) = crate::audio::play_actor(id(i), &comp) {
                c.world.print(e);
            }
        })
    }
    fn sound_at(path: &str, at: Vec3, volume: f32, pitch: f32, range: f32) -> INT {
        match crate::audio::play_at(path, at, volume, pitch, range) {
            Ok(id) => id as INT,
            Err(e) => {
                with(|c| c.world.print(e));
                -1
            }
        }
    }
    e.register_fn("play_sound", |p: &str| sound(p, 1.0, 1.0))
        .register_fn("play_sound_at", |p: &str, at: Vec3| sound_at(p, at, 1.0, 1.0, 20.0))
        .register_fn("play_sound_at", |p: &str, at: Vec3, v: Dynamic| sound_at(p, at, num(&v), 1.0, 20.0))
        .register_fn("play_sound_at", |p: &str, at: Vec3, v: Dynamic, range: Dynamic| sound_at(p, at, num(&v), 1.0, num(&range)))
        .register_fn("play_sound_at", |p: &str, at: Vec3, v: Dynamic, range: Dynamic, pitch: Dynamic| sound_at(p, at, num(&v), num(&pitch), num(&range)))
        .register_fn("play_sound", |p: &str, v: Dynamic| sound(p, num(&v), 1.0))
        .register_fn("play_sound", |p: &str, v: Dynamic, pitch: Dynamic| sound(p, num(&v), num(&pitch)))
        .register_fn("stop_sound", |s: INT| crate::audio::stop(s.max(0) as u64, 0.0))
        .register_fn("stop_sound", |s: INT, fade: Dynamic| crate::audio::stop(s.max(0) as u64, num(&fade)))
        .register_fn("sound_playing", |s: INT| s >= 0 && crate::audio::is_playing(s as u64))
        .register_fn("play_music", |p: &str| music(p, 0.0, 1.0))
        .register_fn("play_music", |p: &str, fade: Dynamic| music(p, num(&fade), 1.0))
        .register_fn("play_music", |p: &str, fade: Dynamic, v: Dynamic| music(p, num(&fade), num(&v)))
        .register_fn("stop_music", || crate::audio::stop_music(0.0))
        .register_fn("stop_music", |fade: Dynamic| crate::audio::stop_music(num(&fade)))
        .register_fn("music_playing", crate::audio::music_playing)
        .register_fn("set_music_volume", |v: Dynamic| crate::audio::set_music_volume(num(&v)))
        .register_fn("set_master_volume", |v: Dynamic| crate::audio::set_master_volume(num(&v)))
        .register_fn("play_audio", || play_own(me()))
        .register_fn("play_audio", play_own)
        .register_fn("stop_audio", || crate::audio::stop_actor(id(me()), 0.0))
        .register_fn("stop_audio", |i: INT| crate::audio::stop_actor(id(i), 0.0))
        .register_fn("stop_audio", |i: INT, fade: Dynamic| crate::audio::stop_actor(id(i), num(&fade)))
        .register_fn("audio_playing", || crate::audio::actor_playing(id(me())))
        .register_fn("audio_playing", |i: INT| crate::audio::actor_playing(id(i)))
        .register_fn("set_audio_volume", |v: Dynamic| {
            let v = num(&v);
            actor_mut(me(), |a| a.audio.iter_mut().for_each(|c| c.volume = v));
            crate::audio::set_actor_volume(id(me()), v);
        })
        .register_fn("set_audio_volume", |i: INT, v: Dynamic| {
            let v = num(&v);
            actor_mut(i, |a| a.audio.iter_mut().for_each(|c| c.volume = v));
            crate::audio::set_actor_volume(id(i), v);
        })
        .register_fn("set_audio_sound", |i: INT, p: &str| actor_mut(i, |a| a.audio.iter_mut().for_each(|c| c.sound = Some(p.to_string()))));

    e.register_fn("find", |n: &str| with(|c| some_id(c.find(n))))
        .register_fn("find_tagged", |t: &str| with(|c| c.find_tagged(t).into_iter().map(|i| Dynamic::from_int(i.0 as INT)).collect::<Array>()))
        .register_fn("player", || with(|c| some_id(c.player())))
        .register_fn("spawn_prefab", |prefab: &str, p: Vec3| with(|c| some_id(c.spawn_prefab(prefab, p))))
        .register_fn("destroy", |i: INT| with(|c| c.destroy(id(i))))
        .register_fn("destroy_self", || with(|c| c.destroy_self()))
        .register_fn("respawn", || with(|c| c.respawn(c.id)))
        .register_fn("respawn", |i: INT| with(|c| c.respawn(id(i))));

    e.register_fn("is_looked_at", || with(|c| c.is_looked_at()))
        .register_fn("is_looked_at", |m: Dynamic| with(|c| c.is_looked_at_within(num(&m))))
        .register_fn("looking_at", || with(|c| some_id(c.looking_at().map(|l| l.0))))
        .register_fn("aim_origin", || with(|c| c.world.aim.0))
        .register_fn("aim_direction", || with(|c| c.world.aim.1))
        .register_fn("prompt", |t: &str| with(|c| c.prompt(t)));

    e.register_fn("add_score", |n: INT| with(|c| c.add_score(n as i32)))
        .register_fn("score", || with(|c| c.score() as INT))
        .register_fn("hud", |label: &str, v: Dynamic| with(|c| c.hud(label, v)))
        .register_fn("banner", |t: &str| with(|c| c.banner(Some(t))))
        .register_fn("hide_banner", || with(|c| c.banner(None)))
        .register_fn("restart_level", || with(|c| c.restart_level()))
        .register_fn("load_level", |l: &str| with(|c| c.load_level(l)));

    fn hit_map(h: Option<crate::world::RayHit>) -> rhai::Map {
        let mut m = rhai::Map::new();
        m.insert("hit".into(), Dynamic::from_bool(h.is_some()));
        m.insert("actor".into(), Dynamic::from_int(some_id(h.map(|h| h.actor))));
        m.insert("distance".into(), Dynamic::from_float(h.map_or(-1.0, |h| h.distance)));
        m.insert("point".into(), Dynamic::from(h.map_or(Vec3::ZERO, |h| h.point)));
        m.insert("normal".into(), Dynamic::from(h.map_or(Vec3::ZERO, |h| h.normal)));
        m
    }
    fn cast(origin: Vec3, dir: Vec3, max: f32) -> rhai::Map {
        hit_map(with(|c| c.world.raycast(origin, dir, max, &[c.id])))
    }
    e.register_fn("raycast", |o: Vec3, d: Vec3| cast(o, d, 1000.0))
        .register_fn("raycast", |o: Vec3, d: Vec3, max: Dynamic| cast(o, d, num(&max)))
        .register_fn("line_of_sight", |a: INT, b: INT| {
            with(|c| {
                let (Some(pa), Some(pb)) = (c.world.position(id(a)), c.world.position(id(b))) else { return false };
                let d = pb - pa;
                c.world.raycast(pa, d, d.length(), &[id(a), id(b)]).is_none()
            })
        })
        .register_fn("ground_height", |p: Vec3| {
            with(|c| c.world.raycast(p + Vec3::Y * 500.0, Vec3::NEG_Y, 2000.0, &[c.id]).map_or(f32::NEG_INFINITY, |h| h.point.y))
        });

    fn report_err(r: Result<(), String>) -> bool {
        match r {
            Ok(()) => true,
            Err(e) => {
                with(|c| c.world.print(e));
                false
            }
        }
    }
    e.register_fn("save_game", |slot: &str| report_err(with(|c| Some(crate::save::save(c.world, slot))).unwrap_or(Ok(()))))
        .register_fn("load_game", |slot: &str| {
            if !crate::save::exists(slot) {
                with(|c| c.world.print(format!("No saved game called '{slot}'")));
                return false;
            }
            with(|c| c.world.pending_load = Some(slot.to_string()));
            true
        })
        .register_fn("has_save", crate::save::exists)
        .register_fn("delete_save", crate::save::delete)
        .register_fn("save_slots", || crate::save::slots().into_iter().map(Dynamic::from).collect::<Array>())
        .register_fn("save_value", |k: &str, v: Dynamic| report_err(crate::save::set_value(k, v.to_string())))
        .register_fn("load_value", |k: &str, default: Dynamic| match crate::save::values().get(k) {
            Some(s) => s.parse::<f32>().map(Dynamic::from_float).unwrap_or_else(|_| Dynamic::from(s.clone())),
            None => default,
        });

    fn pad(name: &str) -> Option<crate::gamepad::Pad> {
        let p = crate::gamepad::Pad::from_name(name);
        if p.is_none() {
            with(|c| c.world.print(format!("Unknown gamepad button '{name}'. Try A, B, X, Y, LB, RB, LT, RT, Start, Back, LS, RS, DpadUp...")));
        }
        p
    }
    e.register_fn("gamepad_connected", || with(|c| c.input.pad.connected))
        .register_fn("gamepad_name", || with(|c| c.input.pad.name.clone()))
        .register_fn("gamepad_down", |b: &str| pad(b).is_some_and(|b| with(|c| c.input.pad_down(b))))
        .register_fn("gamepad_pressed", |b: &str| pad(b).is_some_and(|b| with(|c| c.input.pad_pressed(b))))
        .register_fn("gamepad_stick", |s: &str| {
            with(|c| {
                let v = if s.eq_ignore_ascii_case("right") { c.input.pad.right } else { c.input.pad.left };
                Vec3::new(v.x, v.y, 0.0)
            })
        })
        .register_fn("gamepad_trigger", |s: &str| with(|c| if s.eq_ignore_ascii_case("left") { c.input.pad.left_trigger } else { c.input.pad.right_trigger }))
        .register_fn("rumble", |s: Dynamic, secs: Dynamic| crate::gamepad::rumble(num(&s), num(&secs)));

    fn spawn_fx(preset: &str, at: Vec3, seconds: f32) -> INT {
        let Some(p) = crate::particles::ParticlePreset::from_name(preset) else {
            with(|c| c.world.print(format!("spawn_particles: no preset '{preset}'. Try Smoke, Fire, Sparks, Dust, Rain, Snow, Explosion, Magic")));
            return -1;
        };
        let comp = p.make();
        let mut a = Actor::new(p.name()).at(at.x, at.y, at.z).collision(crate::actor::Collision::None);
        let life = if !comp.looping { comp.lifetime * 1.3 + 0.3 } else { seconds };
        if life > 0.0 {
            a.behaviors.push(crate::behavior::Behavior::Lifetime { seconds: life });
        }
        a.particles = Some(comp);
        with(|c| c.world.spawn(a).0 as INT)
    }
    e.register_fn("emit_particles", |n: INT| actor_mut(me(), |a| a.rt.emitter.burst(n.max(0) as u32)))
        .register_fn("emit_particles", |i: INT, n: INT| actor_mut(i, |a| a.rt.emitter.burst(n.max(0) as u32)))
        .register_fn("set_particles", |on: bool| actor_mut(me(), |a| a.particles.iter_mut().for_each(|p| p.enabled = on)))
        .register_fn("set_particles", |i: INT, on: bool| actor_mut(i, |a| a.particles.iter_mut().for_each(|p| p.enabled = on)))
        .register_fn("spawn_particles", |p: &str, at: Vec3| spawn_fx(p, at, 0.0))
        .register_fn("spawn_particles", |p: &str, at: Vec3, secs: Dynamic| spawn_fx(p, at, num(&secs)));

    fn walk(i: INT, to: Vec3, speed: f32) -> bool {
        with(|c| {
            let Some(from) = c.world.position(id(i)) else { return false };
            let path = c.world.nav_path(from, to);
            let ok = path.is_some();
            if let Some(a) = c.world.get_mut(id(i)) {
                a.rt.path = path.map(|p| (to, p, speed));
            }
            ok
        })
    }
    e.register_fn("find_path", |from: Vec3, to: Vec3| with(|c| c.world.nav_path(from, to).unwrap_or_default().into_iter().map(Dynamic::from).collect::<Array>()))
        .register_fn("walk_to", |to: Vec3, s: Dynamic| walk(me(), to, num(&s)))
        .register_fn("walk_to", |i: INT, to: Vec3, s: Dynamic| walk(i, to, num(&s)))
        .register_fn("stop_walking", || actor_mut(me(), |a| a.rt.path = None))
        .register_fn("stop_walking", |i: INT| actor_mut(i, |a| a.rt.path = None))
        .register_fn("is_walking", || actor(me(), |a| a.rt.path.is_some()))
        .register_fn("is_walking", |i: INT| actor(i, |a| a.rt.path.is_some()));

    fn decal(tex: &str, at: Vec3, normal: Vec3, size: f32, secs: f32) -> INT {
        let n = normal.normalize_or(Vec3::Y);
        let q = crate::math::Quat::from_rotation_arc(Vec3::Y, n);
        let (y, x, z) = q.to_euler(crate::math::EulerRot::YXZ);
        let p = at + n * 0.012;
        let mut a = Actor::plane("Decal").at(p.x, p.y, p.z).rotated(x.to_degrees(), y.to_degrees(), z.to_degrees()).scaled(size, 1.0, size).collision(crate::actor::Collision::None).tag("Decal");
        if let Some(m) = a.mesh.as_mut() {
            m.texture = Some(tex.to_string());
            m.color = Color::WHITE;
            m.opacity = 0.99;
            m.roughness = 0.9;
            m.texture_size = size.max(0.01);
        }
        if secs > 0.0 {
            a.behaviors.push(crate::behavior::Behavior::Lifetime { seconds: secs });
        }
        with(|c| c.world.spawn(a).0 as INT)
    }
    e.register_fn("spawn_decal", |t: &str, at: Vec3, n: Vec3, size: Dynamic| decal(t, at, n, num(&size), 0.0))
        .register_fn("spawn_decal", |t: &str, at: Vec3, n: Vec3, size: Dynamic, secs: Dynamic| decal(t, at, n, num(&size), num(&secs)));

    e.register_fn("ragdoll", || actor_mut(me(), |a| crate::ragdoll::start(a, Vec3::ZERO)))
        .register_fn("ragdoll", |i: INT| actor_mut(i, |a| crate::ragdoll::start(a, Vec3::ZERO)))
        .register_fn("ragdoll", |i: INT, push: Vec3| actor_mut(i, |a| crate::ragdoll::start(a, push)))
        .register_fn("stop_ragdoll", || actor_mut(me(), crate::ragdoll::stop))
        .register_fn("stop_ragdoll", |i: INT| actor_mut(i, crate::ragdoll::stop))
        .register_fn("is_ragdoll", || actor(me(), |a| a.rt.ragdoll.is_some()))
        .register_fn("is_ragdoll", |i: INT| actor(i, |a| a.rt.ragdoll.is_some()));

    e.register_fn("set_animation_blend", |n: &str, w: Dynamic| actor_mut(me(), |a| a.rt.anim.blend = Some((n.to_string(), num(&w)))))
        .register_fn("set_animation_blend", |i: INT, n: &str, w: Dynamic| actor_mut(i, |a| a.rt.anim.blend = Some((n.to_string(), num(&w)))))
        .register_fn("clear_animation_blend", || actor_mut(me(), |a| a.rt.anim.blend = None))
        .register_fn("clear_animation_blend", |i: INT| actor_mut(i, |a| a.rt.anim.blend = None));

    e.register_fn("ui_value", || actor(me(), |a| a.ui.as_ref().map_or(0.0, |u| u.value)))
        .register_fn("ui_value", |i: INT| actor(i, |a| a.ui.as_ref().map_or(0.0, |u| u.value)))
        .register_fn("set_ui_value", |v: Dynamic| ui_mut(me(), |u| u.value = num(&v).clamp(0.0, 1.0)))
        .register_fn("set_ui_value", |i: INT, v: Dynamic| ui_mut(i, |u| u.value = num(&v).clamp(0.0, 1.0)));
    e
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Input;
    use crate::script::Registry;
    use crate::world::World;

    fn run(code: &str, frames: usize) -> World {
        let ast = Rc::new(compile(code).expect("compiles"));
        let mut world = World::new();
        let id = world.spawn(Actor::cube("Box"));
        world.spawn(Actor::cube("Door").at(5.0, 0.0, 0.0));
        let (input, registry) = (Input::default(), Registry::default());
        let mut s = RhaiScript::new("Test", ast);
        let mut ctx = Ctx { world: &mut world, input: &input, registry: &registry, id, dt: 0.5 };
        s.begin_play(&mut ctx);
        for _ in 0..frames {
            s.tick(&mut ctx);
        }
        assert!(!s.broken, "script failed: {:?}", world.log.join("\n"));
        world
    }

    #[test]
    fn scripts_move_their_actor_and_remember_values() {
        let w = run(
            r#"
            fn begin_play() { this.speed = 2; this.count = 0; }
            fn tick(dt) {
                translate(vec3(0, this.speed * dt, 0));
                rotate(vec3(0, 90 * dt, 0));
                this.count += 1;
                set_var("frames", this.count);
                let door = find("Door");
                if door >= 0 && distance_to(door) > 1 { set_var("door", position(door).x); }
                if find("Nothing") == -1 { hud("Score", score()); }
            }"#,
            3,
        );
        let a = w.find("Box").and_then(|i| w.get(i)).unwrap();
        assert!((a.transform.position.y - 3.0).abs() < 1e-4, "{}", a.transform.position.y);
        assert!((a.transform.rotation.y - 135.0).abs() < 1e-3);
        assert_eq!(a.vars["frames"], 3.0);
        assert_eq!(a.vars["door"], 5.0);
        assert_eq!(w.hud.get("Score").map(String::as_str), Some("0"));
    }

    #[test]
    fn the_help_examples_run() {
        let w = run(
            r#"
            fn begin_play() { this.open = false; }
            fn tick(dt) {
                let p = position(); p.y += 1; set_position(p);
                let v = velocity(); v.y = 8.0; set_velocity(v);
                set_scale(scale() * (1 + dt));
                set_color(1, 0, 0);
                if is_looked_at() || key_pressed("1") || key_down("Space") || mouse_down("Left") || action_pressed("Jump") { print("no"); }
                debug("x = " + PI() + " " + abs(-2.5) + " " + floor(1.5) + " " + sin(0.0) + " " + max(1, 2));
                hud("Score", "Score: " + score());
                let r = random(1, 2); if r < 1 || r > 2 || clamp(5, 0, 3) != 3.0 { print("bad random"); }
                for enemy in find_tagged("Enemy") { hide(enemy); }
                let door = find("Door");
                set_var(door, "hp", 50); if get_var(door, "hp", 0) != 50.0 || get_var("none", 7) != 7.0 || get_global("keys") != 0.0 { print("bad var"); }
                set_global("keys", 2);
                let ball = spawn_prefab("Ball", position() + forward() * 2 + vec3(0, 1, 0));
                if ball >= 0 { set_velocity(ball, forward() * 15); }
                if !this.open && distance(position(), position(door)) > 0 { this.open = true; rotate(vec3(0, 90, 0)); }
            }"#,
            1,
        );
        let door = w.get(w.find("Door").unwrap()).unwrap();
        assert_eq!(door.vars["hp"], 50.0);
        assert_eq!(w.var("keys"), 2.0);
        assert!(!w.log.iter().any(|l| l.contains("bad") || l == "no"), "{:?}", w.log);
        assert!(w.log.iter().any(|l| l.starts_with("x = 3.14")), "{:?}", w.log);
        assert!(w.actors.iter().any(|a| a.name.contains("Ball")));
    }

    #[test]
    fn scripts_change_ui_actors() {
        let ast = Rc::new(
            compile(
                r#"fn tick(dt) {
                    let label = find("Label");
                    set_text(label, "Score: " + 5);
                    set_ui_offset(label, 10, -20);
                    set_opacity(label, 0.5);
                    set_ui_color(label, 1, 0, 0);
                    set_ui_velocity(label, 30, 0);
                    set_ui_tiling(label, true, false);
                    set_ui_angle(label, ui_angle(label) + 45);
                    set_ui_layer(label, 7);
                    set_ui_blend(label, "Add");
                    if get_text(label) != "Score: 5" { print("bad text"); }
                    hide(label);
                }"#,
            )
            .unwrap(),
        );
        let mut world = World::new();
        let id = world.spawn(Actor::cube("Box"));
        let label = world.spawn(Actor::new("Label").with_ui(crate::ui_actor::UiComponent::text("Score: 0")));
        let (input, registry) = (Input::default(), Registry::default());
        let mut s = RhaiScript::new("UiTest", ast);
        s.tick(&mut Ctx { world: &mut world, input: &input, registry: &registry, id, dt: 0.1 });
        assert!(!s.broken, "{:?}", world.log);
        let a = world.get(label).unwrap();
        let u = a.ui.as_ref().unwrap();
        assert_eq!(u.text, "Score: 5");
        assert_eq!(u.offset, crate::math::Vec2::new(10.0, -20.0));
        assert_eq!(u.opacity, 0.5);
        assert_eq!(u.velocity, crate::math::Vec2::new(30.0, 0.0));
        assert!(u.tile_x && !u.tile_y);
        assert_eq!(u.angle, 45.0);
        assert_eq!(u.layer, 7);
        assert_eq!(u.blend, crate::ui_blend::BlendMode::Add);
        assert_eq!(u.color, Color::rgb(1.0, 0.0, 0.0));
        assert!(a.hidden_in_game);
        assert!(!world.log.iter().any(|l| l.contains("bad")));
    }

    #[test]
    fn sound_functions_work_without_files() {
        let ast = Rc::new(
            compile(
                r#"fn tick(dt) {
                    let s = play_sound("Sounds/none.mp3", 0.5, 1.2);
                    set_var("id", s);
                    if !sound_playing(s) { set_var("idle", 1); }
                    stop_sound(s, 0.5);
                    play_music("Sounds/none.ogg", 1.0);
                    if !music_playing() { set_var("quiet", 1); }
                    stop_music(0.5);
                    set_audio_volume(0.25);
                    set_audio_sound(me(), "Sounds/other.wav");
                    if !audio_playing() { set_var("off", 1); }
                    stop_audio();
                }"#,
            )
            .unwrap(),
        );
        let mut world = World::new();
        let id = world.spawn(Actor::new("Radio").with_audio(crate::audio::AudioComponent::default()));
        let input = Input::default();
        let registry = Registry::default();
        let mut s = RhaiScript::new("Radio", ast);
        s.tick(&mut Ctx { world: &mut world, input: &input, registry: &registry, id, dt: 0.1 });
        assert!(!s.broken, "{:?}", world.log);
        let a = world.get(id).unwrap();
        assert_eq!(a.vars.get("id"), Some(&-1.0));
        assert_eq!(a.vars.get("idle"), Some(&1.0));
        assert_eq!(a.vars.get("quiet"), Some(&1.0));
        assert_eq!(a.vars.get("off"), Some(&1.0));
        let c = a.audio.as_ref().unwrap();
        assert_eq!((c.volume, c.sound.as_deref()), (0.25, Some("Sounds/other.wav")));
        assert!(world.log.iter().any(|l| l.contains("none.mp3")), "{:?}", world.log);
    }

    #[test]
    fn cursor_functions_and_hover_callbacks() {
        let ast = Rc::new(
            compile(
                r#"let hovers = 0;
                fn on_hover_start() { hovers += 1; set_var("hovers", hovers); }
                fn on_click(button) { if button == "left" { show_cursor(); } }
                fn tick(dt) {
                    if is_hovered() && hovered() == me() { set_var("over", 1); }
                    set_var("mx", mouse_position().x);
                    if cursor_visible() { set_var("shown", 1); }
                }"#,
            )
            .unwrap(),
        );
        let mut world = World::new();
        let id = world.spawn(Actor::new("Button").with_ui(crate::ui_actor::UiComponent::text("Go")));
        world.view_size = crate::math::Vec2::new(960.0, 540.0);
        world.ui_hits = vec![(id, [0.0, 0.0, 200.0, 100.0])];
        let mut input = Input::default();
        input.mouse_pos = crate::math::Vec2::new(50.0, 50.0);
        let registry = Registry::default();
        let mut s = RhaiScript::new("Cursor", ast);
        s.on_hover_start(&mut Ctx { world: &mut world, input: &input, registry: &registry, id, dt: 0.1 });
        s.on_click(&mut Ctx { world: &mut world, input: &input, registry: &registry, id, dt: 0.1 }, MouseButton::Left);
        s.tick(&mut Ctx { world: &mut world, input: &input, registry: &registry, id, dt: 0.1 });
        assert!(!s.broken, "{:?}", world.log);
        let a = world.get(id).unwrap();
        assert_eq!(a.vars.get("hovers"), Some(&1.0));
        assert_eq!(a.vars.get("over"), Some(&1.0));
        assert_eq!(a.vars.get("mx"), Some(&100.0));
        assert_eq!(world.cursor_override, Some(true));
        assert!(world.get(id).unwrap().vars.contains_key("shown"));
        input.captured = true;
        s.tick(&mut Ctx { world: &mut world, input: &input, registry: &registry, id, dt: 0.1 });
        assert!(!s.broken);
    }

    #[test]
    fn scripts_can_scroll_textures() {
        let w = run("fn tick(dt) { let o = texture_offset(); set_texture_offset(o.x + dt, 0.25); }", 2);
        let m = w.get(w.find("Box").unwrap()).unwrap().mesh.clone().unwrap();
        assert_eq!(m.texture_offset, crate::math::Vec2::new(1.0, 0.25));
    }

    #[test]
    fn lerp_is_locked_to_the_frame_rate() {
        let w = run(
            r#"fn tick(dt) {
                set_var("n", lerp(0, 10, 0.01));
                set_var("big", lerp(0, 10, 0.5));     // capped: never overshoots
                set_position(lerp(position(), vec3(10, 0, 0), 0.01));
            }"#,
            1,
        );
        let a = w.get(w.find("Box").unwrap()).unwrap();
        assert!((a.vars["n"] - 3.0).abs() < 1e-4, "{}", a.vars["n"]);
        assert_eq!(a.vars["big"], 10.0);
        assert!((a.transform.position.x - 3.0).abs() < 1e-4);
    }

    #[test]
    fn lerp_factor_scales_with_frame_time() {
        use crate::math::{lerp_factor, lerp_fps};
        assert!((lerp_factor(0.1, 1.0 / 60.0) - 0.1).abs() < 1e-6);
        assert!((lerp_factor(0.1, 1.0 / 30.0) - 0.2).abs() < 1e-6);
        assert!((lerp_factor(0.1, 1.0 / 120.0) - 0.05).abs() < 1e-6);
        assert_eq!(lerp_factor(0.5, 1.0), 1.0);
        assert!((lerp_fps(0.0, 10.0, 0.1, 1.0 / 60.0) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn top_level_lets_are_the_scripts_memory() {
        let w = run(
            r#"
            let open = false;
            let count = 0;
            let speed = 2.0;

            fn add_one() { count += 1; }       // helper functions see them too

            fn tick(dt) {
                if !open { open = true; }
                add_one();
                set_var("count", count);
                set_var("open", if open { 1 } else { 0 });
                let target = if open { vec3(0, 90, 0) } else { vec3(0, 0, 0) };
                set_rotation(target);
                translate(vec3(0, speed * dt, 0));
            }"#,
            3,
        );
        let a = w.get(w.find("Box").unwrap()).unwrap();
        assert_eq!(a.vars["count"], 3.0);
        assert_eq!(a.vars["open"], 1.0);
        assert_eq!(a.transform.rotation.y, 90.0);
        assert!((a.transform.position.y - 3.0).abs() < 1e-4);
    }

    #[test]
    fn each_actor_has_its_own_copy() {
        let ast = Rc::new(compile("let n = 0; fn tick() { n += 1; set_var(\"n\", n); }").unwrap());
        let mut world = World::new();
        let a = world.spawn(Actor::cube("A"));
        let b = world.spawn(Actor::cube("B"));
        let (input, registry) = (Input::default(), Registry::default());
        let (mut sa, mut sb) = (RhaiScript::new("T", ast.clone()), RhaiScript::new("T", ast));
        for _ in 0..3 {
            sa.tick(&mut Ctx { world: &mut world, input: &input, registry: &registry, id: a, dt: 0.1 });
        }
        sb.tick(&mut Ctx { world: &mut world, input: &input, registry: &registry, id: b, dt: 0.1 });
        assert_eq!(world.get(a).unwrap().vars["n"], 3.0);
        assert_eq!(world.get(b).unwrap().vars["n"], 1.0);
    }

    #[test]
    fn unset_this_values_say_which_one() {
        let ast = Rc::new(compile("fn tick() { if this.open { print(\"x\"); } }").unwrap());
        let mut world = World::new();
        let id = world.spawn(Actor::cube("Box"));
        let (input, registry) = (Input::default(), Registry::default());
        let mut s = RhaiScript::new("Door", ast);
        s.tick(&mut Ctx { world: &mut world, input: &input, registry: &registry, id, dt: 0.1 });
        assert!(world.log.join("\n").contains("open"), "{:?}", world.log);
    }

    #[test]
    fn mistakes_give_the_line() {
        let (msg, line) = check("fn tick(dt) {\n  let x = ;\n}").unwrap_err();
        assert_eq!(line, Some(2), "{msg}");
        assert!(check("fn tick(dt) { print(\"hi\"); }").is_ok());
    }

    #[test]
    fn runtime_errors_stop_the_script_and_are_shown() {
        let ast = Rc::new(compile("fn tick() { let x = nope(); }").unwrap());
        let mut world = World::new();
        let id = world.spawn(Actor::cube("Box"));
        let (input, registry) = (Input::default(), Registry::default());
        let mut s = RhaiScript::new("Bad", ast);
        let mut ctx = Ctx { world: &mut world, input: &input, registry: &registry, id, dt: 0.1 };
        s.tick(&mut ctx);
        s.tick(&mut ctx);
        assert!(s.broken);
        assert!(world.log.join("\n").contains("Script Bad"), "{}", world.log.join("\n"));
    }
}
