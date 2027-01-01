//! Dictagram from a terminal, for scripts and AI agents. Nothing leaves this PC: see `help`.
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::Instant;

use dictagram::agents::{self, Roots, State};
use dictagram::asr::{self, Engine, RATE, join};
use dictagram::json::quote;
use dictagram::subs::{STYLES, Style};
use dictagram::{data_dir, draft, export, models_dir, subs, transcribe_file, wav};

mod mcp;

const SKILL: &str = include_str!("../../assets/skill/SKILL.md");
const FORMATS: [&str; 5] = ["srt", "vtt", "txt", "lrc", "json"];
const HELP: &str = "Dictagram command line: offline transcription and subtitles.

  dictagram-cli transcribe <files...>   print what is said
  dictagram-cli subtitles <files...>    draft subtitles, to be read and corrected first
  dictagram-cli review <draft> <page>   show another page of a draft
  dictagram-cli finish <draft>          write the files once every page was read
  dictagram-cli languages               list the installed languages
  dictagram-cli skill                   print the skill file for AI agents
  dictagram-cli mcp                     serve these as tools to an AI agent (MCP, stdio)
  dictagram-cli agents                  list AI agents and whether Dictagram is added
  dictagram-cli agents on <names...>    add the MCP server and skill to them
  dictagram-cli agents off <names|all>  take them out again
  dictagram-cli version

Options
  --lang fa                       write this language only
  --only fa,en                    switch between these only
  --format srt,vtt,txt,lrc,json   subtitle files to write (default srt)
  --style standard|short|words    how lines are cut (default standard)
  --out-dir <folder>              write the files there
  --names \"Sara,Kyiv\"             spellings to hold the draft against
  --no-review                     subtitles: write the files at once, unread
  --codes <p..,p..>               finish: the code of every page
  --fix \"12=the right text\"       finish: replace line 12 (empty text drops it)
  --fixes <file>                  finish: the same from a UTF-8 file, one per line
  --keep 3,7                      finish: doubtful lines that are right
  --json                          one JSON object on stdout

