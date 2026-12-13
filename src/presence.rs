use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use discord_rich_presence::activity::{Activity, Assets, Button, Timestamps};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};

pub const APP_ID: &str = "1581811345115054245";
const LARGE_IMAGE: &str = "icon";
const MIN_GAP: Duration = Duration::from_secs(4);
const RETRY: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub details: String,
    pub state: String,
}

pub struct Presence {
    tx: Sender<Status>,
    last: Option<Status>,
}

impl Presence {
    pub fn start() -> Presence {
        let (tx, rx) = channel();
        std::thread::Builder::new().name("discord-presence".into()).spawn(move || run(rx)).ok();
        Presence { tx, last: None }
    }

    pub fn set(&mut self, status: Status) {
        if self.last.as_ref() != Some(&status) {
            let _ = self.tx.send(status.clone());
            self.last = Some(status);
        }
    }
}

fn fit(s: &str) -> String {
    let mut s: String = s.trim().chars().take(120).collect();
    while s.chars().count() < 2 {
        s.push(' ');
    }
    s
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn run(rx: Receiver<Status>) {
    let started = now_ms();
    let version = format!("RustEZ {}", env!("CARGO_PKG_VERSION"));
    let repo = crate::update::repo_url();
    let mut client: Option<DiscordIpcClient> = None;
    let mut last_try: Option<Instant> = None;
    let mut wanted: Option<Status> = None;
    let mut shown: Option<Status> = None;
    let mut last_sent: Option<Instant> = None;
    loop {
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(s) => wanted = Some(s),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        while let Ok(s) = rx.try_recv() {
            wanted = Some(s);
        }
        if client.is_none() && last_try.is_none_or(|t| t.elapsed() >= RETRY) {
            last_try = Some(Instant::now());
            let mut c = DiscordIpcClient::new(APP_ID);
            if c.connect().is_ok() {
                client = Some(c);
                shown = None;
            }
        }
        let Some(c) = client.as_mut() else { continue };
        let Some(status) = wanted.as_ref() else { continue };
        if shown.as_ref() == Some(status) || last_sent.is_some_and(|t| t.elapsed() < MIN_GAP) {
            continue;
        }
        let details = fit(&status.details);
        let state = fit(&status.state);
        let activity = Activity::new()
            .details(details.as_str())
            .state(state.as_str())
            .timestamps(Timestamps::new().start(started))
            .assets(Assets::new().large_image(LARGE_IMAGE).large_text(version.as_str()))
            .buttons(vec![Button::new("Get RustEZ", repo.as_str())]);
        last_sent = Some(Instant::now());
        if c.set_activity(activity).is_ok() {
            shown = Some(status.clone());
        } else {
            let _ = c.close();
            client = None;
        }
    }
    if let Some(mut c) = client {
        let _ = c.clear_activity();
        let _ = c.close();
    }
}
