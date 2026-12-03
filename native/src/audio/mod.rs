// playback, the song downloads into memory, a decoder thread turns it into samples and the speaker plays them from a ring

mod decode;
pub mod eq;
mod output;
pub mod stream;

use decode::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use stream::StreamBuffer;

// half a second of sound queued ahead of the speaker
const RING_SECONDS: f32 = 0.5;

// how often the default output is checked, so plugging in headphones moves the sound over
const DEVICE_CHECK: Duration = Duration::from_secs(2);

// what the symphonia decoder opened, written once per track for the stream info sheet
#[derive(Clone, Debug, Default)]
pub struct DecodedMeta {
    pub codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub channels: Option<usize>,
    pub bit_depth: Option<u32>,
    pub resampled_from: Option<u32>,
    pub resampled_to: Option<u32>,
}

// snapshot of the active decoder, resampler, dsp and speaker output for stream info
#[derive(Clone, Debug)]
pub struct AudioStats {
    pub decoded: DecodedMeta,
    pub output_device: Option<String>,
    pub output_rate: u32,
    pub output_channels: usize,
    pub volume: f32,
    pub eq_bands: Option<usize>,
    pub crossfade_secs: f32,
}

// what the decoder, the speaker and the ui share, all without locks except the rare error
pub(crate) struct Shared {
    pub paused: AtomicBool,
    // the volume as f32 bits, while each song's own loudness evening is applied by the decoder
    pub gain: AtomicU32,
    // frames the speaker has played since the position was last set
    pub played: AtomicU64,
    // where in the song that counting started, in milliseconds
    pub base_ms: AtomicU64,
    // set by the decoder after a seek or a new song, and the speaker drops everything queued and clears it
    pub flush: AtomicBool,
    pub decoded_all: AtomicBool,
    pub ended: AtomicBool,
    // the output frame where the next song begins (none is the u64 max) and the speaker's word that it got there
    pub switch_at: AtomicU64,
    pub switched: AtomicBool,
    pub crossfade_ms: AtomicU32,
    // the sound output went away (unplugged, switched off), so the player opens it again
    pub lost: AtomicBool,
    pub error: Mutex<Option<String>>,
    pub decoded: Mutex<DecodedMeta>,
    pub eq: eq::EqControl,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            paused: AtomicBool::new(false),
            gain: AtomicU32::new(1.0f32.to_bits()),
            played: AtomicU64::new(0),
            base_ms: AtomicU64::new(0),
            flush: AtomicBool::new(false),
            decoded_all: AtomicBool::new(false),
            ended: AtomicBool::new(false),
            switch_at: AtomicU64::new(u64::MAX),
            switched: AtomicBool::new(false),
            crossfade_ms: AtomicU32::new(0),
            lost: AtomicBool::new(false),
            error: Mutex::new(None),
            decoded: Mutex::new(DecodedMeta::default()),
            eq: eq::EqControl::default(),
        }
    }
}

impl Shared {
    pub fn fail(&self, message: String) {
        if let Ok(mut e) = self.error.lock() {
            *e = Some(message);
        }
    }
}

// a song handed to the player with its bytes, its length and its loudness evening
#[derive(Clone)]
struct Song {
    source: Arc<StreamBuffer>,
    duration: f64,
    gain: f32,
}

pub struct Player {
    shared: Arc<Shared>,
    commands: Option<Sender<Command>>,
    output: Option<output::Output>,
    current: Option<Song>,
    queued: Option<Song>,
    volume: f32,
    eq: eq::EqSettings,
    device_checked: Instant,
    // Selected audio output device name (empty means use system default)
    audio_device: String,
}

impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

