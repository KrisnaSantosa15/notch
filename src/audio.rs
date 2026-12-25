//! Real levels for the equalizer. Listens to what the speakers play (WASAPI loopback, never the
//! microphone), reduces it to four numbers, and forgets it. Runs only while bars are on screen.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};

pub const BANDS: usize = 4;
const N: usize = 1024;
/// Upper edge of each band in Hz: bass, low mids, mids, highs.
const EDGES: [f32; BANDS + 1] = [40.0, 160.0, 600.0, 2400.0, 10000.0];

static WANTED: Mutex<bool> = Mutex::new(false);
static WAKE: Condvar = Condvar::new();
static STARTED: AtomicBool = AtomicBool::new(false);
static LIVE: AtomicBool = AtomicBool::new(false);
static LEVELS: [AtomicU32; BANDS] = [const { AtomicU32::new(0) }; BANDS];

/// Start or stop listening. The thread is created the first time it is needed.
pub fn listen(on: bool) {
    *WANTED.lock().unwrap() = on;
    if on {
        if !STARTED.swap(true, Ordering::Relaxed) {
            std::thread::spawn(run);
        }
        WAKE.notify_one();
    }
}

/// Current level of each band (0..1), or `None` when the output cannot be read.
pub fn levels() -> Option<[f32; BANDS]> {
    LIVE.load(Ordering::Relaxed).then(|| std::array::from_fn(|i| f32::from_bits(LEVELS[i].load(Ordering::Relaxed))))
}

fn wanted() -> bool {
    *WANTED.lock().unwrap()
}

fn run() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    loop {
        {
            let mut on = WANTED.lock().unwrap();
            while !*on {
                on = WAKE.wait(on).unwrap();
            }
        }
        let _ = unsafe { capture() };
        LIVE.store(false, Ordering::Relaxed);
        if wanted() {
            std::thread::sleep(Duration::from_secs(1)); // no output device, or it was unplugged
        }
    }
}

/// Reads the default output until nobody is looking or the device changes.
unsafe fn capture() -> windows::core::Result<()> {
    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
    let format = client.GetMixFormat()?;
    let (channels, rate, bits) = ((*format).nChannels as usize, (*format).nSamplesPerSec as f32, (*format).wBitsPerSample);
    let ready = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 1_000_000, 0, format, None);
    CoTaskMemFree(Some(format as *const _));
    ready?;
    if bits != 32 || channels == 0 {
        return Err(windows::core::Error::empty()); // the shared mix is always 32-bit float in practice
    }
    let reader: IAudioCaptureClient = client.GetService()?;
    client.Start()?;

    let mut ring = [0f32; N];
    let mut at = 0;
    let mut meter = Meter::new(rate);
    let mut last_data = Instant::now();
    LIVE.store(true, Ordering::Relaxed);
    while wanted() {
        std::thread::sleep(Duration::from_millis(16));
        while reader.GetNextPacketSize()? > 0 {
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
            reader.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
            let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
            let samples = std::slice::from_raw_parts(data as *const f32, if silent { 0 } else { frames as usize * channels });
            for i in 0..frames as usize {
                ring[at] = if silent { 0.0 } else { samples[i * channels..][..channels].iter().sum::<f32>() / channels as f32 };
                at = (at + 1) % N;
            }
            reader.ReleaseBuffer(frames)?;
            last_data = Instant::now();
        }
        // loopback sends nothing at all during silence
        if last_data.elapsed() > Duration::from_millis(80) {
            ring = [0.0; N];
        }
        let block: [f32; N] = std::array::from_fn(|i| ring[(at + i) % N]);
        for (slot, level) in LEVELS.iter().zip(meter.update(&block)) {
            slot.store(level.to_bits(), Ordering::Relaxed);
        }
        if last_data.elapsed() > Duration::from_secs(2) {
            break; // maybe the user switched to another output: look the default one up again
        }
    }
    client.Stop()
}

