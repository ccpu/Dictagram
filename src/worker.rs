//! The one thread that owns the dictation models.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};

use dictagram::asr::{Dictation, Engine, Kind, RATE, join};
use dictagram::models_dir;

pub enum Cmd {
    /// Nothing to do: only to look at the idle time again.
    Wake,
    Start { id: u64, forced: Option<String>, mixed: bool, paragraphs: bool, words: (Vec<String>, dictagram::asr::Rules), langs: Vec<String> },
    Audio(Vec<f32>),
    Stop(u64),
    Language(Option<String>),
    Cancel,
    Flush,
}

#[derive(Default)]
pub struct Shared {
    /// The accurate pass is running (the panel shimmers).
    pub polishing: bool,
    pub job: Option<crate::jobs::Job>,
    /// Files waiting their turn.
    pub queue: Vec<std::path::PathBuf>,
    /// The dictation the words belong to.
    pub words_of: u64,
    pub words: Vec<(String, Kind, bool)>,
    pub lang: String,
    /// The language has been recognised, not just assumed.
    pub sure: bool,
    /// Finished dictations waiting to be delivered, each with its recording ("" when none).
    pub results: Vec<(u64, String, String)>,
    /// A recording written out again from History: its file, and the words or what went wrong.
    pub again: Option<(String, Result<String, String>)>,
    pub error: String,
    pub notice: Option<String>,
    /// Recordings of dictations the recognizer failed on part-way.
    pub rescued: Vec<String>,
}

/// The dictation the user closed last: what is still queued for it is thrown away unheard.
pub static CANCELLED: AtomicU64 = AtomicU64::new(0);

/// Seconds the models stay in memory when unused (0: for good), as chosen in Settings.
pub static KEEP_READY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(30);

/// What is heard is written to a file for History.
pub static RECORD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn spawn(shared: Arc<Mutex<Shared>>, notify: impl Fn() + Send + 'static) -> Sender<Cmd> {
    let (tx, rx) = channel();
    std::thread::spawn(move || run(rx, shared, notify));
    tx
}

/// Writes a recording out again, with an engine of its own so dictation never waits for it.
pub fn again(shared: Arc<Mutex<Shared>>, audio: String, forced: Option<String>, mixed: bool, paragraphs: bool, words: (Vec<String>, dictagram::asr::Rules), langs: Vec<String>, notify: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let outcome = catch_unwind(AssertUnwindSafe(|| -> Result<String, String> {
            let mut e = Engine::open(models_dir()).map_err(|_| "Models are missing. Open Settings and download a language.".to_string())?;
            e.prefer(&crate::sys::keyboard_languages());
            e.set_paragraphs(paragraphs);
            e.mixed = mixed;
            (e.phrases, e.rules) = words;
            e.only = langs;
            let file = crate::history::recordings().join(&audio);
            let (_, found) = dictagram::transcribe_file(&mut e, &file, forced.as_deref(), &mut |_, _| true)?;
            Ok(join(&found))
        }))
        .unwrap_or_else(|_| Err("The recognizer stopped unexpectedly. Please try again.".into()));
        shared.lock().unwrap().again = Some((audio, outcome));
        notify();
    });
}

fn ready(engine: &mut Option<Engine>) -> Result<&mut Engine, String> {
    let dir = models_dir();
    if engine.as_ref().is_none_or(|e| e.models_path() != dir) {
        let mut new = Engine::open(dir).map_err(|_| "Models are missing. Open Settings and download a language.")?;
        new.prefer(&crate::sys::keyboard_languages());
        *engine = Some(new);
    }
    engine.as_mut().ok_or_else(|| "engine".into())
}

