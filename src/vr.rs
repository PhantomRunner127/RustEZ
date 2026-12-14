use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::actor::Actor;
use crate::anim::{Channel, Clip, Interp, Key, Track};
use crate::math::*;
use crate::model::Model;
use crate::rig::{Bone, Rig};

pub const HEAD: &str = "Head";
pub const HAND_L: &str = "Hand.L";
pub const HAND_R: &str = "Hand.R";
pub const VISOR: &str = "Visor";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub pos: Vec3,
    pub rot: Quat,
    pub valid: bool,
}

impl Default for Pose {
    fn default() -> Self {
        Pose { pos: Vec3::ZERO, rot: Quat::IDENTITY, valid: false }
    }
}

impl Pose {
    pub fn new(pos: Vec3, rot: Quat) -> Pose {
        Pose { pos, rot, valid: true }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub t: f32,
    pub head: Pose,
    pub left: Pose,
    pub right: Pose,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Device {
    pub index: u32,
    pub class: i32,
    pub role: i32,
    pub valid: bool,
    pub pos: Vec3,
}

impl Device {
    pub fn kind(&self) -> &'static str {
        match self.class {
            1 => "Headset",
            2 => "Controller",
            3 => "Tracker",
            4 => "Base station",
            5 => "Display",
            _ => "Device",
        }
    }

    pub fn side(&self) -> &'static str {
        match self.role {
            1 => "left",
            2 => "right",
            3 => "opt-out",
            4 => "treadmill",
            5 => "stylus",
            _ => "no hand set",
        }
    }
}

pub fn pick_hands(devices: &[Device], head: &Pose, by_role: (Option<u32>, Option<u32>)) -> (Option<u32>, Option<u32>) {
    let is_hand = |d: &&Device| d.class == 2;
    let mut pool: Vec<&Device> = devices.iter().filter(is_hand).collect();
    if pool.is_empty() {
        pool = devices.iter().filter(|d| d.class == 3).collect();
    }
    let known = |i: Option<u32>| i.filter(|i| devices.iter().any(|d| d.index == *i && d.class != 1));
    let mut l = known(by_role.0).or_else(|| pool.iter().find(|d| d.role == 1).map(|d| d.index));
    let mut r = known(by_role.1).or_else(|| pool.iter().find(|d| d.role == 2).map(|d| d.index));
    let into_head = Quat::from_rotation_y(-yaw_of(head.rot).to_radians());
    let mut spare: Vec<(f32, u32)> = pool
        .iter()
        .filter(|d| Some(d.index) != l && Some(d.index) != r && d.valid)
        .map(|d| ((into_head * (d.pos - head.pos)).x, d.index))
        .collect();
    spare.sort_by(|a, b| a.0.total_cmp(&b.0));
    match (l, r, spare.len()) {
        (None, None, 2..) => {
            l = Some(spare[0].1);
            r = Some(spare[spare.len() - 1].1);
        }
        (None, None, 1) => {
            if spare[0].0 < 0.0 { l = Some(spare[0].1) } else { r = Some(spare[0].1) }
        }
        (None, Some(_), 1..) => l = Some(spare[0].1),
        (Some(_), None, 1..) => r = Some(spare[spare.len() - 1].1),
        _ => {}
    }
    (l, r)
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub connected: bool,
    pub finished: bool,
    pub message: String,
    pub dll: Option<PathBuf>,
    pub live: Sample,
    pub devices: Vec<Device>,
    pub compositor: Option<Arc<Compositor>>,
    pub hands: [Option<u32>; 2],
}

#[derive(Default)]
struct Shared {
    status: Status,
    recording: Option<Instant>,
    samples: Vec<Sample>,
    rate: f32,
}

