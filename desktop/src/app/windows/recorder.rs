//! Records the default microphone as mono 16 kHz samples, in memory only.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Foundation::{E_ACCESSDENIED, ERROR_NOT_FOUND};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::core::{Error, HRESULT};

const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const BUFFER_100NS: i64 = 10_000_000; // 1 s
const POLL: Duration = Duration::from_millis(20);

pub struct Recorder {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

impl Recorder {
    /// Opens the microphone. A new stream each time follows changes of the default one.
    /// - `on_samples`: gets the audio as it arrives, on the audio thread.
    /// - `on_lost`: called there if the microphone disappears.
    pub fn start(
        on_samples: impl Fn(Vec<f32>) + Send + 'static,
        on_lost: impl FnOnce(String) + Send + 'static,
    ) -> Result<Recorder, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let (opened, is_open) = channel();
        let thread = std::thread::spawn({
            let stop = stop.clone();
            move || {
                #[cfg(feature = "test-audio")]
                let result = play_file(&stop, &opened, on_samples);
                #[cfg(not(feature = "test-audio"))]
                let result = record(&stop, &opened, on_samples);
                if let Err(e) = result {
                    let message = explain(&e);
                    // Once it was open, nobody receives this any more.
                    if opened.send(Err(message.clone())).is_err() {
                        on_lost(message);
                    }
                }
            }
        });
        is_open.recv().unwrap_or_else(|_| Err("Mikrofon ochilmadi".into()))?;
        Ok(Recorder { stop, thread })
    }

    /// Returns when all the audio has been handed over.
    pub fn stop(self) {
        self.stop.store(true, Relaxed);
        _ = self.thread.join();
    }
}

fn explain(error: &Error) -> String {
    const NOT_FOUND: HRESULT = HRESULT::from_win32(ERROR_NOT_FOUND.0);
    match error.code() {
        E_ACCESSDENIED => "Mikrofonga ruxsat bering: Settings → Privacy & security → Microphone".into(),
        NOT_FOUND => "Mikrofon topilmadi".into(),
        AUDCLNT_E_DEVICE_INVALIDATED => "Mikrofon uzildi".into(),
        AUDCLNT_E_DEVICE_IN_USE => "Mikrofonni boshqa dastur band qilgan".into(),
        _ => format!("Mikrofon xatosi: {}", error.message()),
    }
}

#[cfg_attr(feature = "test-audio", allow(dead_code))]
fn record(stop: &AtomicBool, opened: &Sender<Result<(), String>>, on_samples: impl Fn(Vec<f32>)) -> windows::core::Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let client: IAudioClient = devices.GetDefaultAudioEndpoint(eCapture, eConsole)?.Activate(CLSCTX_ALL, None)?;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT,
            nChannels: 1,
            nSamplesPerSec: tinyasr::SAMPLE_RATE,
            nAvgBytesPerSec: tinyasr::SAMPLE_RATE * 4,
            nBlockAlign: 4,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        // Windows converts from whatever the microphone gives.
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER_100NS, 0, &format, None)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        _ = opened.send(Ok(()));
        loop {
            let last = stop.load(Relaxed);
            let mut samples: Vec<f32> = vec![];
            while capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    samples.resize(samples.len() + frames as usize, 0.0);
                } else {
                    samples.extend_from_slice(std::slice::from_raw_parts(data as *const f32, frames as usize));
                }
                capture.ReleaseBuffer(frames)?;
            }
            if !samples.is_empty() {
                on_samples(samples);
            }
            if last {
                return client.Stop();
            }
            std::thread::sleep(POLL);
        }
    }
}

/// Hands over a file at the speed of speech, then silence.
#[cfg(feature = "test-audio")]
fn play_file(stop: &AtomicBool, opened: &Sender<Result<(), String>>, on_samples: impl Fn(Vec<f32>)) -> windows::core::Result<()> {
    let path = std::env::var("OVOZ_TEST_AUDIO").unwrap_or_default();
    let mut samples = ovoz_core::audio_file::read_samples(path.as_ref())?.into_iter();
    _ = opened.send(Ok(()));
    let start = std::time::Instant::now();
    let mut sent = 0;
    while !stop.load(Relaxed) {
        std::thread::sleep(POLL);
        let due = (start.elapsed().as_secs_f64() * tinyasr::SAMPLE_RATE as f64) as usize;
        on_samples((sent..due).map(|_| samples.next().unwrap_or(0.0)).collect());
        sent = due;
    }
    Ok(())
}