impl Player {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Shared::default()),
            commands: None,
            output: None,
            current: None,
            queued: None,
            volume: 1.0,
            eq: eq::EqSettings::default(),
            device_checked: Instant::now(),
            audio_device: String::new(),
        }
    }

    // starts a downloaded (or downloading) song from the top, and loudness_db is youtube's measure used to even songs out
    pub fn load(&mut self, source: Arc<StreamBuffer>, duration: f64, loudness_db: Option<f64>) {
        self.start(Song { source, duration, gain: evening(loudness_db) });
    }

    // starts the song that was queued to follow right now from its top, false when there wasn't one
    pub fn play_queued(&mut self) -> bool {
        match self.queued.take() {
            Some(song) => {
                self.start(song);
                true
            }
            None => false,
        }
    }

    fn start(&mut self, song: Song) {
        if let Err(e) = self.ensure_output() {
            self.shared.fail(e);
            return;
        }
        if let Ok(mut e) = self.shared.error.lock() {
            *e = None;
        }
        let duration = song.duration;
        self.shared.paused.store(false, Ordering::Release);
        self.shared.switched.store(false, Ordering::Release);
        self.queued = None;
        self.send(Command::Load { buffer: song.source.clone(), gain: song.gain, duration });
        self.current = Some(song);
    }

    // the song that follows, faded into (or joined with no gap) when this one ends
    pub fn queue_next(&mut self, source: Arc<StreamBuffer>, duration: f64, loudness_db: Option<f64>) {
        let song = Song { source, duration, gain: evening(loudness_db) };
        self.send(Command::Queue { buffer: song.source.clone(), gain: song.gain, duration });
        self.queued = Some(song);
    }

    pub fn unqueue(&mut self) {
        if self.queued.take().is_some() {
            self.send(Command::Unqueue);
        }
    }

    // true once, when the speaker has moved on to the queued song by itself
    pub fn take_switched(&mut self) -> bool {
        if !self.shared.switched.swap(false, Ordering::AcqRel) {
            return false;
        }
        if let Some(next) = self.queued.take() {
            self.current = Some(next);
        }
        true
    }

    pub fn stop(&mut self) {
        self.current = None;
        self.queued = None;
        self.send(Command::Stop);
    }

    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Release);
    }

    pub fn paused(&self) -> bool {
        self.shared.paused.load(Ordering::Acquire)
    }

    pub fn seek(&mut self, seconds: f64) {
        self.shared.ended.store(false, Ordering::Release);
        self.send(Command::Seek(seconds.clamp(0.0, self.duration().max(0.0))));
    }

    // the equalizer takes effect within one audio callback, with no gap in the sound
    pub fn set_eq(&mut self, settings: eq::EqSettings) {
        self.eq = settings.clone();
        self.shared.eq.set(settings);
    }

    pub fn set_crossfade(&self, seconds: f32) {
        self.shared.crossfade_ms.store((seconds.clamp(0.0, 12.0) * 1000.0) as u32, Ordering::Release);
    }

    pub fn crossfade(&self) -> f32 {
        self.shared.crossfade_ms.load(Ordering::Acquire) as f32 / 1000.0
    }

    #[cfg(target_os = "linux")]
    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        self.shared.gain.store(self.volume.to_bits(), Ordering::Release);
    }

    // seconds into the song, from what the speaker has actually played
    pub fn position(&self) -> f64 {
        let rate = self.output.as_ref().map_or(48_000, |o| o.rate) as f64;
        let base = self.shared.base_ms.load(Ordering::Acquire) as f64 / 1000.0;
        (base + self.shared.played.load(Ordering::Acquire) as f64 / rate).min(self.duration().max(0.0))
    }

    pub fn duration(&self) -> f64 {
        self.current.as_ref().map_or(0.0, |s| s.duration)
    }

    pub fn has_song(&self) -> bool {
        self.current.is_some()
    }

    // active audio path numbers for the stream info sheet
    pub fn stats(&self) -> Option<AudioStats> {
        let out = self.output.as_ref()?;
        let decoded = self.shared.decoded.lock().ok().map(|d| d.clone()).unwrap_or_default();
        Some(AudioStats {
            decoded,
            output_device: out.device_name.clone(),
            output_rate: out.rate,
            output_channels: out.channels,
            volume: self.volume,
            eq_bands: self.eq.enabled.then_some(self.eq.bands.len()),
            crossfade_secs: self.crossfade(),
        })
    }

    // a song is loaded and asked to play, but nothing has reached the speaker yet
    pub fn buffering(&self) -> bool {
        self.current.is_some() && !self.paused() && self.shared.played.load(Ordering::Acquire) == 0 && self.error().is_none()
    }

    // true once, when the song has played to its end
    pub fn take_ended(&self) -> bool {
        self.shared.ended.swap(false, Ordering::AcqRel)
    }

    pub fn error(&self) -> Option<String> {
        let failed_download = self.current.as_ref().is_some_and(|s| s.source.failed() && s.source.len() == 0);
        let message = self.shared.error.lock().ok().and_then(|e| e.clone());
        message.or_else(|| failed_download.then(|| "Couldn't play this song. Check your connection and try again.".to_string()))
    }

    // opens the sound output again when it went away or the system's default output changed, true when it did
    pub fn keep_output_alive(&mut self) -> bool {
        if self.output.is_none() {
            return false;
        }
        let lost = self.shared.lost.load(Ordering::Acquire);
        // Only check for device changes if using the default device (not a specific one)
        let moved = !lost && self.audio_device.is_empty() && self.device_checked.elapsed() >= DEVICE_CHECK && {
            self.device_checked = Instant::now();
            let now = output::default_device();
            now.is_some() && self.output.as_ref().and_then(|o| o.device.clone()) != now
        };
        if !lost && !moved {
            return false;
        }
        let at = self.position();
        let paused = self.paused();
        // a fresh shared block, so the old decoder thread winding down can't touch the new one's numbers
        let fresh = Arc::new(Shared::default());
        fresh.paused.store(paused, Ordering::Release);
        fresh.gain.store(self.volume.to_bits(), Ordering::Release);
        fresh.crossfade_ms.store(self.shared.crossfade_ms.load(Ordering::Acquire), Ordering::Release);
        fresh.eq.set(self.eq.clone());
        self.shared = fresh;
        self.commands = None;
        self.output = None;
        if self.ensure_output().is_err() {
            return false;
        }
        if let Some(song) = self.current.clone() {
            self.send(Command::Load { buffer: song.source, gain: song.gain, duration: song.duration });
            self.send(Command::Seek(at));
        }
        if let Some(next) = self.queued.clone() {
            self.send(Command::Queue { buffer: next.source, gain: next.gain, duration: next.duration });
        }
        true
    }

    fn send(&self, command: Command) {
        if let Some(c) = &self.commands {
            let _ = c.send(command);
        }
    }

    // Set the audio output device by name
    pub fn set_audio_device(&mut self, device_name: String) {
        self.audio_device = device_name;
    }

    // Get the current audio device name
    pub fn audio_device(&self) -> &str {
        &self.audio_device
    }

    // the speaker and the decoder thread start with the first song, not with the app
    fn ensure_output(&mut self) -> Result<(), String> {
        if self.output.is_some() {
            return Ok(());
        }
        let (send, receive) = mpsc::channel();
        let shared = self.shared.clone();
        let mut producer = None;
        let device_name = if self.audio_device.is_empty() { None } else { Some(self.audio_device.clone()) };
        let output = output::open_with_device(shared.clone(), device_name, |rate, channels| {
            let capacity = ((rate as f32 * RING_SECONDS) as usize * channels).max(4096);
            let (p, c) = rtrb::RingBuffer::new(capacity);
            producer = Some(p);
            c
        })?;
        let producer = producer.ok_or("Couldn't set up playback.")?;
        let (rate, channels) = (output.rate, output.channels);
        std::thread::Builder::new()
            .name("mochy-decoder".into())
            .spawn(move || decode::run(receive, producer, shared, rate, channels))
            .map_err(|_| "Couldn't start playback. Try restarting the app.".to_string())?;
        self.commands = Some(send);
        self.output = Some(output);
        self.device_checked = Instant::now();
        Ok(())
    }
}

// loudness evening, louder songs come down and quiet ones up a little, within limits
fn evening(loudness_db: Option<f64>) -> f32 {
    loudness_db.map_or(1.0, |db| 10f32.powf(-db as f32 / 20.0).clamp(0.18, 1.4))
}
