//! Records the default microphone as mono 16 kHz samples, in memory only, through the sound system's own tools.

use std::io::{ErrorKind, Read};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::thread::JoinHandle;

/// PipeWire and PulseAudio have the first, plain ALSA the second.
const TOOLS: [&[&str]; 2] = [
    &["parec", "--raw", "--format=s16le", "--rate=16000", "--channels=1", "--latency-msec=20", "--client-name=Ovoz"],
    &["arecord", "-q", "-t", "raw", "-f", "S16_LE", "-r", "16000", "-c", "1"],
];
/// 20 ms.
const CHUNK_BYTES: usize = 640;

pub struct Recorder {
    stop: Arc<AtomicBool>,
    child: Child,
    thread: JoinHandle<()>,
}

fn launch() -> Result<Child, String> {
    for tool in TOOLS {
        let mut command = Command::new(tool[0]);
        command.args(&tool[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        match command.spawn() {
            Ok(child) => return Ok(child),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", tool[0])),
        }
    }
    Err("Mikrofon uchun pulseaudio-utils paketini o'rnating (parec)".into())
}

impl Recorder {
    /// - `on_samples`: gets the audio as it arrives, on the audio thread.
    /// - `on_lost`: called there if the recording ends by itself.
    pub fn start(
        on_samples: impl Fn(Vec<f32>) + Send + 'static,
        on_lost: impl FnOnce(String) + Send + 'static,
    ) -> Result<Recorder, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let mut child = launch()?;
        let mut audio = child.stdout.take().unwrap();
        let mut errors = child.stderr.take().unwrap();
        let thread = std::thread::spawn({
            let stop = stop.clone();
            move || {
                let mut bytes = vec![];
                let mut chunk = [0; CHUNK_BYTES];
                while let Ok(n @ 1..) = audio.read(&mut chunk) {
                    bytes.extend_from_slice(&chunk[..n]);
                    let whole = bytes.len() & !1;
                    on_samples(bytes[..whole].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect());
                    bytes.drain(..whole);
                }
                if !stop.load(Relaxed) {
                    let mut why = String::new();
                    _ = errors.read_to_string(&mut why);
                    on_lost(format!("Mikrofon xatosi: {}", why.lines().next().unwrap_or("yozish to'xtadi")));
                }
            }
        });
        Ok(Recorder { stop, child, thread })
    }

    /// Returns when all the audio has been handed over.
    pub fn stop(mut self) {
        self.stop.store(true, Relaxed);
        _ = self.child.kill();
        _ = self.child.wait();
        _ = self.thread.join();
    }
}
