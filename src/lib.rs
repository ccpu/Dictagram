pub mod agents;
pub mod asr;
pub mod data;
pub mod draft;
pub mod json;
pub mod lexicon;
pub mod model_integrity;
pub mod subs;
pub mod wav;

use std::path::{Path, PathBuf};

/// The folder of a portable copy: the one the program is in, when it holds `portable.txt`.
/// By default, data and models travel with it.
pub fn portable() -> Option<&'static Path> {
    static HOME: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    HOME.get_or_init(|| {
        let home = std::env::current_exe().ok()?.parent()?.to_path_buf();
        home.join("portable.txt").is_file().then_some(home)
    })
    .as_deref()
}

pub use data::data_dir;

fn default_data_dir() -> PathBuf {
    match portable() {
        Some(home) => home.join("data"),
        None => PathBuf::from(std::env::var_os("APPDATA").unwrap_or_else(|| ".".into())).join("Dictagram"),
    }
}

/// Where the folder the user chose for the models is written down.
pub fn models_choice() -> PathBuf {
    data_dir().join("models_path.txt")
}

/// A folder inside a portable copy is written down without the way to it, so it moves along.
pub fn folder_written(chosen: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| chosen.strip_prefix(h).ok()) {
        Some(within) if within.as_os_str().is_empty() => ".".into(),
        Some(within) => within.display().to_string(),
        None => chosen.display().to_string(),
    }
}

fn folder_read(written: &str, home: Option<&Path>) -> Option<PathBuf> {
    let written = Path::new(written.trim());
    if written.as_os_str().is_empty() {
        return None;
    }
    Some(home.map_or_else(|| written.to_path_buf(), |h| h.join(written)))
}

/// A unified profile owns its models. Otherwise use DICTAGRAM_MODELS, the chosen folder, portable
/// models/, and an installed one models/ next to the program or %LOCALAPPDATA%\Dictagram\models.
pub fn models_dir() -> PathBuf {
    if let Some(root) = data::root() {
        return root.join("models");
    }
    if let Some(d) = std::env::var_os("DICTAGRAM_MODELS") {
        return d.into();
    }
    let chosen = std::fs::read_to_string(models_choice()).ok().and_then(|t| folder_read(&t, portable()));
    if let Some(d) = chosen.filter(|d| d.is_dir()) {
        return d;
    }
    if let Some(home) = portable() {
        return home.join("models");
    }
    let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("models")));
    if let Some(d) = beside.filter(|d| d.is_dir()) {
        return d;
    }
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_else(|| ".".into())).join("Dictagram").join("models")
}

/// Transcribes an audio file: cut at its pauses, each stretch gets its own language and the
/// accurate pass, about fifteen times faster than replaying it as live speech. `step` is told how
/// far it is and the words so far, and answers whether to go on.
pub fn transcribe_file(e: &mut asr::Engine, path: &Path, forced: Option<&str>, step: &mut dyn FnMut(f32, &[tinyasr::Word]) -> bool) -> Result<(String, Vec<tinyasr::Word>), String> {
    let audio = wav::load(path)?;
    let mut lang = match forced {
        Some(l) => l.to_string(),
        None => e.guess(&audio)?,
    };
    let mut words: Vec<tinyasr::Word> = Vec::new();
    let mut heard_to = 0;
    for (a, b) in e.stretches(&audio, true) {
        if !step(a as f32 / audio.len() as f32, &words) {
            return Err("stopped".into());
        }
        if forced.is_some_and(|l| e.foreign(&audio[a..b], l)) {
            continue;
        }
        let (now, mut found) = e.sentence(&audio[a..b], &lang, forced.is_some(), false)?;
        lang = now;
        let offset = a as f32 / asr::RATE as f32;
        for w in &mut found {
            w.start += offset;
            w.end += offset;
        }
        // a real pause starts a new line
        if let (Some(first), true) = (found.first_mut(), !words.is_empty() && a - heard_to >= asr::RATE * 3 / 2) {
            first.text.insert(0, '\n');
        }
        words.append(&mut found);
        heard_to = b;
    }
    Ok((lang, words))
}

pub const VIDEO: [&str; 12] = ["mp4", "mkv", "mov", "webm", "avi", "m4v", "wmv", "flv", "ts", "mpg", "mpeg", "3gp"];

/// Writes the transcript and subtitles beside the file (lyrics too for audio), and says where.
pub fn export(path: &Path, words: &[tinyasr::Word], style: subs::Style, formats: &str) -> Result<Vec<PathBuf>, String> {
    let cues = subs::cues(words, style);
    if cues.is_empty() {
        return Err("No speech was found in this file".into());
    }
    write_new(path, &cues, formats, Some(&asr::join(words)))
}