/// Turns samples into four lively, normalised levels.
struct Meter {
    rate: f32,
    level: [f32; BANDS],
    /// Recent loudest value of each band, so quiet songs still dance.
    peak: [f32; BANDS],
}

impl Meter {
    fn new(rate: f32) -> Self {
        Self { rate, level: [0.0; BANDS], peak: [0.02; BANDS] }
    }

    fn update(&mut self, block: &[f32; N]) -> [f32; BANDS] {
        let mut re: [f32; N] = std::array::from_fn(|i| {
            let hann = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos();
            block[i] * hann
        });
        let mut im = [0f32; N];
        fft(&mut re, &mut im);
        let hz = self.rate / N as f32;
        for b in 0..BANDS {
            let lo = ((EDGES[b] / hz).round() as usize).clamp(1, N / 2 - 1);
            let hi = ((EDGES[b + 1] / hz).round() as usize).clamp(lo + 1, N / 2);
            let energy: f32 = (lo..hi).map(|k| re[k] * re[k] + im[k] * im[k]).sum::<f32>();
            let amp = energy.sqrt() / N as f32 * 4.0;
            self.peak[b] = (self.peak[b] * 0.998).max(amp).max(0.002);
            // ears are logarithmic: show the top RANGE decibels below the recent peak
            const RANGE: f32 = 24.0;
            let want = (1.0 + 20.0 * (amp / self.peak[b]).max(1e-6).log10() / RANGE).clamp(0.0, 1.0);
            // rise at once, fall gently
            let k = if want > self.level[b] { 0.65 } else { 0.16 };
            self.level[b] += (want - self.level[b]) * k;
        }
        self.level
    }
}

/// In-place radix-2 FFT.
fn fft(re: &mut [f32; N], im: &mut [f32; N]) {
    let mut j = 0;
    for i in 1..N {
        let mut bit = N >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= N {
        let step = -std::f32::consts::TAU / len as f32;
        for start in (0..N).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (step * k as f32).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - tr, im[a] - ti);
                (re[a], im[a]) = (re[a] + tr, im[a] + ti);
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32) -> [f32; N] {
        std::array::from_fn(|i| (std::f32::consts::TAU * hz * i as f32 / 48000.0).sin() * 0.4)
    }

    #[test]
    fn a_tone_lights_its_own_band() {
        for (band, hz) in [(0, 94.0), (1, 330.0), (2, 1200.0), (3, 5000.0)] {
            let mut meter = Meter::new(48000.0);
            // the same starting peak for every band keeps leakage visible
            meter.peak = [0.1; BANDS];
            let mut out = [0.0; BANDS];
            for _ in 0..20 {
                out = meter.update(&tone(hz));
            }
            assert!(out[band] > 0.95, "{hz} Hz gave {out:?}");
            // the window leaks a little into the next band, but no further
            let far = (0..BANDS).filter(|b| b.abs_diff(band) > 1).map(|b| out[b]).fold(0.0, f32::max);
            assert!(far < 0.4, "{hz} Hz gave {out:?}");
        }
    }

    /// Needs something playing: `cargo test hears -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn hears_the_speakers() {
        listen(true);
        let mut top = [0f32; BANDS];
        for i in 0..60 {
            std::thread::sleep(Duration::from_millis(100));
            if let Some(now) = levels() {
                top = std::array::from_fn(|b| top[b].max(now[b]));
                if i % 4 == 0 {
                    println!("{now:.2?}");
                }
            } else {
                println!("not listening");
            }
        }
        listen(false);
        assert!(top.iter().any(|v| *v > 0.2), "heard nothing: {top:?}");
    }

    #[test]
    fn silence_settles_to_zero() {
        let mut meter = Meter::new(48000.0);
        meter.update(&tone(94.0));
        let mut out = [1.0; BANDS];
        for _ in 0..120 {
            out = meter.update(&[0.0; N]);
        }
        assert!(out.iter().all(|v| *v < 0.01), "{out:?}");
    }
}
