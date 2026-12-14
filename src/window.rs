
use three_d as td;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{DeviceEvent, Event, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoop};
use winit::window::CursorGrabMode;

use crate::math::Vec2;

pub(crate) struct Frame<'a> {
    pub input: td::FrameInput,
    pub window: &'a winit::window::Window,
    pub raw_mouse: Vec2,
    pub focused: bool,
    pub dropped: Vec<std::path::PathBuf>,
    pub files_hovering: bool,
    pub close_requested: bool,
}

pub(crate) struct AppWindow {
    window: winit::window::Window,
    event_loop: EventLoop<()>,
    gl: td::WindowedContext,
    ask_before_close: bool,
}

impl AppWindow {
    pub fn open(title: &str) -> AppWindow {
        Self::open_with(WindowOptions::editor(title))
    }

    pub fn open_with(o: WindowOptions) -> AppWindow {
        let event_loop = EventLoop::new();
        let custom = o.icon.as_ref().map(crate::export::make_square);
        let icon = |size: u32| {
            let rgba = match &custom {
                Some(img) => image::imageops::resize(img, size, size, image::imageops::FilterType::Lanczos3).into_raw(),
                None => crate::icon::rgba(size),
            };
            winit::window::Icon::from_rgba(rgba, size, size).ok()
        };
        let mut builder = winit::window::WindowBuilder::new()
            .with_title(&o.title)
            .with_min_inner_size(LogicalSize::new(o.min_size.0 as f64, o.min_size.1 as f64))
            .with_inner_size(LogicalSize::new(o.size.0 as f64, o.size.1 as f64))
            .with_resizable(o.resizable)
            .with_maximized(o.maximized)
            .with_visible(false)
            .with_window_icon(icon(32));
        if !o.resizable {
            builder = builder.with_enabled_buttons(winit::window::WindowButtons::CLOSE | winit::window::WindowButtons::MINIMIZE);
        }
        if o.fullscreen {
            builder = builder.with_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
        }
        #[cfg(windows)]
        let builder = {
            use winit::platform::windows::WindowBuilderExtWindows;
            builder.with_taskbar_icon(icon(64))
        };
        let window = builder.build(&event_loop).expect("RustEZ: could not open a window");
        let mut settings = td::SurfaceSettings::default();
        settings.vsync = o.vsync;
        let gl = td::WindowedContext::from_winit_window(&window, settings).or_else(|_| {
            settings.multisamples = 0;
            td::WindowedContext::from_winit_window(&window, settings)
        });
        let gl = gl.expect("RustEZ: could not create an OpenGL context");
        let black = |gl: &td::WindowedContext, size: winit::dpi::PhysicalSize<u32>| {
            gl.resize(size);
            td::RenderTarget::screen(gl, size.width.max(1), size.height.max(1)).clear(td::ClearState::color_and_depth(0.0, 0.0, 0.0, 1.0, 1.0));
            let _ = gl.swap_buffers();
        };
        black(&gl, window.inner_size());
        if !o.maximized && !o.fullscreen {
            center(&window);
        }
        window.set_visible(true);
        window.focus_window();
        if o.maximized && !o.fullscreen {
            window.set_maximized(true);
        }
        black(&gl, window.inner_size());
        AppWindow { window, event_loop, gl, ask_before_close: false }
    }

    pub fn ask_before_close(mut self) -> Self {
        self.ask_before_close = true;
        self
    }

    pub fn context(&self) -> td::Context {
        (*self.gl).clone()
    }