/// The files of these lines, named after `path`. `plain` is the text for a .txt, else the lines'.
pub fn write_new(path: &Path, cues: &[subs::Cue], formats: &str, plain: Option<&str>) -> Result<Vec<PathBuf>, String> {
    let mut files: Vec<_> = ["srt", "vtt", "txt", "lrc", "json"].into_iter().filter(|k| formats.split(',').any(|x| x == *k)).collect();
    if files.is_empty() {
        files.push("srt");
    }
    let mut written = Vec::new();
    for ext in files {
        // never overwrite a file that is already there (your own lyrics or subtitles)
        let mut out = path.with_extension(ext);
        let mut n = 1;
        while out.exists() {
            out = path.with_extension(if n == 1 { format!("dictagram.{ext}") } else { format!("dictagram{n}.{ext}") });
            n += 1;
        }
        let text = match plain { Some(t) if ext == "txt" => t.to_string(), _ => dressed(ext, cues) };
        std::fs::write(&out, text).map_err(|e| format!("{}: {e}", out.display()))?;
        written.push(out);
    }
    Ok(written)
}

fn dressed(ext: &str, cues: &[subs::Cue]) -> String {
    match ext {
        "vtt" => subs::vtt(cues),
        "lrc" => subs::lrc(cues),
        "json" => subs::json(cues),
        // a line break after each finished sentence, else a space
        "txt" => cues.iter().map(|c| { let t = c.text(); let end = if t.ends_with(['.', '!', '?', '\u{61f}', '\u{3002}']) { '\n' } else { ' ' }; format!("{t}{end}") }).collect(),
        _ => format!("\u{feff}{}", subs::srt(cues).replace('\n', "\r\n")),
    }
}

/// Edited lines, written over the files a job made, or beside them as the next free version.
pub fn rewrite(files: &[PathBuf], cues: &[subs::Cue], copy: bool) -> Result<Vec<PathBuf>, String> {
    let ext = |p: &PathBuf| p.extension().map_or_else(String::new, |x| x.to_string_lossy().into_owned());
    let version = |n: u32| files.iter().map(|p| p.with_extension(format!("v{n}.{}", ext(p)))).collect::<Vec<_>>();
    let out = if copy { (2..).map(version).find(|v| v.iter().all(|p| !p.exists())).unwrap_or_default() } else { files.to_vec() };
    for p in &out {
        std::fs::write(p, dressed(&ext(p), cues)).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    Ok(out)
}

#[cfg(test)]
mod moving {
    use super::{Path, folder_read, folder_written};

    #[test]
    fn a_folder_inside_a_portable_copy_moves_with_it() {
        let (old, new) = (Path::new("E:\\usb\\Dictagram"), Path::new("F:\\Dictagram"));
        let written = folder_written(&old.join("speech"), Some(old));
        assert_eq!(written, "speech");
        assert_eq!(folder_read(&written, Some(new)).unwrap(), new.join("speech"));
        // chosen outside the copy, or in an installed one: the whole way is kept
        let outside = folder_written(Path::new("D:\\models"), Some(old));
        assert_eq!(folder_read(&outside, Some(new)).unwrap(), Path::new("D:\\models"));
        assert_eq!(folder_written(&old.join("speech"), None), "E:\\usb\\Dictagram\\speech");
        assert_eq!(folder_read("  ", Some(new)), None);
    }
}

#[cfg(test)]
mod edits {
    #[test]
    fn export_never_writes_over_an_earlier_one() {
        let dir = std::env::temp_dir().join(format!("dictagram-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let words = [tinyasr::Word { text: "hello".into(), start: 0.0, end: 1.0, join: false }];
        let run = || super::export(&dir.join("a.wav"), &words, super::subs::Style::Standard, "srt").unwrap().remove(0);
        let (first, second) = (run(), run());
        std::fs::write(&second, "edited by hand").unwrap();
        let third = run();
        assert!(first != second && second != third && first != third);
        assert_eq!(std::fs::read_to_string(&second).unwrap(), "edited by hand");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn apply_and_new_version() {
        let dir = std::env::temp_dir().join(format!("dictagram-edit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.srt");
        let cue = |t: &str| vec![super::subs::Cue { start: 1.0, end: 2.0, lines: vec![t.into()] }];
        super::rewrite(std::slice::from_ref(&file), &cue("old"), false).unwrap();
        let copy = super::rewrite(std::slice::from_ref(&file), &cue("new"), true).unwrap();
        assert!(copy[0].ends_with("a.v2.srt"));
        assert!(std::fs::read_to_string(&file).unwrap().contains("old"));
        assert!(std::fs::read_to_string(&copy[0]).unwrap().contains("00:00:01,000 --> 00:00:02,000\r\nnew"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