fn run(rx: Receiver<Cmd>, shared: Arc<Mutex<Shared>>, notify: impl Fn()) {
    let mut engine: Option<Engine> = None;
    let mut dictation: Option<Dictation> = None;
    let mut current = 0u64;
    let mut last = String::new(); // the language of the last dictation
    let mut waiting: Option<Cmd> = None;
    // the current dictation's sound, for its recording
    let mut heard: Vec<i16> = Vec::new();
    // the words on screen always say which dictation they belong to
    let show = |d: &Dictation, id: u64| {
        let words = d.words();
        let mut s = shared.lock().unwrap();
        if s.words_of == id {
            s.words = words;
            s.lang = d.lang.clone();
            s.sure = d.sure();
        }
    };
    loop {
        let next = waiting.take().or_else(|| {
            // nothing to say for a while: give the model memory back
            let keep = KEEP_READY.load(SeqCst);
            if engine.is_some() && dictation.is_none() && keep > 0 {
                match rx.recv_timeout(std::time::Duration::from_secs(keep.into())) {
                    Ok(c) => return Some(c),
                    Err(RecvTimeoutError::Timeout) => {
                        engine = None;
                        crate::sys::trim_memory();
                    }
                    Err(RecvTimeoutError::Disconnected) => return None,
                }
            }
            rx.recv().ok()
        });
        let Some(cmd) = next else { return };
        // a fault inside the recognizer must not leave a button that does nothing from then on
        let outcome = catch_unwind(AssertUnwindSafe(|| -> Result<(), String> {
            match cmd {
                Cmd::Wake => {}
                Cmd::Start { id, forced, mixed, paragraphs, words, langs } => {
                    current = id;
                    dictation = None;
                    heard.clear();
                    if CANCELLED.load(SeqCst) == id {
                        return Ok(());
                    }
                    let e = ready(&mut engine)?;
                    e.missed = false;
                    e.set_paragraphs(paragraphs);
                    e.mixed = mixed;
                    (e.phrases, e.rules) = words;
                    e.only = langs;
                    let d = Dictation::start(e, forced.as_deref(), &last)?;
                    show(&d, current);
                    dictation = Some(d);
                }
                Cmd::Audio(mut chunk) => {
                    // catch up in one go if the last pass took a while
                    while chunk.len() < RATE * 2 {
                        match rx.try_recv() {
                            Ok(Cmd::Audio(more)) => chunk.extend(more),
                            Ok(other) => {
                                waiting = Some(other);
                                break;
                            }
                            Err(_) => break,
                        }
                    }
                    if CANCELLED.load(SeqCst) == current {
                        dictation = None;
                        heard.clear();
                    } else if RECORD.load(SeqCst) && heard.len() < crate::history::LONGEST {
                        // kept even if the recognizer fails on it, so it can be tried again
                        heard.extend(chunk.iter().map(|&s| (s.clamp(-1.0, 1.0) * 32767.0) as i16));
                    }
                    if let (Some(d), Some(e)) = (dictation.as_mut(), engine.as_mut()) {
                        if let Err(err) = d.push(e, &chunk) {
                            let audio = if RECORD.load(SeqCst) && !heard.is_empty() { crate::history::keep_recording(&heard).unwrap_or_default() } else { String::new() };
                            heard.clear();
                            if !audio.is_empty() {
                                shared.lock().unwrap().rescued.push(audio);
                            }
                            return Err(err);
                        }
                        show(d, current);
                    }
                }
                Cmd::Stop(id) => {
                    // a late one, for an earlier dictation, must not end the one running now
                    let now = id == current;
                    if CANCELLED.load(SeqCst) == id {
                        if now {
                            dictation = None;
                        }
                        return Ok(());
                    }
                    let (mut text, mut audio) = (String::new(), String::new());
                    if now {
                        let mut failed = None;
                        if let (Some(d), Some(e)) = (dictation.take(), engine.as_mut()) {
                            match d.finish(e) {
                                Ok((lang, words)) => {
                                    (last, text) = (lang, join(&words));
                                    if std::mem::take(&mut e.missed) {
                                        shared.lock().unwrap().notice = Some("Part of this dictation could not be checked again; please read it over".into());
                                    }
                                }
                                Err(err) => failed = Some(err),
                            }
                        }
                        let samples = std::mem::take(&mut heard);
                        if RECORD.load(SeqCst) && (!text.trim().is_empty() || failed.is_some()) && !samples.is_empty() {
                            audio = crate::history::keep_recording(&samples).unwrap_or_default();
                        }
                        if let Some(err) = failed {
                            shared.lock().unwrap().results.push((id, String::new(), audio));
                            return Err(err);
                        }
                    }
                    shared.lock().unwrap().results.push((id, text, audio));
                }
                Cmd::Flush => {
                    if let (Some(d), Some(e)) = (dictation.as_mut(), engine.as_mut()) {
                        d.flush(e)?;
                        show(d, current);
                    }
                    shared.lock().unwrap().polishing = false;
                }
                Cmd::Cancel => {
                    dictation = None;
                    heard.clear();
                }
                Cmd::Language(forced) => {
                    if let (Some(d), Some(e)) = (dictation.as_mut(), engine.as_mut()) {
                        d.set_forced(e, forced.as_deref())?;
                        show(d, current);
                    }
                }
            }
            Ok(())
        }))
        .unwrap_or_else(|_| {
            (dictation, engine) = (None, None); // the next dictation loads the models afresh
            Err("The recognizer stopped unexpectedly. Please try again.".into())
        });
        if let Err(e) = outcome {
            dictation = None;
            shared.lock().unwrap().error = e;
        }
        notify();
    }
}
