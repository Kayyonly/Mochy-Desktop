// the speaker, the system calls this for every few milliseconds of sound and it hands over whatever's queued in the ring

use super::Shared;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rtrb::Consumer;
use std::sync::atomic::Ordering;
use std::sync::Arc;

// how many samples a pause or resume fades over, so the sound never stops or starts with a click
const FADE_FRAMES: f32 = 480.0;

pub(crate) struct Output {
    // never read, only held, since the sound stops the moment the stream is dropped
    pub _stream: cpal::Stream,
    pub rate: u32,
    pub channels: usize,
    // which device this plays on, so a change of default output can be followed
    pub device: Option<cpal::DeviceId>,
    pub device_name: Option<String>,
}

// the system's current default output, to compare against the one in use
pub(crate) fn default_device() -> Option<cpal::DeviceId> {
    cpal::default_host().default_output_device().and_then(|d| d.id().ok())
}

// the default output device at its own rate, so the system never switches the hardware's rate under other apps
pub(crate) fn open(shared: Arc<Shared>, make_ring: impl FnOnce(u32, usize) -> Consumer<f32>) -> Result<Output, String> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("There's no sound output on this computer.")?;
    let supported = device.default_output_config().map_err(|_| "Couldn't use the sound output. Check your speakers or headphones.".to_string())?;
    let rate = supported.sample_rate();
    let channels = supported.channels() as usize;
    let mut ring = make_ring(rate, channels);
    let mut level = 0.0f32;
    let mut gain = 1.0f32;
    let mut equalizer = super::eq::Equalizer::new(rate, channels);
    // frames taken out of the ring since it was made, played or dropped, matching the decoder's count of frames put in
    let mut consumed: u64 = 0;

    let callback_shared = shared.clone();
    let callback = move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
        let shared = &callback_shared;
        let ch = channels.max(1);
        if shared.flush.load(Ordering::Acquire) {
            let queued = ring.slots();
            if let Ok(chunk) = ring.read_chunk(queued) {
                chunk.commit_all();
            }
            consumed += (queued / ch) as u64;
            shared.played.store(0, Ordering::Release);
            shared.flush.store(false, Ordering::Release);
        }
        let frames = out.len() / ch;
        let paused = shared.paused.load(Ordering::Acquire);
        // a paused speaker that has already faded out takes nothing from the ring, so the song waits where it was
        if paused && level <= 0.0 {
            out.fill(0.0);
            return;
        }
        let target_gain = f32::from_bits(shared.gain.load(Ordering::Acquire));
        let available = (ring.slots() / ch) * ch;
        let n = available.min(out.len());
        let step_level = if paused { -1.0 / FADE_FRAMES } else { 1.0 / FADE_FRAMES };
        let step_gain = (target_gain - gain) / frames.max(1) as f32;
        if let Ok(chunk) = ring.read_chunk(n) {
            let (a, b) = chunk.as_slices();
            for (i, sample) in a.iter().chain(b.iter()).enumerate() {
                if i % ch == 0 {
                    level = (level + step_level).clamp(0.0, 1.0);
                    gain += step_gain;
                }
                out[i] = sample * level * gain;
            }
            chunk.commit_all();
        }
        equalizer.process(&shared.eq, &mut out[..n]);
        out[n..].fill(0.0);
        gain = target_gain;
        let taken = (n / ch) as u64;
        // the next song starts somewhere in these frames, and from there on the position counts it
        let switch_at = shared.switch_at.load(Ordering::Acquire);
        if switch_at != u64::MAX && consumed + taken >= switch_at {
            shared.switch_at.store(u64::MAX, Ordering::Release);
            shared.base_ms.store(0, Ordering::Release);
            shared.played.store(consumed + taken - switch_at, Ordering::Release);
            shared.switched.store(true, Ordering::Release);
        } else {
            shared.played.fetch_add(taken, Ordering::AcqRel);
        }
        consumed += taken;
        if n < out.len() && shared.decoded_all.load(Ordering::Acquire) && ring.is_empty() {
            shared.ended.store(true, Ordering::Release);
        }
    };
    // a device unplugged or switched off ends the stream, and the player rebuilds it on the next frame
    let lost = shared.clone();
    let errors = move |_: cpal::Error| lost.lost.store(true, Ordering::Release);
    let stream = device
        .build_output_stream::<f32, _, _>(supported.config(), callback, errors, None)
        .map_err(|_| "Couldn't open the sound output. Check your speakers or headphones.".to_string())?;
    stream.play().map_err(|_| "Couldn't start the sound output. Check your speakers or headphones.".to_string())?;
    let device_name = device.description().ok().map(|d| d.name().to_string());
    Ok(Output { _stream: stream, rate, channels, device: device.id().ok(), device_name })
}
