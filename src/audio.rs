
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use serde::{Deserialize, Serialize};

use crate::actor::ActorId;

pub use crate::paths::SOUND_DIR;

pub const EXTENSIONS: [&str; 4] = ["mp3", "ogg", "wav", "flac"];

pub fn is_sound(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.contains(&e.to_lowercase().as_str()))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioComponent {
    pub sound: Option<String>,
    pub volume: f32,
    pub pitch: f32,
    pub looped: bool,
    pub autoplay: bool,
    pub music: bool,
    pub fade_in: f32,
    pub range: f32,
}

impl Default for AudioComponent {
    fn default() -> Self {
        AudioComponent { sound: None, volume: 1.0, pitch: 1.0, looped: false, autoplay: true, music: false, fade_in: 0.0, range: 0.0 }
    }
}

impl AudioComponent {
    pub fn falloff(&self, distance: f32) -> f32 {
        if self.range <= 0.0 {
            return 1.0;
        }
        let k = (1.0 - distance / self.range).clamp(0.0, 1.0);
        k * k
    }
}

pub type SoundId = u64;

struct Voice {
    player: rodio::Player,
    volume: f32,
    distance: f32,
    fade: f32,
    fade_to: f32,
    fade_speed: f32,
    stop_after_fade: bool,
    owner: Option<ActorId>,
    pan: Arc<AtomicU32>,
    place: Option<(crate::math::Vec3, f32)>,
    is_music: bool,
}

impl Voice {
    fn apply(&self, master: f32, music: f32) {
        let channel = if self.is_music { music } else { 1.0 };
        self.player.set_volume(self.volume * self.distance * self.fade * master * channel);
    }
}

#[derive(Default)]
struct Audio {
    device: Option<Option<&'static rodio::MixerDeviceSink>>,
    voices: HashMap<SoundId, Voice>,
    next: SoundId,
    files: HashMap<String, Arc<[u8]>>,
    master: f32,
    music_volume: f32,
    listener: Option<(crate::math::Vec3, crate::math::Vec3)>,
}

thread_local! {
    static AUDIO: RefCell<Audio> = RefCell::new(Audio { master: 1.0, music_volume: 1.0, ..Default::default() });
}

impl Audio {
    fn mixer(&mut self) -> Option<&rodio::mixer::Mixer> {
        let device = self.device.get_or_insert_with(|| match rodio::DeviceSinkBuilder::open_default_sink() {
            Ok(mut d) => {
                d.log_on_drop(false);
                Some(&*Box::leak(Box::new(d)))
            }
            Err(e) => {
                eprintln!("No sound: {e}");
                None
            }
        });
        device.map(|d| d.mixer())
    }

    fn bytes(&mut self, path: &str) -> Result<Arc<[u8]>, String> {
        if let Some(b) = self.files.get(path) {
            return Ok(b.clone());
        }
        let bytes: Arc<[u8]> = crate::pack::read(std::path::Path::new(path)).map_err(|e| format!("Can't read {path}: {e}"))?.into();
        self.files.insert(path.to_string(), bytes.clone());
        Ok(bytes)
    }

    #[allow(clippy::too_many_arguments)]
    fn start(&mut self, path: &str, volume: f32, pitch: f32, looped: bool, fade_in: f32, owner: Option<ActorId>, is_music: bool) -> Result<SoundId, String> {
        let bytes = self.bytes(path)?;
        let Some(mixer) = self.mixer() else { return Err("no sound device".into()) };
        let player = rodio::Player::connect_new(mixer);
        let data = Cursor::new(bytes);
        let pan = Arc::new(AtomicU32::new(0f32.to_bits()));
        if looped {
            let d = rodio::Decoder::new_looped(data).map_err(|e| format!("Can't play {path}: {e}"))?;
            player.append(Panned::new(d, pan.clone()));
        } else {
            let d = rodio::Decoder::new(data).map_err(|e| format!("Can't play {path}: {e}"))?;
            player.append(Panned::new(d, pan.clone()));
        }
        player.set_speed(pitch.clamp(0.1, 4.0));
        let fade = if fade_in > 0.0 { 0.0 } else { 1.0 };
        let voice = Voice {
            player,
            volume: volume.clamp(0.0, 2.0),
            distance: 1.0,
            fade,
            fade_to: 1.0,
            fade_speed: if fade_in > 0.0 { 1.0 / fade_in } else { 0.0 },
            stop_after_fade: false,
            owner,
            pan,
            place: None,
            is_music,
        };
        voice.apply(self.master, self.music_volume);
        self.next += 1;
        self.voices.insert(self.next, voice);
        Ok(self.next)
    }

    fn fade_out(&mut self, id: SoundId, seconds: f32) {
        if let Some(v) = self.voices.get_mut(&id) {
            if seconds <= 0.0 {
                v.player.stop();
                self.voices.remove(&id);
            } else {
                v.fade_to = 0.0;
                v.fade_speed = 1.0 / seconds;
                v.stop_after_fade = true;
            }
        }
    }

