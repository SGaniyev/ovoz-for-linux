//! The recognition thread. It keeps one model in memory and handles dictations one after another.

use super::{WM_WAKE, post};
use ovoz_core::language::Language;
use ovoz_core::recognizer::Recognizer;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

pub enum Job {
    Preload(&'static Language),
    /// A dictation starts: then come `Audio` and one of `End` and `Abort`.
    Begin { id: u32, language: &'static Language, live: bool },
    Audio(Vec<f32>),
    End,
    Abort,
}

pub enum Reply {
    LoadFailed(String),
    Partial(u32, String),
    Done(u32, Result<String, String>),
    MicrophoneLost(u32, String),
}

/// Hands replies to the main thread.
#[derive(Clone)]
pub struct Replies(Sender<Reply>);

impl Replies {
    pub fn send(&self, reply: Reply) {
        _ = self.0.send(reply);
        post(WM_WAKE, 0, 0);
    }
}

pub fn start(models: PathBuf) -> (Sender<Job>, Replies, Receiver<Reply>) {
    let (jobs, inbox) = channel();
    let (replies, outbox) = channel();
    let replies = Replies(replies);
    std::thread::spawn({
        let replies = replies.clone();
        move || run(&models, &inbox, &replies)
    });
    (jobs, replies, outbox)
}

type Loaded = Option<(&'static str, Recognizer)>;

fn load<'a>(loaded: &'a mut Loaded, models: &Path, language: &Language) -> Result<&'a Recognizer, String> {
    if loaded.as_ref().is_none_or(|(name, _)| *name != language.model) {
        *loaded = None; // frees the memory first
        *loaded = Some((language.model, Recognizer::load(models, language.model)?));
    }
    Ok(&loaded.as_ref().unwrap().1)
}

fn run(models: &Path, inbox: &Receiver<Job>, replies: &Replies) {
    let mut loaded: Loaded = None;
    while let Ok(job) = inbox.recv() {
        let preload = match job {
            Job::Preload(language) => Some(language),
            Job::Begin { id, language, live } => {
                let (result, preload) = dictate(inbox, replies, load(&mut loaded, models, language), id, language, live);
                if let Some(result) = result {
                    replies.send(Reply::Done(id, result));
                }
                preload
            }
            Job::Audio(_) | Job::End | Job::Abort => None,
        };
        if let Some(language) = preload
            && let Err(e) = load(&mut loaded, models, language)
        {
            replies.send(Reply::LoadFailed(e));
        }
    }
}

/// Runs until the dictation ends. Returns its text, unless it was aborted, and a language picked meanwhile.
fn dictate(
    inbox: &Receiver<Job>,
    replies: &Replies,
    recognizer: Result<&Recognizer, String>,
    id: u32,
    language: &'static Language,
    live: bool,
) -> (Option<Result<String, String>>, Option<&'static Language>) {
    let mut session = recognizer.as_ref().ok().filter(|_| live).map(|r| r.live(language));
    let mut recording = vec![];
    let mut preload = None;
    loop {
        match inbox.recv() {
            Ok(Job::Audio(samples)) => match &mut session {
                Some(session) => {
                    if let Some(text) = session.push(&samples) {
                        replies.send(Reply::Partial(id, text));
                    }
                }
                None => recording.extend(samples),
            },
            Ok(Job::End) => {
                let result = recognizer.map(|recognizer| match session {
                    Some(session) => session.finish(),
                    None => recognizer.transcribe(&recording, language),
                });
                return (Some(result), preload);
            }
            Ok(Job::Preload(language)) => preload = Some(language),
            Ok(Job::Abort | Job::Begin { .. }) | Err(_) => return (None, preload),
        }
    }
}