    pub fn run(self, mut frame: impl FnMut(Frame) -> bool + 'static) -> ! {
        let AppWindow { window, event_loop, gl, ask_before_close } = self;
        let mut close_requested = false;
        let mut generator = td::FrameInputGenerator::from_winit_window(&window);
        let mut raw = Vec2::ZERO;
        let mut focused = true;
        let mut dropped = Vec::new();
        let mut files_hovering = false;
        event_loop.run(move |event, _, control_flow| match event {
            Event::MainEventsCleared => window.request_redraw(),
            Event::RedrawRequested(_) => {
                let input = generator.generate(&gl);
                let raw_mouse = std::mem::take(&mut raw);
                let dropped = std::mem::take(&mut dropped);
                let close_requested = std::mem::take(&mut close_requested);
                let exit = frame(Frame { input, window: &window, raw_mouse, focused, dropped, files_hovering, close_requested });
                if exit {
                    set_cursor_captured(&window, false);
                    *control_flow = ControlFlow::Exit;
                } else {
                    gl.swap_buffers().expect("swap buffers");
                    *control_flow = ControlFlow::Poll;
                }
            }
            Event::DeviceEvent { event: DeviceEvent::MouseMotion { delta }, .. } => {
                raw += Vec2::new(delta.0 as f32, delta.1 as f32);
            }
            Event::WindowEvent { ref event, .. } => {
                generator.handle_winit_window_event(event);
                match event {
                    WindowEvent::Resized(size) => gl.resize(*size),
                    WindowEvent::ScaleFactorChanged { new_inner_size, .. } => gl.resize(**new_inner_size),
                    WindowEvent::Focused(f) => focused = *f,
                    WindowEvent::HoveredFile(_) => files_hovering = true,
                    WindowEvent::HoveredFileCancelled => files_hovering = false,
                    WindowEvent::DroppedFile(p) => {
                        files_hovering = false;
                        dropped.push(p.clone());
                    }
                    WindowEvent::CloseRequested if ask_before_close => close_requested = true,
                    WindowEvent::CloseRequested => *control_flow = ControlFlow::Exit,
                    _ => {}
                }
            }
            _ => {}
        })
    }
}

pub(crate) fn set_cursor_captured(window: &winit::window::Window, captured: bool) {
    window.set_cursor_visible(!captured);
    if captured {
        if window.set_cursor_grab(CursorGrabMode::Locked).is_err() {
            let _ = window.set_cursor_grab(CursorGrabMode::Confined);
        }
        center_cursor(window);
    } else {
        let _ = window.set_cursor_grab(CursorGrabMode::None);
    }
}

pub(crate) fn center_cursor(window: &winit::window::Window) {
    let size = window.inner_size();
    let _ = window.set_cursor_position(PhysicalPosition::new(size.width as f64 / 2.0, size.height as f64 / 2.0));
}

pub(crate) struct WindowOptions {
    pub title: String,
    pub size: (u32, u32),
    pub min_size: (u32, u32),
    pub fullscreen: bool,
    pub maximized: bool,
    pub resizable: bool,
    pub vsync: bool,
    pub icon: Option<image::RgbaImage>,
}

impl WindowOptions {
    pub fn editor(title: &str) -> Self {
        Self {
            title: title.to_string(),
            size: (1600, 900),
            min_size: (800, 500),
            fullscreen: false,
            maximized: true,
            resizable: true,
            vsync: true,
            icon: None,
        }
    }

    pub fn game(s: &crate::export::GameSettings) -> Self {
        Self {
            title: s.title.clone(),
            size: (s.window_width.max(320), s.window_height.max(240)),
            min_size: (320, 240),
            fullscreen: s.fullscreen,
            maximized: s.maximized,
            resizable: s.resizable,
            vsync: s.vsync,
            icon: s.icon_image(),
        }
    }
}

pub(crate) fn toggle_fullscreen(window: &winit::window::Window) {
    if window.fullscreen().is_some() {
        window.set_fullscreen(None);
    } else {
        window.set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
    }
}

pub(crate) fn hide_own_console() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
            fn FreeConsole() -> i32;
        }
        let mut ids = [0u32; 4];
        unsafe {
            if GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) == 1 {
                FreeConsole();
            }
        }
    }
}

pub(crate) fn center(window: &winit::window::Window) {
    let Some(monitor) = window.current_monitor().or_else(|| window.primary_monitor()) else { return };
    let (m, at, size) = (monitor.size(), monitor.position(), window.outer_size());
    let x = at.x + (m.width as i32 - size.width as i32) / 2;
    let y = at.y + (m.height as i32 - size.height as i32) / 2;
    window.set_outer_position(PhysicalPosition::new(x, y.max(at.y)));
}

pub(crate) fn fit_height(window: &winit::window::Window, height: f64) {
    let scale = window.scale_factor();
    let old = window.inner_size();
    let new_h = (height * scale).round() as u32;
    if new_h.abs_diff(old.height) <= 1 {
        return;
    }
    window.set_inner_size(winit::dpi::PhysicalSize::new(old.width, new_h));
    if let Ok(pos) = window.outer_position() {
        window.set_outer_position(PhysicalPosition::new(pos.x, pos.y + (old.height as i32 - new_h as i32) / 2));
    }
}