    fn ids(&self, f: impl Fn(&Voice) -> bool) -> Vec<SoundId> {
        self.voices.iter().filter(|(_, v)| f(v)).map(|(id, _)| *id).collect()
    }
}


struct Panned<S> {
    src: S,
    pan: Arc<AtomicU32>,
    mono: bool,
    held: Option<f32>,
    chan: u16,
    gains: (f32, f32),
}

impl<S: rodio::Source<Item = rodio::Sample>> Panned<S> {
    fn new(src: S, pan: Arc<AtomicU32>) -> Self {
        let mono = src.channels().get() == 1;
        Panned { src, pan, mono, held: None, chan: 0, gains: (1.0, 1.0) }
    }

    fn refresh(&mut self) {
        let p = f32::from_bits(self.pan.load(Ordering::Relaxed)).clamp(-1.0, 1.0);
        self.gains = (1.0 - 0.75 * p.max(0.0), 1.0 - 0.75 * (-p).max(0.0));
    }
}

impl<S: rodio::Source<Item = rodio::Sample>> Iterator for Panned<S> {
    type Item = rodio::Sample;
    fn next(&mut self) -> Option<rodio::Sample> {
        if self.mono {
            if let Some(s) = self.held.take() {
                return Some(s * self.gains.1);
            }
            self.refresh();
            let s = self.src.next()?;
            self.held = Some(s);
            return Some(s * self.gains.0);
        }
        let channels = self.src.channels().get();
        let s = self.src.next()?;
        if channels != 2 {
            return Some(s);
        }
        if self.chan == 0 {
            self.refresh();
        }
        let g = if self.chan == 0 { self.gains.0 } else { self.gains.1 };
        self.chan = (self.chan + 1) % 2;
        Some(s * g)
    }
}

impl<S: rodio::Source<Item = rodio::Sample>> rodio::Source for Panned<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.src.current_span_len().map(|n| if self.mono { n * 2 } else { n })
    }
    fn channels(&self) -> rodio::ChannelCount {
        if self.mono { rodio::ChannelCount::new(2).unwrap() } else { self.src.channels() }
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.src.sample_rate()
    }
    fn total_duration(&self) -> Option<std::time::Duration> {
        self.src.total_duration()
    }
}
fn with<R>(f: impl FnOnce(&mut Audio) -> R) -> R {
    AUDIO.with(|a| f(&mut a.borrow_mut()))
}

pub fn play(path: &str, volume: f32, pitch: f32, looped: bool) -> Result<SoundId, String> {
    with(|a| a.start(path, volume, pitch, looped, 0.0, None, false))
}

pub fn set_listener(p: crate::math::Vec3, right: crate::math::Vec3) {
    with(|a| a.listener = Some((p, right)))
}

fn spatial(listener: Option<(crate::math::Vec3, crate::math::Vec3)>, at: crate::math::Vec3, range: f32) -> (f32, f32) {
    let Some((ear, right)) = listener else { return (1.0, 0.0) };
    let to = at - ear;
    let d = to.length();
    let k = if range > 0.0 { (1.0 - d / range).clamp(0.0, 1.0) } else { 1.0 };
    let pan = if d > 0.3 { (to / d).dot(right.normalize_or_zero()) * (d / 1.5).min(1.0) } else { 0.0 };
    (k * k, pan)
}

pub fn play_at(path: &str, at: crate::math::Vec3, volume: f32, pitch: f32, range: f32) -> Result<SoundId, String> {
    with(|a| {
        let id = a.start(path, volume, pitch, false, 0.0, None, false)?;
        let (k, pan) = spatial(a.listener, at, range);
        let (m, mv) = (a.master, a.music_volume);
        if let Some(v) = a.voices.get_mut(&id) {
            v.place = Some((at, range));
            v.distance = k;
            v.pan.store(pan.to_bits(), Ordering::Relaxed);
            v.apply(m, mv);
        }
        Ok(id)
    })
}

pub fn set_actor_place(owner: ActorId, at: crate::math::Vec3, range: f32) {
    with(|a| {
        for v in a.voices.values_mut().filter(|v| v.owner == Some(owner) && !v.is_music) {
            v.place = Some((at, range));
        }
    })
}

pub fn stop(id: SoundId, fade: f32) {
    with(|a| a.fade_out(id, fade))
}

pub fn is_playing(id: SoundId) -> bool {
    with(|a| a.voices.get(&id).is_some_and(|v| !v.player.empty()))
}

pub fn set_volume(id: SoundId, volume: f32) {
    with(|a| {
        let (m, mv) = (a.master, a.music_volume);
        if let Some(v) = a.voices.get_mut(&id) {
            v.volume = volume.clamp(0.0, 2.0);
            v.apply(m, mv);
        }
    })
}

pub fn play_music(path: &str, volume: f32, fade: f32, looped: bool) -> Result<SoundId, String> {
    with(|a| {
        for id in a.ids(|v| v.is_music && !v.stop_after_fade) {
            a.fade_out(id, fade);
        }
        a.start(path, volume, 1.0, looped, fade, None, true)
    })
}