Exit code: 0 all done, 1 something failed, 2 wrong usage.
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !matches!(args.first().map(String::as_str), None | Some("help" | "--help" | "-h" | "version" | "--version")) {
        if let Err(e) = dictagram::data::prepare() {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
    let rest = args.get(1..).unwrap_or_default();
    let result = match args.first().map(String::as_str) {
        None | Some("help" | "--help" | "-h") => say(HELP).map(|_| 0),
        Some("version" | "--version") => say(concat!(env!("CARGO_PKG_VERSION"), "\n")).map(|_| 0),
        Some("skill" | "agents" | "mcp") if !agents::enabled(&app_file("settings.txt")) => {
            Err(Fail::Run(mcp::OFF.into()))
        }
        // the file names this very program, so an agent can call it from anywhere
        Some("skill") => say(&SKILL.replace("{CLI}", &std::env::current_exe().map_or_else(|_| "dictagram-cli".into(), |p| p.display().to_string()))).map(|_| 0),
        Some("languages") => options(rest).and_then(|o| listed(o.json)).and_then(|text| say(&format!("{text}\n")).map(|_| 0)),
        Some("mcp") => Ok(mcp::serve()),
        Some("agents") => connections(rest),
        Some("review") => review(rest),
        Some("finish") => finish(rest),
        Some(cmd @ ("transcribe" | "subtitles")) => options(rest).and_then(|o| run(&o, cmd == "subtitles")),
        // the test scripts' way of calling it: files and flags, one tab-separated row each
        Some(a) if a.starts_with("--") || Path::new(a).is_file() => rows(&args).map(|_| 0),
        Some(a) => Err(Fail::Usage(format!("unknown command '{a}', see: dictagram-cli help"))),
    };
    let code = result.unwrap_or_else(|e| {
        let (text, code) = match e {
            Fail::Usage(t) => (t, 2),
            Fail::Run(t) => (t, 1),
        };
        eprintln!("error: {text}");
        code
    });
    std::process::exit(code);
}

enum Fail {
    Usage(String),
    Run(String),
}

impl From<String> for Fail {
    fn from(t: String) -> Fail {
        Fail::Run(t)
    }
}

/// A reader that stops early (`| head`) is no reason to crash.
fn say(text: &str) -> Result<(), Fail> {
    let _ = std::io::stdout().write_all(text.as_bytes());
    Ok(())
}

struct Options {
    files: Vec<PathBuf>,
    forced: Option<String>,
    only: Vec<String>,
    formats: String,
    style: Style,
    out: Option<PathBuf>,
    json: bool,
    /// Subtitles wait as a draft until they have been read.
    review: bool,
    names: Vec<String>,
}

fn options(args: &[String]) -> Result<Options, Fail> {
    let mut o = Options { files: Vec::new(), forced: None, only: Vec::new(), formats: "srt".into(), style: Style::Standard, out: None, json: false, review: true, names: Vec::new() };
    let mut args = args.iter().peekable();
    while let Some(a) = args.next() {
        let mut value = || args.next().cloned().ok_or_else(|| Fail::Usage(format!("{a} needs a value")));
        match a.as_str() {
            "--lang" => o.forced = Some(value()?),
            // PowerShell hands an unquoted `fa,en` over as two arguments: take them all back
            "--only" => {
                o.only = value()?.split(',').map(String::from).collect();
                while let Some(more) = args.next_if(|n| (2..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_lowercase()) && !Path::new(n).is_file()) {
                    o.only.push(more.clone());
                }
            }
            "--format" | "--formats" => {
                o.formats = value()?;
                while let Some(more) = args.next_if(|n| FORMATS.contains(&n.as_str()) && !Path::new(n).is_file()) {
                    o.formats = format!("{},{more}", o.formats);
                }
                if let Some(bad) = o.formats.split(',').find(|f| !FORMATS.contains(f)) {
                    return Err(Fail::Usage(format!("unknown format '{bad}', use: {}", FORMATS.join(","))));
                }
            }
            "--style" => {
                let name = value()?;
                o.style = STYLES.into_iter().find(|s| s.name() == name).ok_or_else(|| Fail::Usage(format!("unknown style '{name}'")))?;
            }
            "--out-dir" => o.out = Some(value()?.into()),
            "--json" => o.json = true,
            "--no-review" => o.review = false,
            "--names" => o.names.extend(value()?.split(',').map(String::from)),
            flag if flag.starts_with('-') => return Err(Fail::Usage(format!("unknown option {flag}"))),
            _ => o.files.push(a.into()),
        }
    }
    if o.forced.is_none() && o.only.len() == 1 {
        o.forced = o.only.pop();
    }
    Ok(o)
}

/// The app's own settings and words, so both write the same way.
fn app_file(name: &str) -> String {
    std::fs::read_to_string(dictagram::data_dir().join(name)).unwrap_or_default().trim_start_matches('\u{feff}').to_string()
}

fn setting(all: &str, key: &str) -> String {
    all.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).unwrap_or_default().trim().to_string()
}

/// Russian and Ukrainian ride along in the English model: guessed only with their keyboard.
fn has_keyboard(code: &str) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayoutList;
    let id = match code {
        "ru" => 0x19,
        "uk" => 0x22,
        _ => return true,
    };
    let mut list = [std::ptr::null_mut(); 32];
    let n = unsafe { GetKeyboardLayoutList(list.len() as i32, list.as_mut_ptr()) };
    list.iter().take(n.max(0) as usize).any(|&layout| layout as usize & 0x3ff == id)
}

fn parked(settings: &str, code: &str) -> bool {
    setting(settings, "archived").split(',').any(|c| c == code)
}

fn open() -> Result<(Engine, Vec<String>), Fail> {
    let help = "Open Dictagram, go to Languages and download one.";
    let e = Engine::open(models_dir()).map_err(|m| Fail::Run(format!("no speech models ({m}). {help}")))?;
    let installed = e.langs();
    if installed.is_empty() {
        return Err(Fail::Run(format!("no language model is installed. {help}")));
    }
    Ok((e, installed))
}

fn engine(o: &Options) -> Result<Engine, Fail> {
    let (mut e, installed) = open()?;
    if let Some(bad) = o.forced.iter().chain(&o.only).find(|c| !installed.contains(c)) {
        return Err(Fail::Run(format!("no model for '{bad}'. Installed: {}. Others are downloaded in Dictagram, Languages.", installed.join(", "))));
    }
    let settings = app_file("settings.txt");
    e.only = match &o.forced {
        Some(one) => vec![one.clone()],
        None if !o.only.is_empty() => o.only.clone(),
        None => {
            let on: Vec<String> = installed.iter().filter(|c| has_keyboard(c) && !parked(&settings, c)).cloned().collect();
            if on.is_empty() { installed } else { on }
        }
    };
    e.mixed = o.forced.is_none() && setting(&settings, "mixed") != "false";
    e.set_paragraphs(setting(&settings, "paragraphs") != "false");
    let words = app_file("words.txt");
    for line in words.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        match line.split_once('=') {
            Some((heard, written)) => e.rules.extend(asr::rule(heard, written)),
            None => e.phrases.push(line.to_string()),
        }
    }
    Ok(e)
}

