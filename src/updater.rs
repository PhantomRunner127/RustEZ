use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use three_d as td;
use three_d::egui::{self, Color32, RichText};

use crate::update::{self, Asset};
use crate::window::{AppWindow, WindowOptions};

struct Job {
    asset: Asset,
    version: String,
    page: String,
    target: PathBuf,
    wait: Option<u32>,
}

#[derive(Default)]
struct Progress {
    stage: String,
    fraction: Option<f32>,
    error: Option<String>,
    done: bool,
}

fn parse_args() -> Option<Job> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let get = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let url = get("--url")?;
    let name = get("--name").unwrap_or_else(|| url.rsplit('/').next().unwrap_or("update.zip").to_string());
    Some(Job {
        asset: Asset { name, url, size: get("--size").and_then(|s| s.parse().ok()).unwrap_or(0), sha256: get("--sha256") },
        version: get("--version").unwrap_or_default(),
        page: get("--page").unwrap_or_else(|| format!("{}/releases", update::repo_url())),
        target: PathBuf::from(get("--target")?),
        wait: get("--wait").and_then(|s| s.parse().ok()),
    })
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_048_576.0)
}

fn run(job: &Job, p: &Arc<Mutex<Progress>>) -> Result<(), String> {
    let set = |stage: String, fraction: Option<f32>| {
        let mut g = p.lock().unwrap();
        g.stage = stage;
        g.fraction = fraction;
    };
    if let Some(pid) = job.wait {
        set("Waiting for RustEZ to close…".into(), None);
        update::wait_for_exit(pid, 30_000);
    }
    let work = std::env::temp_dir().join(format!("RustEZ-update-{}", job.version));
    std::fs::create_dir_all(&work).map_err(|e| format!("Couldn't make a temporary folder: {e}"))?;
    let zip = work.join(&job.asset.name);
    set(format!("Downloading {}…", job.asset.name), Some(0.0));
    update::download(&job.asset, &zip, |done, total| {
        let f = if total > 0 { done as f32 / total as f32 } else { 0.0 };
        set(format!("Downloading {}…  {} of {}", job.asset.name, mb(done), mb(total)), Some(f));
    })?;
    set("Unzipping…".into(), None);
    let root = update::extract(&zip, &work.join("files"))?;
    set("Installing…".into(), None);
    let n = update::install(&root, &job.target)?;
    let _ = std::fs::remove_dir_all(&work);
    set(format!("Updated {n} files. Opening RustEZ…"), Some(1.0));
    let exe = job.target.join("RustEZ.exe");
    std::process::Command::new(&exe)
        .current_dir(&job.target)
        .spawn()
        .map_err(|e| format!("RustEZ was updated, but couldn't be opened: {e}"))?;
    Ok(())
}

fn start(job: Arc<Job>, p: Arc<Mutex<Progress>>) {
    {
        let mut g = p.lock().unwrap();
        *g = Progress { stage: "Starting…".into(), ..Default::default() };
    }
    std::thread::spawn(move || {
        let result = run(&job, &p);
        let mut g = p.lock().unwrap();
        match result {
            Ok(()) => g.done = true,
            Err(e) => g.error = Some(e),
        }
    });
}

pub fn main() {
    let job = parse_args().map(Arc::new);
    let progress = Arc::new(Mutex::new(Progress::default()));
    if let Some(job) = &job {
        start(job.clone(), progress.clone());
    }
    let window = AppWindow::open_with(WindowOptions {
        title: "RustEZ Updater".into(),
        size: (520, 150),
        min_size: (420, 100),
        fullscreen: false,
        maximized: false,
        resizable: false,
        vsync: true,
        icon: None,
    });
    let context = window.context();
    let mut gui = td::GUI::new(&context);
    let mut done_at: Option<f64> = None;
    let mut content_height = 0.0f32;
    window.run(move |frame| {
        let mut fi = frame.input;
        let mut exit = false;
        let now = fi.accumulated_time;
        gui.update(&mut fi.events, fi.accumulated_time, fi.viewport, fi.device_pixel_ratio, |ui| {
            let ctx = ui.ctx().clone();
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            egui::CentralPanel::default().show_inside(ui, |ui| {
                let r = ui.scope(|ui| {
                ui.add_space(6.0);
                let Some(job) = &job else {
                    ui.heading("RustEZ Updater");
                    ui.add_space(6.0);
                    ui.label("This installs new versions of RustEZ.");
                    ui.label("To update, open RustEZ and use Help > Check for Updates.");
                    ui.add_space(12.0);
                    if ui.button("Close").clicked() {
                        exit = true;
                    }
                    return;
                };
                ui.heading(format!("Updating RustEZ to {}", job.version));
                ui.add_space(10.0);
                let (stage, fraction, error, done) = {
                    let g = progress.lock().unwrap();
                    (g.stage.clone(), g.fraction, g.error.clone(), g.done)
                };
                if let Some(e) = error {
                    ui.label(RichText::new("The update didn't finish.").strong().color(Color32::from_rgb(255, 120, 110)));
                    ui.label(e);
                    ui.label(RichText::new("Your levels and scripts are safe: they're in %APPDATA%\\RustEZ.").weak());
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Try Again").clicked() {
                            start(job.clone(), progress.clone());
                        }
                        if ui.button("Open Releases Page").clicked() {
                            let _ = std::process::Command::new("explorer").arg(&job.page).spawn();
                        }
                        if ui.button("Close").clicked() {
                            exit = true;
                        }
                    });
                    return;
                }
                ui.label(&stage);
                ui.add_space(6.0);
                match fraction {
                    Some(f) => ui.add(egui::ProgressBar::new(f).show_percentage()),
                    None => ui.add(egui::ProgressBar::new(0.0).animate(true)),
                };
                ui.add_space(10.0);
                ui.label(RichText::new("Please don't close this window.").weak());
                if done {
                    let t = *done_at.get_or_insert(now);
                    if now - t > 1200.0 {
                        exit = true;
                    }
                }
                }).response.rect;
                content_height = r.bottom() + 14.0;
            });
        });
        if content_height > 0.0 {
            crate::window::fit_height(frame.window, content_height as f64);
        }
        let screen = fi.screen();
        screen.clear(td::ClearState::color_and_depth(0.08, 0.08, 0.09, 1.0, 1.0));
        screen.write(|| gui.render()).expect("GUI render failed");
        exit
    });
}