pub struct Link {
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Link {
    pub fn connect(rate: f32, scene: bool) -> Link {
        let shared = Arc::new(Mutex::new(Shared { rate, ..Default::default() }));
        shared.lock().unwrap().status.message = "Connecting to SteamVR…".into();
        let stop = Arc::new(AtomicBool::new(false));
        let (s, st) = (shared.clone(), stop.clone());
        let thread = std::thread::Builder::new().name("vr-record".into()).spawn(move || run(s, st, scene)).ok();
        if thread.is_none() {
            let mut g = shared.lock().unwrap();
            g.status.finished = true;
            g.status.message = "Couldn't start the VR thread.".into();
        }
        Link { shared, stop, thread }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn status(&self) -> Status {
        self.lock().status.clone()
    }

    pub fn set_rate(&self, rate: f32) {
        self.lock().rate = rate.clamp(10.0, 120.0);
    }

    pub fn start_recording(&self) {
        let mut g = self.lock();
        g.samples.clear();
        g.recording = Some(Instant::now());
    }

    pub fn is_recording(&self) -> bool {
        self.lock().recording.is_some()
    }

    pub fn recorded(&self) -> (usize, f32) {
        let g = self.lock();
        (g.samples.len(), g.recording.map_or(0.0, |r| r.elapsed().as_secs_f32()))
    }

    pub fn stop_recording(&self) -> Vec<Sample> {
        let mut g = self.lock();
        g.recording = None;
        std::mem::take(&mut g.samples)
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(shared: Arc<Mutex<Shared>>, stop: Arc<AtomicBool>, scene: bool) {
    let set = |f: &dyn Fn(&mut Status)| {
        let mut g = shared.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut g.status);
    };
    let rt = match runtime::Runtime::open(scene) {
        Ok(rt) => rt,
        Err(e) => {
            set(&|s| {
                s.finished = true;
                s.message = e.clone();
            });
            return;
        }
    };
    let dll = rt.dll.clone();
    let comp = rt.compositor.clone();
    set(&|s| {
        s.connected = true;
        s.compositor = comp.clone();
        s.dll = Some(dll.clone());
        s.message = "Connected to SteamVR".into();
    });
    let mut next = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        let (head, left, right, devices, hands) = rt.poll();
        let rate = {
            let mut g = shared.lock().unwrap_or_else(|e| e.into_inner());
            let t = g.recording.map_or(0.0, |r| r.elapsed().as_secs_f32());
            let s = Sample { t, head, left, right };
            g.status.live = s;
            g.status.devices = devices;
            g.status.hands = hands;
            if g.recording.is_some() {
                g.samples.push(s);
            }
            g.rate.clamp(10.0, 120.0)
        };
        next += Duration::from_secs_f32(1.0 / rate);
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else {
            next = now;
        }
    }
    drop(rt);
    set(&|s| {
        s.connected = false;
        s.compositor = None;
        s.finished = true;
        s.message = "Disconnected".into();
    });
}

pub use runtime::Compositor;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eye {
    pub to_head: Pose,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

pub fn find_dll() -> Result<PathBuf, String> {
    let mut tried: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            tried.push(dir.join("openvr_api.dll"));
        }
    }
    let vrpath = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("openvr").join("openvrpaths.vrpath"));
    let mut runtimes: Vec<PathBuf> = Vec::new();
    if let Some(p) = &vrpath {
        if let Ok(text) = std::fs::read_to_string(p) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}')) {
                if let Some(list) = v.get("runtime").and_then(|r| r.as_array()) {
                    runtimes.extend(list.iter().filter_map(|r| r.as_str()).map(PathBuf::from));
                }
            }
        }
    }
    for r in &runtimes {
        tried.push(r.join("bin").join("win64").join("openvr_api.dll"));
        tried.push(r.join("bin").join("openvr_api.dll"));
    }
    if let Some(found) = tried.iter().find(|p| p.is_file()) {
        return Ok(found.clone());
    }
    if runtimes.is_empty() {
        return Err("SteamVR isn't installed (no runtime listed in %LOCALAPPDATA%\\openvr\\openvrpaths.vrpath). Install SteamVR from Steam and run it once.".into());
    }
    Err(format!("Couldn't find openvr_api.dll in SteamVR ({}).", runtimes[0].display()))
}