struct Done {
    language: String,
    text: String,
    written: Vec<PathBuf>,
    /// The first page of the draft, when the files wait to be read.
    draft: Option<String>,
}

fn drafts() -> PathBuf {
    data_dir().join("drafts")
}

/// The person's own words are spellings every draft is held against.
fn known(names: &[String]) -> Vec<String> {
    let words = app_file("words.txt");
    let lines = words.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    lines.map(|l| l.split_once('=').map_or(l, |(_, written)| written).to_string()).chain(names.iter().cloned()).collect()
}

fn export_target(file: &Path, out: Option<&Path>) -> Result<PathBuf, String> {
    let Some(dir) = out.map(Path::to_owned).or_else(dictagram::data::exports_dir) else {
        return Ok(file.to_owned());
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot write to {}: {e}", dir.display()))?;
    Ok(dir.join(file.file_name().ok_or("the file has no name")?))
}

fn one(e: &mut Engine, o: &Options, file: &Path, subtitles: bool, step: &mut dyn FnMut(f32) -> bool) -> Result<Done, String> {
    if !file.is_file() {
        return Err("there is no such file".into());
    }
    let (language, words) = transcribe_file(e, file, o.forced.as_deref(), &mut |part, _| step(part))?;
    let mut pending = None;
    let written = if subtitles {
        let target = export_target(file, o.out.as_deref())?;
        if o.review {
            let made = draft::create(&drafts(), &target, &o.formats, subs::cues(&words, o.style), known(&o.names))?;
            pending = Some(made.page(1)?);
            Vec::new()
        } else {
            export(&target, &words, o.style, &o.formats)?
        }
    } else {
        Vec::new()
    };
    Ok(Done { language, text: join(&words), written, draft: pending })
}

fn run(o: &Options, subtitles: bool) -> Result<i32, Fail> {
    if o.files.is_empty() {
        return Err(Fail::Usage("name at least one audio or video file".into()));
    }
    let mut e = engine(o)?;
    let (mut json, mut code) = (Vec::new(), 0);
    for file in &o.files {
        // a crash in the recognizer costs this file only
        let result = catch_unwind(AssertUnwindSafe(|| one(&mut e, o, file, subtitles, &mut |_| true))).unwrap_or_else(|_| Err("the recognizer stopped unexpectedly".into()));
        let name = quote(&file.display().to_string());
        match result {
            Ok(Done { draft: Some(page), language, .. }) if o.json => {
                json.push(format!("{{\"file\":{name},\"ok\":true,\"language\":{},\"written\":[],\"draft\":{}}}", quote(&language), quote(&page)));
            }
            Ok(Done { draft: Some(page), .. }) => say(&format!("{}\n{page}Nothing is written yet: see `dictagram-cli help`, finish.\n", file.display()))?,
            Ok(done) if o.json => {
                let written: Vec<String> = done.written.iter().map(|p| quote(&p.display().to_string())).collect();
                json.push(format!("{{\"file\":{name},\"ok\":true,\"language\":{},\"text\":{},\"written\":[{}]}}", quote(&done.language), quote(&done.text), written.join(",")));
            }
            Ok(done) if subtitles => done.written.iter().try_for_each(|p| say(&format!("{}\n", p.display())))?,
            Ok(done) => {
                if o.files.len() > 1 {
                    say(&format!("== {}\n", file.display()))?;
                }
                say(&format!("{}\n", done.text))?;
            }
            Err(why) => {
                code = 1;
                eprintln!("error: {}: {why}", file.display());
                json.push(format!("{{\"file\":{name},\"ok\":false,\"error\":{}}}", quote(&why)));
                e = engine(o)?;
            }
        }
    }
    if o.json {
        say(&format!("{{\"files\":[{}]}}\n", json.join(",")))?;
    }
    Ok(code)
}

fn review(args: &[String]) -> Result<i32, Fail> {
    let [id, page] = args else { return Err(Fail::Usage("usage: review <draft> <page>".into())) };
    let page = page.parse().map_err(|_| Fail::Usage(format!("'{page}' is not a page number")))?;
    say(&draft::load(&drafts(), id)?.page(page)?)?;
    Ok(0)
}

/// `12=text`: the line and what it should say.
fn fix(entry: &str) -> Result<(usize, String), Fail> {
    let (line, text) = entry.split_once('=').ok_or_else(|| Fail::Usage(format!("'{entry}' is not <line>=<text>")))?;
    let line = line.trim().parse().map_err(|_| Fail::Usage(format!("'{line}' is not a line number")))?;
    Ok((line, text.to_string()))
}

fn finish(args: &[String]) -> Result<i32, Fail> {
    let (mut id, mut codes, mut fixes, mut keep) = (None, Vec::new(), Vec::new(), Vec::new());
    let mut args = args.iter().peekable();
    while let Some(a) = args.next() {
        let mut value = || args.next().cloned().ok_or_else(|| Fail::Usage(format!("{a} needs a value")));
        match a.as_str() {
            // PowerShell splits an unquoted list: take the rest of it too
            "--codes" => {
                codes.extend(value()?.split([',', ' ']).map(String::from));
                while let Some(more) = args.next_if(|n| n.len() == 7 && n.starts_with('p')) {
                    codes.push(more.clone());
                }
            }
            "--keep" => {
                let mut list = vec![value()?];
                while let Some(more) = args.next_if(|n| n.parse::<usize>().is_ok()) {
                    list.push(more.clone());
                }
                for n in list.iter().flat_map(|l| l.split([',', ' '])).filter(|n| !n.is_empty()) {
                    keep.push(n.parse().map_err(|_| Fail::Usage(format!("'{n}' is not a line number")))?);
                }
            }
            "--fix" => fixes.push(fix(&value()?)?),
            "--fixes" => {
                let path = value()?;
                let text = std::fs::read_to_string(&path).map_err(|e| Fail::Run(format!("{path}: {e}")))?;
                for entry in text.trim_start_matches('\u{feff}').lines().filter(|l| !l.trim().is_empty()) {
                    fixes.push(fix(entry)?);
                }
            }
            other if id.is_none() && !other.starts_with('-') => id = Some(other.to_string()),
            other => return Err(Fail::Usage(format!("unknown option {other}"))),
        }
    }
    let id = id.ok_or_else(|| Fail::Usage("usage: finish <draft> --codes <codes> [--fix 12=text] [--keep 3,7]".into()))?;
    let done = draft::load(&drafts(), &id)?.finish(&drafts(), &codes, &fixes, &keep)?;
    for f in &done.files {
        say(&format!("{}\n", f.display()))?;
    }
    say(&format!("{} lines corrected\n", done.changed))?;
    Ok(0)
}

fn listed(json: bool) -> Result<String, Fail> {
    let (e, installed) = open()?;
    let settings = app_file("settings.txt");
    let list: Vec<String> = installed.iter().map(|code| {
        let model = e.pack(code).and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
        let active = !parked(&settings, code);
        let name = asr::language_name(code);
        if json {
            format!("{{\"code\":{},\"name\":{},\"model\":{},\"active\":{active}}}", quote(code), quote(name), quote(&model))
        } else {
            format!("{code}\t{name}\t{model}{}", if active { "" } else { "\tarchived" })
        }
    }).collect();
    Ok(if json { format!("{{\"languages\":[{}]}}", list.join(",")) } else { list.join("\n") })
}

/// `agents`, `agents on <names>`, `agents off <names|all>`.
fn connections(args: &[String]) -> Result<i32, Fail> {
    let roots = Roots::here();
    // the entry has to start the program the person installed: this one
    let cli = std::env::current_exe().map_err(|e| Fail::Run(e.to_string()))?;
    let names: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    let on = match args.first().map(String::as_str) {
        None => {
            for (id, name) in agents::AGENTS {
                let state = match agents::state(id, &roots, &cli) {
                    State::Missing => "not found",
                    State::Ready => "off",
                    State::Connected => "on",
                    State::Moved => "on, another copy",
                };
                say(&format!("{id}\t{name}\t{state}\n"))?;
            }
            return Ok(0);
        }
        Some("on") => true,
        Some("off") => false,
        Some(other) => return Err(Fail::Usage(format!("unknown action '{other}', use: agents [on|off] <names>"))),
    };
    let every = !on && names == ["all"];
    let chosen: Vec<&str> = if every { agents::AGENTS.iter().map(|a| a.0).collect() } else { names };
    if let Some(bad) = chosen.iter().find(|n| !agents::AGENTS.iter().any(|a| a.0 == **n)) {
        return Err(Fail::Usage(format!("unknown agent '{bad}', see: dictagram-cli agents")));
    }
    if chosen.is_empty() {
        return Err(Fail::Usage("name at least one agent".into()));
    }
    let mut code = 0;
    for id in chosen {
        // `off all` leaves alone what never had us
        if every && !matches!(agents::state(id, &roots, &cli), State::Connected | State::Moved) {
            continue;
        }
        let done = if on { agents::connect(id, &roots, &cli) } else { agents::disconnect(id, &roots) };
        match done {
            Ok(()) => say(&format!("{id}\t{}\n", if on { "on" } else { "off" }))?,
            Err(why) => {
                code = 1;
                eprintln!("error: {id}: {why}");
            }
        }
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_text_is_ascii_and_escaped() {
        assert_eq!(quote("a\"b\\c\nسلام"), "\"a\\\"b\\\\c\\u000a\\u0633\\u0644\\u0627\\u0645\"");
    }

    #[test]
    fn options_refuse_what_they_do_not_know() {
        let args = |a: &[&str]| options(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert!(args(&["--format", "doc", "a.wav"]).is_err());
        assert!(args(&["--nope"]).is_err());
        assert!(args(&["--lang"]).is_err());
        assert_eq!(args(&["--only", "fa", "a.wav"]).ok().and_then(|o| o.forced).as_deref(), Some("fa"));
        let split = args(&["--format", "srt", "vtt", "--only", "fa", "en", "a.wav"]).ok().unwrap();
        assert_eq!((split.formats.as_str(), split.only.len(), split.files.len()), ("srt,vtt", 2, 1));
    }
}

/// `cli [--lang fa] [--export] [--only fa,en] [--out result.tsv] files`: the rows the scoring scripts read.
fn rows(args: &[String]) -> Result<(), Fail> {
    let (mut forced, mut save, mut out, mut mixed, mut files) = (None, false, None, true, Vec::new());
    let mut only = Vec::new();
    let mut style = Style::Standard;
    let mut formats = String::from("srt");
    let mut args = args.iter().cloned();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--lang" => forced = args.next(),
            "--only" => only = args.next().unwrap_or_default().split(',').map(String::from).collect(),
            "--export" => save = true,
            "--formats" => (save, formats) = (true, args.next().unwrap_or_default()),
            "--style" => style = Style::from_name(&args.next().unwrap_or_default()),
            "--no-mixed" => mixed = false,
            "--out" => out = args.next(),
            _ => files.push(PathBuf::from(a)),
        }
    }
    if files.is_empty() {
        return Err(Fail::Usage("usage: cli [--lang xx] [--export] [--no-mixed] [--out file.tsv] audio files".into()));
    }
    // the result file is emptied first, so it must not be one of the recordings
    if let Some(p) = out.as_ref().and_then(|p| std::fs::canonicalize(p).ok()) {
        if files.iter().any(|f| std::fs::canonicalize(f).is_ok_and(|f| f == p)) {
            return Err(Fail::Run("--out names one of the audio files".into()));
        }
    }
    let mut e = Engine::open(models_dir())?;
    e.mixed = mixed;
    e.only = only;
    let mut sink: Box<dyn Write> = match &out {
        Some(p) => Box::new(std::fs::File::create(p).map_err(|e| e.to_string())?),
        None => Box::new(std::io::stdout()),
    };
    for f in files {
        let ms = wav::load(&f)?.len() * 1000 / RATE;
        let t = Instant::now();
        let (lang, words) = transcribe_file(&mut e, &f, forced.as_deref(), &mut |_, _| true)?;
        let spent = t.elapsed().as_millis();
        if save {
            export(&export_target(&f, None)?, &words, style, &formats)?;
        }
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        writeln!(sink, "{name}\t{lang}\t1.00\t{ms}\t{spent}\t{}", join(&words).replace('\n', " ")).map_err(|e| e.to_string())?;
    }
    Ok(())
}
