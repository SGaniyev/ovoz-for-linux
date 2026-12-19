//! Transcribes audio files, to test recognition without a microphone.

use ovoz_core::{audio_file::read_samples, icon, language, recognizer::Recognizer, text_edit::LiveText};
use std::{path::Path, process::exit, time::Instant};

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Used by build.ps1.
    if args.first().is_some_and(|a| a == "--write-icon") && args.len() == 2 {
        return std::fs::write(&args[1], icon::ico_file()).unwrap_or_else(|e| fail(&e.to_string()));
    }
    let live = args.iter().any(|a| a == "--live");
    args.retain(|a| a != "--live");
    let language = args.get(1).and_then(|id| language::Language::by_id(id));
    let (Some(language), true) = (language, args.len() >= 3) else {
        let ids: Vec<_> = language::ALL.iter().map(|l| l.id).collect();
        eprintln!("Usage: ovoz-cli [--live] <models-dir> <{}> <audio file>...", ids.join("|"));
        exit(2);
    };
    let recognizer = Recognizer::load(Path::new(&args[0]), language.model).unwrap_or_else(|e| fail(&e));
    for path in &args[2..] {
        let samples = read_samples(Path::new(path)).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
        let start = Instant::now();
        let text = if live {
            let mut session = recognizer.live(language);
            let (mut screen, mut deleted) = (LiveText::default(), 0);
            for chunk in samples.chunks(320) {
                if let Some(next) = session.push(chunk) {
                    deleted += screen.update(&next, false).map_or(0, |e| e.delete_count);
                }
            }
            let text = session.finish();
            deleted += screen.update(&text, true).map_or(0, |e| e.delete_count);
            eprintln!("typed {} characters, {deleted} corrected", text.chars().count());
            text
        } else {
            recognizer.transcribe(&samples, language)
        };
        let name = Path::new(path).file_name().unwrap_or_default().to_string_lossy();
        let seconds = samples.len() as f64 / tinyasr::SAMPLE_RATE as f64;
        println!("{name}\t{seconds:.1}\t{:.2}\t{text}", start.elapsed().as_secs_f64());
    }
}

fn fail(message: &str) -> ! {
    eprintln!("error: {message}");
    exit(1)
}