fn pose_from(m: &[[f32; 4]; 3]) -> (Vec3, Quat) {
    let rot = Mat3::from_cols(
        Vec3::new(m[0][0], m[1][0], m[2][0]),
        Vec3::new(m[0][1], m[1][1], m[2][1]),
        Vec3::new(m[0][2], m[1][2], m[2][2]),
    );
    (Vec3::new(m[0][3], m[1][3], m[2][3]), Quat::from_mat3(&rot).normalize())
}

#[cfg(windows)]
mod runtime {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    }

    const SYSTEM_VERSION: &str = "IVRSystem_026";
    const POSE_FN: usize = 12;
    const ROLE_FN: usize = 18;
    const ROLE_OF_FN: usize = 19;
    const CLASS_FN: usize = 20;
    const MAX_DEVICES: usize = 64;
    const APP_BACKGROUND: i32 = 3;
    const UNIVERSE_STANDING: i32 = 1;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct TrackedPose {
        m: [[f32; 4]; 3],
        velocity: [f32; 3],
        angular: [f32; 3],
        result: i32,
        valid: bool,
        connected: bool,
    }

    type InitFn = unsafe extern "system" fn(*mut i32, i32, *const u8) -> u32;
    type ShutdownFn = unsafe extern "system" fn();
    type InterfaceFn = unsafe extern "system" fn(*const u8, *mut i32) -> *const usize;
    type ValidFn = unsafe extern "system" fn(*const u8) -> bool;
    type ErrorTextFn = unsafe extern "system" fn(i32) -> *const std::ffi::c_char;
    type PosesFn = unsafe extern "system" fn(i32, f32, *mut TrackedPose, u32);
    type RoleFn = unsafe extern "system" fn(i32) -> u32;
    type IndexFn = unsafe extern "system" fn(u32) -> i32;
    type SizeFn = unsafe extern "system" fn(*mut u32, *mut u32);
    type RawFn = unsafe extern "system" fn(i32, *mut f32, *mut f32, *mut f32, *mut f32);
    type EyeHeadFn = unsafe extern "system" fn(i32) -> Matrix34;
    type SpaceFn = unsafe extern "system" fn(i32);
    type WaitFn = unsafe extern "system" fn(*mut TrackedPose, u32, *mut TrackedPose, u32) -> i32;
    type SubmitFn = unsafe extern "system" fn(i32, *const Texture, *const Bounds, i32) -> i32;
    type HandoffFn = unsafe extern "system" fn();

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Matrix34 {
        m: [[f32; 4]; 3],
    }

    #[repr(C)]
    struct Texture {
        handle: *mut c_void,
        kind: i32,
        space: i32,
    }

    #[repr(C)]
    struct Bounds {
        u_min: f32,
        v_min: f32,
        u_max: f32,
        v_max: f32,
    }

    const COMPOSITOR_VERSION: &str = "IVRCompositor_029";
    const APP_SCENE: i32 = 1;

    #[derive(Debug)]
    pub struct Compositor {
        wait: WaitFn,
        submit: SubmitFn,
        handoff: HandoffFn,
        size: SizeFn,
        raw: RawFn,
        eye_head: EyeHeadFn,
    }

    fn blank() -> TrackedPose {
        TrackedPose { m: [[0.0; 4]; 3], velocity: [0.0; 3], angular: [0.0; 3], result: 0, valid: false, connected: false }
    }

    impl Compositor {
        pub fn render_size(&self) -> (u32, u32) {
            let (mut w, mut h) = (0u32, 0u32);
            unsafe { (self.size)(&mut w, &mut h) };
            (w, h)
        }

        pub fn eye(&self, eye: usize) -> Eye {
            let (mut l, mut r, mut t, mut b) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            let m = unsafe {
                (self.raw)(eye as i32, &mut l, &mut r, &mut t, &mut b);
                (self.eye_head)(eye as i32)
            };
            let (pos, rot) = pose_from(&m.m);
            Eye { to_head: Pose::new(pos, rot), left: l, right: r, top: t, bottom: b }
        }

        pub fn wait(&self) -> Option<Vec<Pose>> {
            let mut all = [blank(); MAX_DEVICES];
            let e = unsafe { (self.wait)(all.as_mut_ptr(), MAX_DEVICES as u32, std::ptr::null_mut(), 0) };
            if e != 0 || !all[0].valid {
                return None;
            }
            Some(
                all.iter()
                    .map(|p| {
                        if p.valid {
                            let (pos, rot) = pose_from(&p.m);
                            Pose::new(pos, rot)
                        } else {
                            Pose::default()
                        }
                    })
                    .collect(),
            )
        }

        pub fn submit(&self, eye: usize, gl_texture: u32, bounds: [f32; 4]) -> i32 {
            let tex = Texture { handle: gl_texture as usize as *mut c_void, kind: 1, space: 1 };
            let b = Bounds { u_min: bounds[0], v_min: bounds[1], u_max: bounds[2], v_max: bounds[3] };
            unsafe { (self.submit)(eye as i32, &tex, &b, 0) }
        }

        pub fn handoff(&self) {
            unsafe { (self.handoff)() };
        }
    }


    pub struct Runtime {
        pub dll: PathBuf,
        shutdown: ShutdownFn,
        poses: PosesFn,
        role: RoleFn,
        role_of: IndexFn,
        class: IndexFn,
        pub compositor: Option<Arc<Compositor>>,
    }

    unsafe fn sym(module: *mut c_void, name: &str) -> Result<*mut c_void, String> {
        let c = format!("{name}\0");
        let p = unsafe { GetProcAddress(module, c.as_ptr()) };
        if p.is_null() { Err(format!("openvr_api.dll has no {name}")) } else { Ok(p) }
    }

    fn init_error(code: i32, text: Option<ErrorTextFn>) -> String {
        let english = text
            .map(|f| unsafe { f(code) })
            .filter(|p| !p.is_null())
            .map(|p| unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned())
            .unwrap_or_default();
        let hint = match code {
            121 => "SteamVR isn't running. Start SteamVR with your headset streaming to this PC, then press Connect.",
            108 => "SteamVR can't see a headset. Start streaming from the headset to this PC, then press Connect.",
            100 => "SteamVR isn't installed.",
            _ => "SteamVR refused the connection.",
        };
        if english.is_empty() { format!("{hint} (error {code})") } else { format!("{hint} ({english})") }
    }

    impl Runtime {
        pub fn open(scene: bool) -> Result<Runtime, String> {
            let dll = find_dll()?;
            let wide: Vec<u16> = dll.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
            let module = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), 0x8) };
            if module.is_null() {
                return Err(format!("Couldn't load {}", dll.display()));
            }
            unsafe {
                let init: InitFn = std::mem::transmute(sym(module, "VR_InitInternal2")?);
                let shutdown: ShutdownFn = std::mem::transmute(sym(module, "VR_ShutdownInternal")?);
                let iface: InterfaceFn = std::mem::transmute(sym(module, "VR_GetGenericInterface")?);
                let valid: Option<ValidFn> = sym(module, "VR_IsInterfaceVersionValid").ok().map(|p| std::mem::transmute(p));
                let text: Option<ErrorTextFn> = sym(module, "VR_GetVRInitErrorAsEnglishDescription").ok().map(|p| std::mem::transmute(p));
                let mut err = 0i32;
                init(&mut err, if scene { APP_SCENE } else { APP_BACKGROUND }, std::ptr::null());
                if err != 0 {
                    return Err(init_error(err, text));
                }
                let version = format!("{SYSTEM_VERSION}\0");
                if let Some(valid) = valid {
                    if !valid(version.as_ptr()) {
                        shutdown();
                        return Err(format!("This SteamVR doesn't offer {SYSTEM_VERSION}. Update SteamVR."));
                    }
                }
                let name = format!("FnTable:{SYSTEM_VERSION}\0");
                let mut err = 0i32;
                let table = iface(name.as_ptr(), &mut err);
                if table.is_null() || err != 0 {
                    shutdown();
                    return Err(init_error(err, text));
                }
                let (p, r, ro, c) = (*table.add(POSE_FN), *table.add(ROLE_FN), *table.add(ROLE_OF_FN), *table.add(CLASS_FN));
                if p == 0 || r == 0 || ro == 0 || c == 0 {
                    shutdown();
                    return Err("SteamVR's tracking functions are missing.".into());
                }
                let compositor = if scene {
                    let cv = format!("{COMPOSITOR_VERSION}\0");
                    if valid.is_some_and(|v| !v(cv.as_ptr())) {
                        shutdown();
                        return Err(format!("This SteamVR doesn't offer {COMPOSITOR_VERSION}. Update SteamVR."));
                    }
                    let cname = format!("FnTable:{COMPOSITOR_VERSION}\0");
                    let mut err = 0i32;
                    let ct = iface(cname.as_ptr(), &mut err);
                    if ct.is_null() || err != 0 {
                        shutdown();
                        return Err(init_error(err, text));
                    }
                    let need = [*ct, *ct.add(2), *ct.add(6), *ct.add(8), *table, *table.add(2), *table.add(5)];
                    if need.contains(&0) {
                        shutdown();
                        return Err("SteamVR's display functions are missing.".into());
                    }
                    let space: SpaceFn = std::mem::transmute::<usize, SpaceFn>(need[0]);
                    space(UNIVERSE_STANDING);
                    Some(Arc::new(Compositor {
                        wait: std::mem::transmute::<usize, WaitFn>(need[1]),
                        submit: std::mem::transmute::<usize, SubmitFn>(need[2]),
                        handoff: std::mem::transmute::<usize, HandoffFn>(need[3]),
                        size: std::mem::transmute::<usize, SizeFn>(need[4]),
                        raw: std::mem::transmute::<usize, RawFn>(need[5]),
                        eye_head: std::mem::transmute::<usize, EyeHeadFn>(need[6]),
                    }))
                } else {
                    None
                };
                Ok(Runtime { dll, shutdown, poses: std::mem::transmute::<usize, PosesFn>(p), role: std::mem::transmute::<usize, RoleFn>(r),
                    role_of: std::mem::transmute::<usize, IndexFn>(ro),
                    class: std::mem::transmute::<usize, IndexFn>(c),
                    compositor,
                })
            }
        }

        pub fn poll(&self) -> (Pose, Pose, Pose, Vec<Device>, [Option<u32>; 2]) {
            let blank = TrackedPose { m: [[0.0; 4]; 3], velocity: [0.0; 3], angular: [0.0; 3], result: 0, valid: false, connected: false };
            let mut all = [blank; MAX_DEVICES];
            unsafe { (self.poses)(UNIVERSE_STANDING, 0.0, all.as_mut_ptr(), MAX_DEVICES as u32) };
            let get = |i: u32| -> Pose {
                match all.get(i as usize) {
                    Some(p) if p.valid => {
                        let (pos, rot) = pose_from(&p.m);
                        Pose::new(pos, rot)
                    }
                    _ => Pose::default(),
                }
            };
            let mut devices = Vec::new();
            for i in 0..MAX_DEVICES as u32 {
                let class = unsafe { (self.class)(i) };
                if class == 0 {
                    continue;
                }
                let role = unsafe { (self.role_of)(i) };
                let p = get(i);
                devices.push(Device { index: i, class, role, valid: p.valid, pos: p.pos });
            }
            let ok = |i: u32| (i as usize) < MAX_DEVICES;
            let (l, r) = unsafe { ((self.role)(1), (self.role)(2)) };
            let head = get(0);
            let (l, r) = pick_hands(&devices, &head, (Some(l).filter(|i| ok(*i)), Some(r).filter(|i| ok(*i))));
            let hand = |i: Option<u32>| i.map_or(Pose::default(), get);
            (head, hand(l), hand(r), devices, [l, r])
        }
    }

    impl Drop for Runtime {
        fn drop(&mut self) {
            unsafe { (self.shutdown)() };
        }
    }
}