pub fn stop_music(fade: f32) {
    with(|a| {
        for id in a.ids(|v| v.is_music) {
            a.fade_out(id, fade);
        }
    })
}

pub fn music_playing() -> bool {
    with(|a| a.voices.values().any(|v| v.is_music && !v.stop_after_fade && !v.player.empty()))
}

pub fn set_music_volume(volume: f32) {
    with(|a| {
        a.music_volume = volume.clamp(0.0, 1.0);
        let (m, mv) = (a.master, a.music_volume);
        a.voices.values().for_each(|v| v.apply(m, mv));
    })
}

pub fn set_master_volume(volume: f32) {
    with(|a| {
        a.master = volume.clamp(0.0, 1.0);
        let (m, mv) = (a.master, a.music_volume);
        a.voices.values().for_each(|v| v.apply(m, mv));
    })
}

pub fn play_actor(owner: ActorId, c: &AudioComponent) -> Result<(), String> {
    let Some(path) = c.sound.as_deref().filter(|s| !s.trim().is_empty()) else { return Ok(()) };
    stop_actor(owner, 0.0);
    if c.music {
        let id = play_music(path, c.volume, c.fade_in, c.looped)?;
        with(|a| {
            if let Some(v) = a.voices.get_mut(&id) {
                v.owner = Some(owner);
            }
        });
        Ok(())
    } else {
        with(|a| a.start(path, c.volume, c.pitch, c.looped, c.fade_in, Some(owner), false)).map(|_| ())
    }
}

pub fn stop_actor(owner: ActorId, fade: f32) {
    with(|a| {
        for id in a.ids(|v| v.owner == Some(owner)) {
            a.fade_out(id, fade);
        }
    })
}

pub fn actor_playing(owner: ActorId) -> bool {
    with(|a| a.voices.values().any(|v| v.owner == Some(owner) && !v.stop_after_fade && !v.player.empty()))
}

pub fn set_actor_distance(owner: ActorId, factor: f32) {
    with(|a| {
        let (m, mv) = (a.master, a.music_volume);
        for v in a.voices.values_mut().filter(|v| v.owner == Some(owner) && !v.is_music) {
            v.distance = factor;
            v.apply(m, mv);
        }
    })
}

pub fn set_actor_volume(owner: ActorId, volume: f32) {
    with(|a| {
        let (m, mv) = (a.master, a.music_volume);
        for v in a.voices.values_mut().filter(|v| v.owner == Some(owner)) {
            v.volume = volume.clamp(0.0, 2.0);
            v.apply(m, mv);
        }
    })
}

pub fn stop_actor_sounds() {
    with(|a| {
        for id in a.ids(|v| v.owner.is_some() && !v.is_music) {
            a.fade_out(id, 0.0);
        }
    })
}

pub fn stop_all() {
    with(|a| {
        for v in a.voices.values() {
            v.player.stop();
        }
        a.voices.clear();
        a.master = 1.0;
        a.music_volume = 1.0;
    })
}

pub fn reload() {
    with(|a| a.files.clear())
}

pub fn update(dt: f32) {
    with(|a| {
        let (m, mv) = (a.master, a.music_volume);
        let listener = a.listener;
        a.voices.retain(|_, v| {
            if let Some((at, range)) = v.place {
                let (k, pan) = spatial(listener, at, range);
                v.distance = k;
                v.pan.store(pan.to_bits(), Ordering::Relaxed);
                v.apply(m, mv);
            }
            if v.fade != v.fade_to {
                let step = v.fade_speed * dt;
                v.fade = if v.fade < v.fade_to { (v.fade + step).min(v.fade_to) } else { (v.fade - step).max(v.fade_to) };
                v.apply(m, mv);
            }
            if v.stop_after_fade && v.fade <= 0.0 {
                v.player.stop();
                return false;
            }
            !v.player.empty()
        });
    })
}

pub fn available() -> Vec<String> {
    let mut v: Vec<String> = crate::pack::list(SOUND_DIR)
        .into_iter()
        .filter(|p| is_sound(p))
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .collect();
    v.sort();
    v.dedup();
    v
}

pub fn display_name(path: &str) -> &str {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    file.rsplit_once('.').map_or(file, |(n, _)| n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falloff_and_names() {
        let mut c = AudioComponent::default();
        assert_eq!(c.falloff(100.0), 1.0);
        c.range = 10.0;
        assert_eq!(c.falloff(0.0), 1.0);
        assert_eq!(c.falloff(10.0), 0.0);
        assert!((c.falloff(5.0) - 0.25).abs() < 1e-6);
        assert_eq!(display_name("Sounds/DreadForge Splash Music.mp3"), "DreadForge Splash Music");
        assert!(is_sound(std::path::Path::new("a/B.MP3")) && !is_sound(std::path::Path::new("a.png")));
    }

    #[test]
    fn missing_files_are_errors_not_crashes() {
        assert!(play("Sounds/nope.mp3", 1.0, 1.0, false).is_err());
        stop(12345, 0.0);
        update(0.1);
        assert!(!music_playing());
    }
}