#[cfg(not(windows))]
mod runtime {
    use super::*;

    #[derive(Debug)]
    pub struct Compositor;

    impl Compositor {
        pub fn render_size(&self) -> (u32, u32) {
            (0, 0)
        }

        pub fn eye(&self, _eye: usize) -> Eye {
            Eye::default()
        }

        pub fn wait(&self) -> Option<Vec<Pose>> {
            None
        }

        pub fn submit(&self, _eye: usize, _gl_texture: u32, _bounds: [f32; 4]) -> i32 {
            1
        }

        pub fn handoff(&self) {}
    }

    pub struct Runtime {
        pub dll: PathBuf,
        pub compositor: Option<Arc<Compositor>>,
    }

    impl Runtime {
        pub fn open(_scene: bool) -> Result<Runtime, String> {
            Err("Recording from VR needs Windows with SteamVR.".into())
        }

        pub fn poll(&self) -> (Pose, Pose, Pose, Vec<Device>, [Option<u32>; 2]) {
            (Pose::default(), Pose::default(), Pose::default(), Vec::new(), [None, None])
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub head: bool,
    pub left: bool,
    pub right: bool,
    pub position: bool,
    pub reduce: bool,
    pub tolerance: f32,
}

impl Default for Options {
    fn default() -> Self {
        Options { head: true, left: true, right: true, position: true, reduce: true, tolerance: 0.5 }
    }
}

pub fn has_rig(a: &Actor, opt: &Options) -> bool {
    let Some(rig) = a.mesh.as_ref().and_then(|m| m.model.as_ref()).and_then(|m| m.rig.as_ref()) else { return false };
    (!opt.head || (rig.find(HEAD).is_some() && rig.find(VISOR).is_some())) && (!opt.left || rig.find(HAND_L).is_some()) && (!opt.right || rig.find(HAND_R).is_some())
}

pub fn ensure_rig(a: &mut Actor, opt: &Options) -> Result<(), String> {
    let Some(mesh) = a.mesh.as_mut() else { return Err(format!("{} has no mesh to put hands on.", a.name)) };
    let shape = mesh.shape;
    let model = mesh.model.get_or_insert_with(|| Model::from_shape(shape));
    let (c, h) = model.bounds();
    let mut rig = model.rig.take().unwrap_or_default();
    if rig.bones.is_empty() {
        rig.bones.push(Bone { name: "Root".into(), parent: None, head: c - Vec3::Y * h.y, tail: c, ..Default::default() });
    }
    if opt.head && rig.find(HEAD).is_none() {
        let head = c + Vec3::Y * (h.y * 0.55);
        rig.bones.push(Bone { name: HEAD.into(), parent: None, head, tail: c + Vec3::Y * h.y, ..Default::default() });
    }
    if let (true, Some(hi), None) = (opt.head, rig.find(HEAD), rig.find(VISOR)) {
        let r = h.z.max(0.05);
        let at = c + Vec3::new(0.0, h.y * 0.7, -r * 0.9);
        model.append(&Model::cuboid(Vec3::new(r * 0.55, r * 0.15, r * 0.18)), at);
        let side = Vec3::X * (r * 0.45);
        rig.bones.push(Bone { name: VISOR.into(), parent: Some(hi), head: at - side, tail: at + side, reach: r * 0.3, ..Default::default() });
    }
    let s = (h.x.min(h.z) * 0.35).max(0.04);
    for (name, side, want) in [(HAND_L, -1.0, opt.left), (HAND_R, 1.0, opt.right)] {
        if !want || rig.find(name).is_some() {
            continue;
        }
        let at = c + Vec3::new(side * (h.x + s * 1.2), 0.0, -h.z * 0.5);
        model.append(&Model::cuboid(Vec3::new(s * 0.45, s * 0.35, s * 0.6)), at);
        rig.bones.push(Bone { name: name.into(), parent: None, head: at, tail: at - Vec3::Z * s, reach: s * 1.2, ..Default::default() });
    }
    model.rig = Some(rig);
    Ok(())
}

fn yaw_of(q: Quat) -> f32 {
    q.to_euler(EulerRot::YXZ).0.to_degrees()
}

fn euler_of(q: Quat) -> Vec3 {
    let (y, x, z) = q.to_euler(EulerRot::YXZ);
    Vec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees())
}

fn wrap180(d: f32) -> f32 {
    let r = (d + 180.0).rem_euclid(360.0) - 180.0;
    if r == -180.0 { 180.0 } else { r }
}

fn unwrap(prev: Option<Vec3>, v: Vec3) -> Vec3 {
    match prev {
        Some(p) => p + Vec3::new(wrap180(v.x - p.x), wrap180(v.y - p.y), wrap180(v.z - p.z)),
        None => v,
    }
}

struct Builder {
    tracks: Vec<Track>,
}

impl Builder {
    fn push(&mut self, ch: Channel, t: f32, v: Vec3) {
        let angle = ch.is_angle();
        let tr = match self.tracks.iter().position(|tr| tr.channel == ch) {
            Some(i) => &mut self.tracks[i],
            None => {
                self.tracks.push(Track { channel: ch, keys: Vec::new() });
                self.tracks.last_mut().unwrap()
            }
        };
        let v = if angle { unwrap(tr.keys.last().map(|k| k.v), v) } else { v };
        if tr.keys.last().is_some_and(|k| t - k.t < 1e-4) {
            return;
        }
        tr.keys.push(Key { t, v, ease: None });
    }
}

pub fn reduce_keys(keys: &[Key], tol: f32) -> Vec<Key> {
    if keys.len() <= 2 || tol <= 0.0 {
        return keys.to_vec();
    }
    let mut out = vec![keys[0]];
    let mut a = 0;
    for i in 2..keys.len() {
        let (ka, kb) = (keys[a], keys[i]);
        let span = (kb.t - ka.t).max(1e-6);
        let fits = (a + 1..i).all(|j| {
            let f = (keys[j].t - ka.t) / span;
            let v = ka.v.lerp(kb.v, f);
            (v - keys[j].v).abs().max_element() <= tol
        });
        if !fits {
            out.push(keys[i - 1]);
            a = i - 1;
        }
    }
    out.push(*keys.last().unwrap());
    out
}

pub fn build_clip(a: &Actor, name: &str, samples: &[Sample], opt: &Options) -> Clip {
    let mut clip = Clip::new(name);
    clip.looping = false;
    clip.interp = Interp::Linear;
    let Some(first) = samples.first() else { return clip };
    let t0 = first.t;
    let start = samples.iter().find(|s| s.head.valid).map(|s| s.head);
    let (h0, yaw0) = start.map_or((Vec3::ZERO, 0.0), |p| (p.pos, yaw_of(p.rot)));
    let into_start = Quat::from_rotation_y(-yaw0.to_radians());
    let base = a.transform;
    let scale = base.scale.abs().max(Vec3::splat(1e-3));
    let rig: Option<Rig> = a.mesh.as_ref().and_then(|m| m.model.as_ref()).and_then(|m| m.rig.clone());
    let bone = |n: &str| rig.as_ref().and_then(|r| r.find(n).map(|i| r.bones[i].clone()));
    let head_bone = bone(HEAD);
    let eye = head_bone.as_ref().map_or(Vec3::ZERO, |b| b.head.lerp(b.tail, 0.5));
    let hands = [(HAND_L, opt.left, bone(HAND_L)), (HAND_R, opt.right, bone(HAND_R))];
    let mut b = Builder { tracks: Vec::new() };
    let mut last_yaw = 0.0f32;
    for s in samples {
        let t = s.t - t0;
        let mut body_yaw = 0.0;
        let mut body_d = Vec3::ZERO;
        if s.head.valid {
            let d = into_start * (s.head.pos - h0);
            last_yaw = wrap180(yaw_of(s.head.rot) - yaw0);
            if opt.head {
                body_yaw = last_yaw;
                if opt.position {
                    body_d = Vec3::new(d.x, 0.0, d.z);
                    b.push(Channel::Position, t, base.position + Quat::from_rotation_y(base.rotation.y.to_radians()) * body_d);
                }
                b.push(Channel::Rotation, t, Vec3::new(base.rotation.x, base.rotation.y + body_yaw, base.rotation.z));
                if head_bone.is_some() {
                    let rel = euler_of(Quat::from_rotation_y(-yaw_of(s.head.rot).to_radians()) * s.head.rot);
                    b.push(Channel::Bone(HEAD.into()), t, Vec3::new(rel.x, 0.0, rel.z));
                    if opt.position {
                        b.push(Channel::BoneOffset(HEAD.into()), t, Vec3::new(0.0, d.y / scale.y, 0.0));
                    }
                }
            }
        } else if opt.head {
            body_yaw = last_yaw;
        }
        let body_rot = Quat::from_rotation_y((yaw0 + body_yaw).to_radians());
        for ((name, want, hb), p) in hands.iter().zip([s.left, s.right]) {
            let Some(hb) = hb else { continue };
            if !*want || !p.valid {
                continue;
            }
            let rot = euler_of(body_rot.inverse() * p.rot);
            b.push(Channel::Bone((*name).into()), t, rot);
            if opt.position {
                let c = into_start * (p.pos - h0);
                let rel = Quat::from_rotation_y(-body_yaw.to_radians()) * (c - body_d);
                b.push(Channel::BoneOffset((*name).into()), t, eye + rel / scale - hb.head);
            }
        }
    }
    clip.length = samples.last().map_or(0.0, |s| s.t - t0).max(0.05);
    if opt.reduce {
        for tr in &mut b.tracks {
            let tol = if tr.channel.is_angle() { opt.tolerance } else { opt.tolerance / 100.0 };
            tr.keys = reduce_keys(&tr.keys, tol);
        }
    }
    clip.tracks = b.tracks;
    clip
}

#[cfg(windows)]
pub fn swap_interval(set: i32) -> Option<i32> {
    use std::ffi::c_void;
    #[link(name = "opengl32")]
    unsafe extern "system" {
        fn wglGetProcAddress(name: *const u8) -> *const c_void;
    }
    unsafe {
        let set_fn = wglGetProcAddress(c"wglSwapIntervalEXT".as_ptr().cast());
        if set_fn.is_null() {
            return None;
        }
        let get_fn = wglGetProcAddress(c"wglGetSwapIntervalEXT".as_ptr().cast());
        let prev = if get_fn.is_null() {
            1
        } else {
            let get: unsafe extern "system" fn() -> i32 = std::mem::transmute(get_fn);
            get()
        };
        let apply: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_fn);
        apply(set);
        Some(prev)
    }
}

#[cfg(not(windows))]
pub fn swap_interval(_set: i32) -> Option<i32> {
    None
}

pub fn hand_blocks(a: &Actor) -> Vec<(Mat4, Color)> {
    let Some(mesh) = a.mesh.as_ref() else { return Vec::new() };
    let Some(model) = mesh.model.as_ref() else { return Vec::new() };
    let Some(rig) = model.rig.as_ref() else { return Vec::new() };
    let mats = rig.matrices();
    let base = a.transform.matrix();
    [HAND_L, HAND_R]
        .iter()
        .filter_map(|n| {
            let i = rig.find(n)?;
            let b = &rig.bones[i];
            if b.reach <= 0.0 {
                return None;
            }
            let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
            for p in &model.points {
                if crate::rig::segment_distance(*p, b.head, b.tail) <= b.reach {
                    lo = lo.min(*p);
                    hi = hi.max(*p);
                }
            }
            if lo.x > hi.x {
                return None;
            }
            let block = Mat4::from_translation((lo + hi) * 0.5) * Mat4::from_scale((hi - lo).max(Vec3::splat(1e-3)));
            Some((base * mats[i] * block, mesh.color))
        })
        .collect()
}
