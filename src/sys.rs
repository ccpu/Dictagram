//! Settings, clipboard, auto-paste, start with Windows.
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering::Relaxed};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[derive(Clone)]
pub struct Config {
    /// Empty: detect automatically.
    pub lang: String,
    pub mixed: bool,
    pub paragraphs: bool,
    pub paste: bool,
    pub enter: bool,
    /// Put the cursor in a text box when it is not in one, and which box to take.
    pub find_box: bool,
    pub largest_box: bool,
    /// Say how to get the words back when they may not have landed.
    pub paste_note: bool,
    pub autostart: bool,
    /// Seconds of silence that end hands-free dictation; 0 keeps listening.
    pub auto_stop: u32,
    /// Microphone by name; empty: the Windows default.
    pub mic: String,
    /// Keep dictated text on this PC, so none is lost.
    pub history: bool,
    /// Subtitle style for files: standard, short or words.
    pub subtitles: String,
    pub file_langs: String,
    /// Languages put away: never picked unless chosen by hand.
    pub archived: String,
    pub formats: String,
    /// The key combination above also starts and finishes.
    /// The key to talk with: rctrl, ralt, caps, off, or "vk:" and a virtual key number.
    pub talk_key: String,
    /// What that key does: one of `TALK_MODES`.
    pub talk_mode: String,
    pub allow_remapped: bool,
    /// Size of the dictation panel: small, normal or large.
    pub panel: String,
    /// A soft tick when listening starts and ends.
    pub sounds: bool,
    /// Leave out the full stop at the end of what is pasted.
    pub no_period: bool,
    /// Write numbers as 0-9 whatever the language.
    pub latin_digits: bool,
    /// Say "comma" or "new line" and get the mark, not the words.
    pub voice_commands: bool,
    /// Carry those out in the panel too, while still speaking.
    pub live_commands: bool,
    /// Whose commands "What you can say" lists; empty: picked automatically.
    pub say_lang: String,
    /// Off: connected agents are offered no tools and nothing is loaded.
    pub agent_server: bool,
    /// Seconds the models stay in memory when unused; 0 keeps them.
    pub keep_ready: u32,
    /// Folder for subtitles; empty: next to each file.
    pub out_dir: String,
    /// What the panel shows: "live", "voice" (no words) or "off".
    pub panel_style: String,
    /// The panel sits at the top of the screen instead of the bottom.
    pub panel_top: bool,
    /// The panel, the menus and the pages move; off keeps them still.
    pub motion: bool,
    /// The key that throws a dictation away (0: none), with its modifiers.
    pub cancel_vk: u32,
    /// Pastes the last dictation again; 0 is off. `AGAIN_ARROW` without modifiers: Right Ctrl + ←.
    pub again_vk: u32,
    pub again_mods: u32,
    pub cancel_mods: u32,
    /// The speakers are silent while you speak.
    pub mute: bool,
    /// How words get in, one of PASTE_WAYS.
    pub paste_way: String,
    /// The clipboard gets back what it held before a paste.
    pub keep_clipboard: bool,
    /// Recordings kept for History; 0 keeps none.
    pub keep_audio: u32,
}

/// Whether this launch follows an update, and the version you came from while its news is unread.
/// Updates nobody looked at add up, so a long jump lists everything in between.
pub fn versions_seen(now: &str, used_before: bool) -> (bool, String) {
    let dir = data_dir();
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap_or_default().trim().to_string();
    let (mut before, unread) = (read("version.txt"), read("news.txt"));
    let _ = std::fs::write(dir.join("version.txt"), now);
    // before 0.1.5 the version was not written down
    if before.is_empty() {
        before = if used_before { "0.1.4" } else { now }.into();
    }
    let updated = crate::changelog::newer(now, &before);
    let since = if unread.is_empty() { before } else { unread };
    let _ = std::fs::write(dir.join("news.txt"), &since);
    (updated, since)
}

pub fn news_read(now: &str) {
    let _ = std::fs::write(data_dir().join("news.txt"), now);
}

pub fn data_dir() -> PathBuf {
    let d = dictagram::data_dir();
    let _ = std::fs::create_dir_all(&d);
    d
}

impl Config {
    /// As installed: Right Ctrl.
    pub fn new() -> Config {
        Config { lang: String::new(), mixed: true, paragraphs: true, paste: true, enter: false, find_box: true, largest_box: false, paste_note: true, autostart: false, auto_stop: 0, mic: String::new(), history: false, subtitles: String::new(), file_langs: String::new(), archived: String::new(), formats: "srt".into(), talk_key: "rctrl".into(), talk_mode: "tap-hold".into(), allow_remapped: false, panel: "normal".into(), sounds: false, no_period: false, latin_digits: false, voice_commands: true, live_commands: true, say_lang: String::new(), agent_server: false, keep_ready: 30, out_dir: String::new(), panel_style: "live".into(), panel_top: false, motion: true, cancel_vk: VK_ESCAPE as u32, cancel_mods: 0, mute: true, paste_way: "ctrl-v".into(), keep_clipboard: false, keep_audio: 0, again_vk: AGAIN_ARROW, again_mods: 0 }
    }

    pub fn load() -> Config {
        Config::read(&std::fs::read_to_string(data_dir().join("settings.txt")).unwrap_or_default())
    }

    fn read(text: &str) -> Config {
        let mut c = Config::new();
        c.agent_server = dictagram::agents::enabled(text);
        // 0.1.5 wrote "mute=false" for everyone who never chose it; that is turned on once
        let mut chosen = false;
        // up to 0.1.7 "voice_commands=false" was written for everyone: both are turned on once
        let mut voiced = false;
        let mut old = (MOD_CONTROL | MOD_SHIFT, VK_SPACE as u32);
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k {
                "mods" => old.0 = v.parse().unwrap_or(old.0),
                "vk" => old.1 = v.parse().unwrap_or(old.1),
                "lang" => c.lang = v.to_string(),
                "mixed" => c.mixed = v == "true",
                "paragraphs" => c.paragraphs = v == "true",
                "paste" => c.paste = v == "true",
                "enter" => c.enter = v == "true",
                "find_box" => c.find_box = v == "true",
                "largest_box" => c.largest_box = v == "true",
                "paste_note" => c.paste_note = v == "true",
                "autostart" => c.autostart = v == "true",
                "auto_stop" => c.auto_stop = v.parse().unwrap_or(0),
                "mic" => c.mic = v.to_string(),
                "history" => c.history = v == "true",
                "subtitles" => c.subtitles = v.to_string(),
            "file_langs" => c.file_langs = v.to_string(),
            "archived" => c.archived = v.to_string(),
            "formats" => c.formats = v.to_string(),
                "talk_key" => c.talk_key = v.to_string(),
                "allow_remapped" => c.allow_remapped = v == "true",
                "talk_mode" if TALK_MODES.contains(&v) => c.talk_mode = v.to_string(),
                "panel" => c.panel = v.to_string(),
                "sounds" => c.sounds = v == "true",
                "no_period" => c.no_period = v == "true",
                "latin_digits" => c.latin_digits = v == "true",
                "voice_commands" => c.voice_commands = v == "true",
                    "live_commands" => c.live_commands = v == "true",
                "say_lang" => c.say_lang = v.to_string(),
                "keep_ready" => c.keep_ready = v.parse().unwrap_or(c.keep_ready),
                "out_dir" => c.out_dir = v.to_string(),
                "panel_style" if PANEL_STYLES.contains(&v) => c.panel_style = v.to_string(),
                "panel_top" => c.panel_top = v == "true",
                "motion" => c.motion = v == "true",
                "paste_again_vk" => c.again_vk = v.parse().unwrap_or(c.again_vk),
                "paste_again_mods" => c.again_mods = v.parse().unwrap_or(c.again_mods),
                "cancel_vk" => c.cancel_vk = v.parse().unwrap_or(c.cancel_vk),
                "cancel_mods" => c.cancel_mods = v.parse().unwrap_or(0),
                "mute" => c.mute = v == "true",
                "mute_set" => chosen = true,
                "voice_set" => voiced = true,
                "paste_way" if PASTE_WAYS.contains(&v) => c.paste_way = v.to_string(),
                "keep_clipboard" => c.keep_clipboard = v == "true",
                "keep_audio" => c.keep_audio = v.parse().unwrap_or(c.keep_audio),
                _ => {}
            }
        }
        c.mute |= !chosen;
        c.voice_commands |= !voiced;
        c.live_commands |= !voiced;
        // a damaged file must never turn a plain letter into a shortcut for the whole PC
        if c.again_vk != 0 && (c.again_mods, c.again_vk) != (0, AGAIN_ARROW) && !shortcut_fits(c.again_mods, c.again_vk) {
            (c.again_mods, c.again_vk) = (0, AGAIN_ARROW);
        }
        // up to 0.1.5 a second, press-to-start shortcut existed; with no talk key it was the only way in
        if c.talk_key == "off" {
            let kept = (old.0 < 16 && old.1 < 256).then(|| talk_name(old.1 | old.0 << 16)).flatten();
            match kept {
                Some(name) => (c.talk_key, c.talk_mode) = (name, "tap".into()),
                None => c.talk_key = "rctrl".into(),
            }
        }
        c
    }

    pub fn save(&self) {
        let c = self;
        let text = format!(
            "lang={}\nmixed={}\nparagraphs={}\npaste={}\nenter={}\nautostart={}\nauto_stop={}\nmic={}\nhistory={}\nsubtitles={}\narchived={}\nfile_langs={}\nformats={}\ntalk_key={}\ntalk_mode={}\npanel={}\nsounds={}\nno_period={}\nlatin_digits={}\nvoice_commands={}\nagent_integration={}\nkeep_ready={}\nfind_box={}\nlargest_box={}\npaste_note={}\nout_dir={}\n",
            c.lang, c.mixed, c.paragraphs, c.paste, c.enter, c.autostart, c.auto_stop, c.mic, c.history, c.subtitles, c.archived, c.file_langs, c.formats, c.talk_key, c.talk_mode, c.panel, c.sounds, c.no_period, c.latin_digits, c.voice_commands, c.agent_server, c.keep_ready, c.find_box, c.largest_box, c.paste_note, c.out_dir
        );
        let more = format!(
            "panel_style={}\npanel_top={}\nmotion={}\ncancel_vk={}\ncancel_mods={}\nmute={}\npaste_way={}\nkeep_clipboard={}\nkeep_audio={}\npaste_again_vk={}\npaste_again_mods={}\nlive_commands={}\nsay_lang={}\nallow_remapped={}\nmute_set=1\nvoice_set=1\n",
            c.panel_style, c.panel_top, c.motion, c.cancel_vk, c.cancel_mods, c.mute, c.paste_way, c.keep_clipboard, c.keep_audio, c.again_vk, c.again_mods, c.live_commands, c.say_lang, c.allow_remapped
        );
        let _ = std::fs::write(data_dir().join("settings.txt"), text + &more);
    }

    pub fn panel_scale(&self) -> f32 {
        match self.panel.as_str() {
            "small" => 0.85,
            "large" => 1.2,
            _ => 1.0,
        }
    }

}

/// Keys pressed together, such as "Ctrl + Shift + Space".
pub fn chord_name(mods: u32, vk: u32) -> String {
    let mut s = String::new();
    for (bit, name) in [(MOD_CONTROL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift"), (MOD_WIN, "Win")] {
        if mods & bit != 0 {
            s.push_str(name);
            s.push_str(" + ");
        }
    }
    let named = [(0x08, "Backspace"), (0x09, "Tab"), (0x0D, "Enter"), (0x13, "Pause"), (0x1B, "Esc"), (0x20, "Space"), (0x21, "Page Up"), (0x22, "Page Down"), (0x23, "End"), (0x24, "Home"), (0x25, "Left"), (0x26, "Up"), (0x27, "Right"), (0x28, "Down"), (0x2D, "Insert"), (0x2E, "Delete"), (0x5D, "Menu"), (0x91, "Scroll Lock"), (0xC0, "`")];
    match vk as u16 {
        v @ VK_F1..=VK_F24 => s.push_str(&format!("F{}", v - VK_F1 + 1)),
        v @ (0x30..=0x39 | 0x41..=0x5A) => s.push(v as u8 as char),
        v @ 0x60..=0x69 => s.push_str(&format!("Num {}", v - 0x60)),
        v => match named.iter().find(|n| n.0 == v) {
            Some(n) => s.push_str(n.1),
            None => s.push_str(&format!("key {v}")),
        },
    }
    s
}

/// The Left arrow. With no modifiers it stands for the built-in "paste last again", Right Ctrl + ←:
/// watched by the keyboard hook, so no program loses a shortcut to it (Left Ctrl + arrows still
/// jump over words, and Ctrl + . stays the editor's).
pub const AGAIN_ARROW: u32 = 0x25;

/// What the "paste last again" shortcut is called; empty when it is off.
pub fn again_name(mods: u32, vk: u32) -> String {
    match (mods, vk) {
        (_, 0) => String::new(),
        (0, AGAIN_ARROW) => "Right Ctrl + \u{2190}".into(),
        _ => chord_name(mods, vk),
    }
}

pub const PANEL_STYLES: [&str; 3] = ["live", "voice", "off"];
pub const TYPE_ONLY: &str = "type-only";
pub const PASTE_WAYS: [&str; 5] = ["ctrl-v", "shift-insert", "ctrl-shift-v", "type", TYPE_ONLY];


const WORDS_HELP: &str = "# Dictagram: my words
# One name or term per line: recognition leans toward it (Evilenor, Dictagram, ...).
# Or  heard = written  : whenever the left side comes out, the right side is written instead.
# Lines starting with # are ignored. Saved changes apply to the next dictation.
#
# Examples (remove the # to use them):
# پرزنتیشن = presentation
# آپدیت = update
# گیت هاب = GitHub
";

pub fn words_file() -> PathBuf {
    let f = data_dir().join("words.txt");
    if !f.exists() {
        let _ = std::fs::write(&f, WORDS_HELP.replace('\n', "\r\n"));
    }
    f
}

/// Custom names and jargon, and "heard = written" pairs, from words.txt.
pub fn phrases() -> (Vec<String>, dictagram::asr::Rules) {
    let text = std::fs::read_to_string(data_dir().join("words.txt")).unwrap_or_default();
    let (mut words, mut rules) = (Vec::new(), Vec::new());
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        match line.split_once('=') {
            Some((heard, written)) => rules.extend(dictagram::asr::rule(heard, written)),
            None => words.push(line.to_string()),
        }
    }
    (words, rules)
}

fn set_clipboard_once(owner: HWND, text: &str) -> bool {
    let w = wide(text);
    unsafe {
        if OpenClipboard(owner) == 0 {
            return false;
        }
        EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
        let mut ok = false;
        if !mem.is_null() {
            let p = GlobalLock(mem) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                GlobalUnlock(mem);
                ok = !SetClipboardData(13, mem as _).is_null(); // CF_UNICODETEXT
            }
        }
        CloseClipboard();
        ok
    }
}

/// Another program may hold the clipboard for a moment, so try a few times.
fn set_clipboard(owner: HWND, text: &str) -> bool {
    #[cfg(feature = "uitest")]
    return { let _ = owner; probe("clipboard.txt", text); note("delivered.txt", &format!("[{}]\n", text.replace('\n', "|"))); true };
    (0..8).any(|attempt| {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        set_clipboard_once(owner, text)
    })
}

// Don't turn our own paste, caret movement or menu masking into a talk shortcut.
const OWN_KEY: usize = 0x44_47_4B;

fn key(vk: u16, up: bool) {
    #[cfg(feature = "uitest")]
    if true {
        return note("keys.txt", &format!("{vk}{} ", if up { '-' } else { '+' }));
    }
    let input = key_input(vk, up);
    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
}

fn key_input(vk: u16, up: bool) -> INPUT {
    // the scan code a real keyboard would send: some web views drop keys that come without one
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
    // End, the arrows, the Windows keys and the right-hand Ctrl and Alt are "extended" keys
    let extended = matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x5C | 0xA3 | 0xA5);
    let flags = if up { KEYEVENTF_KEYUP } else { 0 } | if extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: OWN_KEY } },
    }
}

/// Ctrl + End: after a click put the keyboard in a box, new words go after the old ones.
pub fn caret_to_end() {
    const VK_END: u16 = 0x23;
    key(VK_CONTROL, false);
    key(VK_END, false);
    key(VK_END, true);
    key(VK_CONTROL, true);
}

/// Windows silently drops keys a normal program types into one that runs as administrator.
pub fn out_of_reach(window: HWND) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

    // None: Windows would not even let us look, which is how it treats an elevated program
    let elevated = |process: HANDLE| unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut info = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut size = 0;
        let ok = GetTokenInformation(token, TokenElevation, (&raw mut info).cast(), size_of::<TOKEN_ELEVATION>() as u32, &mut size);
        CloseHandle(token);
        (ok != 0).then_some(info.TokenIsElevated != 0)
    };
    unsafe {
        if elevated(GetCurrentProcess()) == Some(true) {
            return false;
        }
        let mut id = 0;
        GetWindowThreadProcessId(window, &mut id);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return false;
        }
        let state = elevated(process);
        CloseHandle(process);
        state != Some(false)
    }
}

/// Puts the text on the clipboard and, if asked, types Ctrl+V into the window that has the focus.
pub fn deliver(owner: HWND, text: &str, paste: bool, enter: bool) -> bool {
    if !set_clipboard(owner, text) {
        return false;
    }
    if paste {
        // keys of the shortcut that are still held would turn Ctrl+V into something else
        for vk in [VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN, VK_LCONTROL, VK_RCONTROL] {
            if unsafe { GetAsyncKeyState(vk as i32) } < 0 {
                key(vk, true);
            }
        }
        key(VK_CONTROL, false);
        key(0x56, false);
        std::thread::sleep(std::time::Duration::from_millis(12));
        key(0x56, true);
        key(VK_CONTROL, true);
        if enter {
            std::thread::sleep(std::time::Duration::from_millis(120));
            key(VK_RETURN, false);
            key(VK_RETURN, true);
        }
    }
    true
}

/// What the clipboard holds, format by format: text, pictures, copied files, rich text.
type Held = Vec<(u32, Vec<u8>)>;

fn clipboard_held(owner: HWND) -> Option<Held> {
    use windows_sys::Win32::System::DataExchange::{EnumClipboardFormats, GetClipboardData};
    use windows_sys::Win32::System::Memory::GlobalSize;
    #[cfg(feature = "uitest")]
    if true {
        let _ = owner;
        let had = std::fs::read_to_string(PathBuf::from(std::env::var_os("DG_HITS").unwrap_or_default()).join("had.txt")).ok()?;
        return Some(vec![(13, had.encode_utf16().flat_map(u16::to_le_bytes).collect())]);
    }
    unsafe {
        if OpenClipboard(owner) == 0 {
            return None;
        }
        let (mut held, mut total, mut format) = (Held::new(), 0usize, 0);
        loop {
            format = EnumClipboardFormats(format);
            if format == 0 {
                break;
            }
            // these are drawing handles, not memory; Windows makes the bitmap again from the DIB
            if matches!(format, 2 | 3 | 9 | 14 | 0x80 | 0x82 | 0x83 | 0x8E | 0x200..=0x3FF) {
                continue;
            }
            let mem = GetClipboardData(format);
            if mem.is_null() {
                continue;
            }
            let size = GlobalSize(mem as _);
            total = total.saturating_add(size);
            // too much to hold on to
            if total > 256 << 20 {
                held.clear();
                break;
            }
            let p = GlobalLock(mem as _) as *const u8;
            if !p.is_null() {
                held.push((format, std::slice::from_raw_parts(p, size).to_vec()));
                GlobalUnlock(mem as _);
            }
        }
        CloseClipboard();
        (!held.is_empty()).then_some(held)
    }
}

fn give_back_now(owner: HWND, held: &Held) {
    #[cfg(feature = "uitest")]
    if true {
        let _ = owner;
        for (_, bytes) in held {
            let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            note("gaveback.txt", &format!("[{}]\n", String::from_utf16_lossy(&units)));
        }
        return;
    }
    unsafe {
        if !(0..8).any(|attempt| {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            OpenClipboard(owner) != 0
        }) {
            return;
        }
        EmptyClipboard();
        for (format, bytes) in held {
            let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1));
            if mem.is_null() {
                continue;
            }
            let p = GlobalLock(mem) as *mut u8;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
                GlobalUnlock(mem);
                SetClipboardData(*format, mem as _);
            }
        }
        CloseClipboard();
    }
}

/// Types the words as a keyboard would, for programs that refuse a paste. A new line goes as
/// Shift + Enter, so a chat does not send half a message.
fn type_text(window: HWND, text: &str, direct: bool) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    #[cfg(feature = "uitest")]
    if true {
        note("typed.txt", &format!("[{}]\n", text.replace('\n', "|")));
        return true;
    }
    if direct && let Some(sent) = crate::field::insert_at_caret(window, text) {
        return sent;
    }
    // Give slower editors time between small bursts. Keep surrogate pairs and Shift + Enter together.
    let mut chars = text.chars().filter(|&ch| ch != '\r').peekable();
    let mut inputs = Vec::with_capacity(32);
    while chars.peek().is_some() {
        inputs.clear();
        for ch in chars.by_ref().take(8) {
            if ch == '\n' {
                inputs.extend([key_input(VK_SHIFT, false), key_input(VK_RETURN, false), key_input(VK_RETURN, true), key_input(VK_SHIFT, true)]);
                continue;
            }
            for &unit in ch.encode_utf16(&mut [0; 2]).iter() {
                for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
                    let key = KEYBDINPUT { wVk: 0, wScan: unit, dwFlags: flags, time: 0, dwExtraInfo: OWN_KEY };
                    inputs.push(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: key } });
                }
            }
        }
        if unsafe { GetForegroundWindow() } != window {
            return false;
        }
        let count = inputs.len() as u32;
        if unsafe { SendInput(count, inputs.as_ptr(), size_of::<INPUT>() as i32) } != count {
            return false;
        }
        if chars.peek().is_some() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    true
}

/// Lets go of held modifiers, which would turn the keys that follow into something else.
fn let_go() {
    for vk in [VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN, VK_LCONTROL, VK_RCONTROL] {
        if unsafe { GetAsyncKeyState(vk as i32) } < 0 {
            key(vk, true);
        }
    }
}

/// Puts the words into the window that has the focus, the chosen way. `keep`: what the clipboard
/// held comes back afterwards.
pub fn put(owner: HWND, window: HWND, text: &str, way: &str, keep: bool, enter: bool) -> Result<(), &'static str> {
    const INTERRUPTED: &str = "Typing stopped. Check the text box before retrying.";
    // The original "type" mode keeps a Ctrl + V fallback. Type only skips even the snapshot.
    let copy = way != TYPE_ONLY;
    let had = if copy && keep { clipboard_held(owner) } else { None };
    if copy && !set_clipboard(owner, text) {
        return Err("The clipboard is busy, the text was not copied.");
    }
    let_go();
    if matches!(way, "type" | TYPE_ONLY) {
        if !type_text(window, text, !copy) {
            return Err(INTERRUPTED);
        }
    } else {
        let chord: &[u16] = match way {
            "shift-insert" => &[VK_SHIFT, VK_INSERT],
            "ctrl-shift-v" => &[VK_CONTROL, VK_SHIFT, 0x56],
            _ => &[VK_CONTROL, 0x56],
        };
        for &vk in chord {
            key(vk, false);
        }
        std::thread::sleep(std::time::Duration::from_millis(12));
        for &vk in chord.iter().rev() {
            key(vk, true);
        }
    }
    if let Some(had) = had {
        give_back(owner as isize, had, crate::field::missed);
    }
    if enter {
        std::thread::sleep(std::time::Duration::from_millis(120));
        if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } != window {
            return Err(INTERRUPTED);
        }
        key(VK_RETURN, false);
        key(VK_RETURN, true);
    }
    Ok(())
}

/// A moment after a paste, the clipboard gets back what it held, unless the words did not land
/// or something else has been copied since.
fn give_back(owner: isize, had: Held, landed: fn() -> u32) {
    let (ours, missed) = (clipboard_turn(), landed());
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1600));
        if landed() == missed && clipboard_turn() == ours {
            give_back_now(owner as HWND, &had);
        }
    });
}

/// A number that changes each time anything is copied.
fn clipboard_turn() -> u32 {
    // the test build writes no clipboard, so what you copy while it runs must not fail it
    #[cfg(feature = "uitest")]
    return 0;
    #[cfg(not(feature = "uitest"))]
    unsafe {
        windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber()
    }
}

/// The name this copy goes by. A test build keeps to its own, so it never touches yours.
pub const APP: &str = if cfg!(feature = "uitest") { "Dictagram-uitest" } else { "Dictagram" };

#[cfg(feature = "uitest")]
pub fn probe(file: &str, text: &str) {
    if let Some(d) = std::env::var_os("DG_HITS") {
        let _ = std::fs::write(PathBuf::from(d).join(file), text);
    }
}

/// Like probe, but adds to the file: for things that happen more than once.
#[cfg(feature = "uitest")]
pub fn note(file: &str, text: &str) {
    use std::io::Write;
    if let Some(d) = std::env::var_os("DG_HITS") {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(PathBuf::from(d).join(file)) {
            let _ = f.write_all(text.as_bytes());
        }
    }
}

#[cfg(feature = "uitest")]
pub fn picked() -> Vec<PathBuf> {
    let file = PathBuf::from(std::env::var_os("DG_HITS").unwrap_or_default()).join("pick.txt");
    std::fs::read_to_string(file).unwrap_or_default().lines().map(PathBuf::from).collect()
}

static BUSY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// While one of these is alive the screen stays on, the PC stays awake and no screen saver starts.
pub struct Awake;

impl Default for Awake {
    fn default() -> Awake {
        BUSY.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        keeper().unpark();
        Awake
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        BUSY.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        keeper().unpark();
    }
}

/// The one thread that holds the request: Windows ties it to the thread that made it.
fn keeper() -> &'static std::thread::Thread {
    use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
    static KEEPER: std::sync::OnceLock<std::thread::JoinHandle<()>> = std::sync::OnceLock::new();
    KEEPER.get_or_init(|| std::thread::spawn(|| {
        let mut held = false;
        loop {
            let busy = BUSY.load(std::sync::atomic::Ordering::SeqCst) > 0;
            if busy != held {
                held = busy;
                unsafe { SetThreadExecutionState(if busy { ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS }) };
                #[cfg(feature = "uitest")]
                note("awake.txt", if busy { "on " } else { "off " });
            }
            if busy {
                nudge();
                std::thread::park_timeout(std::time::Duration::from_secs(30));
            } else {
                std::thread::park();
            }
        }
    })).thread()
}

/// A mouse move of no distance: the pointer stays put, and the screen saver's idle clock starts over.
fn nudge() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT};
    if cfg!(feature = "uitest") {
        return;
    }
    let input = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: MOUSEEVENTF_MOVE, time: 0, dwExtraInfo: 0 } } };
    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
}

const APPROVED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";

/// The portable copy has its own line in the startup list, so it never takes the installed one's.
fn run_name() -> Vec<u16> {
    if dictagram::portable().is_some() { wide(&format!("{APP} Portable")) } else { wide(APP) }
}

/// True when Task Manager's Startup page has switched us off.
pub fn autostart_blocked() -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_BINARY};
    let (mut data, mut len) = ([0u8; 12], 12u32);
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(APPROVED).as_ptr(), run_name().as_ptr(), RRF_RT_REG_BINARY, std::ptr::null_mut(), data.as_mut_ptr() as _, &mut len) };
    read == 0 && data[0] & 1 == 1
}

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

/// True when this PC's startup list has our line.
fn registered() -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_SZ};
    unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), run_name().as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) == 0 }
}

/// Writes the startup entry again when the switch is on: the program may have moved, or the entry
/// been cleared. A portable copy only follows an entry this PC already has, so carrying the
/// folder to another computer never adds it to that computer's startup.
pub fn heal_autostart() {
    let mut cfg = Config::load();
    if !cfg.autostart || autostart_blocked() {
        return;
    }
    if dictagram::portable().is_some() && !registered() {
        cfg.autostart = false;
        cfg.save();
    } else {
        set_autostart(true);
    }
}

pub fn set_autostart(on: bool) {
    let sub = wide(RUN);
    let name = run_name();
    unsafe {
        if on {
            // switching it on here also lifts a Task Manager block
            RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(APPROVED).as_ptr(), name.as_ptr());
            let exe = std::env::current_exe().unwrap_or_default();
            let cmd = wide(&format!("\"{}\" --startup", exe.display()));
            RegSetKeyValueW(HKEY_CURRENT_USER, sub.as_ptr(), name.as_ptr(), REG_SZ, cmd.as_ptr() as _, (cmd.len() * 2) as u32);
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, sub.as_ptr(), name.as_ptr());
        }
    }
}

/// The program behind `window`, when it is another copy than this one.
pub fn other_copy(window: HWND) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let (mut pid, mut name, mut len) = (0u32, [0u16; 1024], 1024u32);
    unsafe {
        GetWindowThreadProcessId(window, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let read = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if read == 0 {
            return None;
        }
    }
    let other = String::from_utf16_lossy(&name[..len as usize]);
    let mine = std::env::current_exe().ok()?.to_string_lossy().to_lowercase();
    (other.to_lowercase() != mine).then_some(other)
}

/// A plain Windows message, for what has to be said before there is any window of ours.
pub fn tell(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_SETFOREGROUND, MessageBoxW};
    #[cfg(feature = "uitest")]
    if true {
        return probe("told.txt", text);
    }
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Dictagram").as_ptr(), MB_ICONINFORMATION | MB_SETFOREGROUND) };
}

static TARGET: AtomicIsize = AtomicIsize::new(0);
static ID: AtomicI32 = AtomicI32::new(0);
static HELD: AtomicBool = AtomicBool::new(false);
static ALLOW_REMAPPED: AtomicBool = AtomicBool::new(false);
// Only the source that pressed a combination can release it.
static REMAPPED_HELD: AtomicBool = AtomicBool::new(false);

static TOUCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static PASTED: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// True when the last paste went into `window` and nothing was typed or clicked since.
pub fn follows_on(window: HWND) -> bool {
    !TOUCHED.load(Relaxed) && PASTED.load(Relaxed) == window as isize
}

pub fn pasted(window: HWND) {
    PASTED.store(window as isize, Relaxed);
    TOUCHED.store(false, Relaxed);
}

/// Puts a floating window in front of every other one, without taking the keyboard. Showing it
/// is not enough: it would come back behind any window that went on top since.
pub fn raise(hwnd: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe { SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
}

/// What went wrong, in a short file with no dictated words in it.
pub fn trouble(line: &str) {
    use std::io::Write;
    let path = data_dir().join("run.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 64 * 1024) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = writeln!(file, "{now} {line}");
    }
}

/// How often the hooks are put back.
const HOOK_EVERY: u32 = if cfg!(feature = "uitest") { 2_000 } else { 10_000 };

/// A new hook first, the old one off after: at no moment is the key unwatched.
unsafe fn renew(hook: &mut windows_sys::Win32::UI::WindowsAndMessaging::HHOOK, kind: i32, proc: unsafe extern "system" fn(i32, usize, isize) -> isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let fresh = unsafe { SetWindowsHookExW(kind, Some(proc), null_mut(), 0) };
    if fresh.is_null() {
        return trouble("the keyboard or mouse hook could not be put back");
    }
    unsafe { UnhookWindowsHookEx(std::mem::replace(hook, fresh)) };
    #[cfg(feature = "uitest")]
    note("hooks.txt", "ok ");
}

/// Sends the talk key to the window: 1 press, 0 release, 2 used in a shortcut, 3 pressed with
/// Shift down, 4 keep it open (hands-free), 5 used with the mouse; each with when it happened
/// (milliseconds since Windows started). 6 is a key taken for the settings, with which one.
fn post(what: usize, with: u32) {
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(TARGET.load(Relaxed) as HWND, ID.load(Relaxed) as u32, what, with as isize) };
}

/// Right Ctrl let go where no hook hears it (the lock screen, a permission prompt, an
/// administrator's window): Windows knows the key is up, so the release is sent now.
fn lost_release() {
    if TALK.load(Relaxed) == 0xA3 && unsafe { GetAsyncKeyState(0xA3) } >= 0 && HELD.swap(false, Relaxed) {
        post(0, unsafe { GetTickCount() });
        trouble("a release of the talk key never arrived");
    }
}

/// Both hooks live on a thread of their own, so no key or click ever waits for drawing, and
/// Windows never drops the talk key for answering late. Clicks elsewhere may move the caret.
fn watch_input() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
    std::thread::spawn(|| unsafe {
        // ahead of the recognizer, which fills every core: Windows drops a hook that answers late
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let mut keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(right_ctrl), null_mut(), 0);
        let mut mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(clicked), null_mut(), 0);
        // and it drops one without saying so (a busy or paged-out PC, after sleep), so both are
        // put back every few seconds
        SetTimer(null_mut(), 0, HOOK_EVERY, None);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_TIMER {
                renew(&mut keys, WH_KEYBOARD_LL, right_ctrl);
                renew(&mut mouse, WH_MOUSE_LL, clicked);
                lost_release();
            }
        }
    });
}

unsafe extern "system" fn clicked(code: i32, wp: usize, lp: isize) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    if code < 0 {
        return unsafe { CallNextHookEx(null_mut(), code, wp, lp) };
    }
    let click = unsafe { &*(lp as *const MSLLHOOKSTRUCT) };
    let message = wp as u32;
    let button = matches!(message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN);
    if click.dwExtraInfo != crate::field::OWN_CLICK {
        // the two side buttons can be the talk key
        if matches!(message, WM_XBUTTONDOWN | WM_XBUTTONUP) {
            let vk = if click.mouseData >> 16 == 1 { 0x05 } else { 0x06 };
            let down = message == WM_XBUTTONDOWN;
            if captured(vk, down) {
                return 1;
            }
            let ours = TALK.load(Relaxed) == vk;
            let foreign = ours && down && !HELD.load(Relaxed) && other_held(vk);
            if ours && down {
                PASSED.store(foreign, Relaxed);
            }
            let passed = foreign || (ours && !down && PASSED.swap(false, Relaxed));
            if ours && !passed {
                if down {
                    // a button does not repeat: one already down means its release was lost
                    if HELD.swap(true, Relaxed) {
                        post(0, click.time);
                    }
                    post(if unsafe { GetAsyncKeyState(0x10) } < 0 { 3 } else { 1 }, click.time);
                } else if HELD.swap(false, Relaxed) {
                    post(0, click.time);
                }
                return 1;
            }
        }
        // Ctrl + click, Ctrl + wheel
        if (button || message == WM_MOUSEWHEEL) && HELD.load(Relaxed) && in_shortcuts(TALK.load(Relaxed)) {
            post(5, click.time);
        }
    }
    if button {
        let mut owner = 0u32;
        unsafe { GetWindowThreadProcessId(WindowFromPoint(click.pt), &mut owner) };
        if owner != std::process::id() && click.dwExtraInfo != crate::field::OWN_CLICK {
            TOUCHED.store(true, Relaxed);
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, wp, lp) }
}

/// The key to talk with (a virtual key code); 0 for none.
static TALK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0xA3);
/// When the talk key last went down, to tell a repeat from a new press.
static LAST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// The settings window while it waits for a new talk key; 0 otherwise.
static CAPTURE: AtomicIsize = AtomicIsize::new(0);
/// A key taken for that: its release is kept too.
static TAKEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Tap or hold; hold only; each press starts or finishes; hold or tap twice.
pub const TALK_MODES: [&str; 4] = ["tap-hold", "hold", "tap", "double"];

/// Keys that can be the talk key, none of which types text.
const TALK_KEYS: [(u32, &str); 32] = [
    (0xA3, "Right Ctrl"), (0xA5, "Right Alt"), (0x14, "Caps Lock"), (0x05, "Mouse Back"), (0x06, "Mouse Forward"),
    (0x2D, "Insert"), (0x91, "Scroll Lock"), (0x5D, "Menu key"),
    (0x70, "F1"), (0x71, "F2"), (0x72, "F3"), (0x73, "F4"), (0x74, "F5"), (0x75, "F6"), (0x76, "F7"), (0x77, "F8"),
    (0x78, "F9"), (0x79, "F10"), (0x7A, "F11"), (0x7B, "F12"), (0x7C, "F13"), (0x7D, "F14"), (0x7E, "F15"), (0x7F, "F16"),
    (0x80, "F17"), (0x81, "F18"), (0x82, "F19"), (0x83, "F20"), (0x84, "F21"), (0x85, "F22"), (0x86, "F23"), (0x87, "F24"),
];

/// The key a saved shortcut stands for, as `vk | modifiers << 16`; 0 for none. An unknown one is Right Ctrl.
pub fn talk_vk(name: &str) -> u32 {
    let chord = |name: &str| {
        let (mods, vk) = name.strip_prefix("chord:")?.split_once(':')?;
        let (mods, vk): (u32, u32) = (mods.parse().ok()?, vk.parse().ok()?);
        (mods > 0 && mods < 16 && vk > 0 && vk < 256 && shortcut_fits(mods, vk)).then_some(vk | mods << 16)
    };
    match name {
        "rctrl" => 0xA3,
        "ralt" => 0xA5,
        "caps" => 0x14,
        "off" => 0,
        other => other.strip_prefix("vk:").and_then(|n| n.parse().ok()).filter(|v| TALK_KEYS.iter().any(|k| k.0 == *v)).or_else(|| chord(other)).unwrap_or(0xA3),
    }
}

/// How a shortcut is written in the settings file; None for one that would take typing away.
pub fn talk_name(code: u32) -> Option<String> {
    let (vk, mods) = (code & 0xFFFF, code >> 16);
    if mods != 0 {
        return shortcut_fits(mods, vk).then(|| format!("chord:{mods}:{vk}"));
    }
    TALK_KEYS.iter().any(|k| k.0 == vk).then(|| match vk {
        0xA3 => "rctrl".into(),
        0xA5 => "ralt".into(),
        0x14 => "caps".into(),
        v => format!("vk:{v}"),
    })
}

/// What the chosen shortcut is called; None when there is none.
pub fn talk_label(name: &str) -> Option<String> {
    let code = talk_vk(name);
    if code >> 16 != 0 {
        return Some(chord_name(code >> 16, code & 0xFFFF));
    }
    TALK_KEYS.iter().find(|k| k.0 == code).map(|k| k.1.to_string())
}

/// Right Ctrl + ← is switched on.
static ARROW_AGAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// When the ← of that shortcut last came down (its repeats and release are kept); 0: not held.
static ARROW_TAKEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// A ← that went on to Windows is still down: its release has to follow it.
static ARROW_PLAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn arrow_again(on: bool) {
    ARROW_AGAIN.store(on, Relaxed);
}

#[cfg(test)]
thread_local!(static RIGHT_CTRL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// Right Ctrl held with no Shift, Alt, Win or Left Ctrl.
fn right_ctrl_alone() -> bool {
    #[cfg(test)]
    return RIGHT_CTRL.with(|c| c.get()) && modifiers() == 0;
    #[cfg(not(test))]
    {
        let down = |k: i32| unsafe { GetAsyncKeyState(k) } < 0;
        down(0xA3) && ![0x10, 0x12, 0xA2, 0x5B, 0x5C].into_iter().any(down)
    }
}

/// What to do to start talking, the way it is set up.
pub fn how_to(key: &str, mode: &str) -> String {
    match talk_label(key) {
        None => "Choose a shortcut to start dictating".into(),
        Some(key) => match mode {
            "tap-hold" => format!("Tap or hold {key} and speak"),
            "tap" => format!("Tap {key} and speak"),
            "double" => format!("Hold or double-tap {key} and speak"),
            _ => format!("Hold {key} and speak"),
        },
    }
}

pub fn set_talk_key(name: &str, allow_remapped: bool) {
    ALLOW_REMAPPED.store(allow_remapped, Relaxed);
    let key = talk_vk(name);
    if TALK.swap(key, Relaxed) != key {
        HELD.store(false, Relaxed);
        PASSED.store(false, Relaxed);
    }
    // as the talk key Caps Lock can no longer be switched off by hand, so it must not stay on
    if key == 0x14 && unsafe { GetKeyState(0x14) } & 1 != 0 {
        self::key(VK_CAPITAL, false);
        self::key(VK_CAPITAL, true);
    }
}

/// The next key or side button goes to `window`, and to no one else; null to stop waiting.
pub fn capture_talk_key(window: HWND) {
    CAPTURE.store(window as isize, Relaxed);
}

/// True: this key was taken for the settings. It keeps waiting until the window says stop.
fn captured(vk: u32, down: bool) -> bool {
    if !down {
        return TAKEN.compare_exchange(vk, 0, Relaxed, Relaxed).is_ok();
    }
    if TAKEN.load(Relaxed) == vk {
        return true; // its repeats
    }
    // modifiers wait for the key they belong to
    if matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
        return false;
    }
    let window = CAPTURE.load(Relaxed);
    if window == 0 || unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } as isize != window {
        return false;
    }
    TAKEN.store(vk, Relaxed);
    post(6, vk | if matches!(vk, 0x05 | 0x06) { 0 } else { modifiers() << 16 });
    true
}

/// A combination's main key never reaches Windows, so letting go of the others alone would open
/// a menu or Start, or switch the typing language: an unused key in between prevents that.
fn mask() {
    #[cfg(not(test))]
    std::thread::spawn(|| {
        key(0xE8, false);
        key(0xE8, true);
    });
}

/// Forgets a held key whose release will not arrive.
pub fn drop_hold() {
    HELD.store(false, Relaxed);
    PASSED.store(false, Relaxed);
}

/// True when `window` is another program's than `target`, which still exists: no words go there.
pub fn strayed(target: HWND, window: HWND) -> bool {
    let app = |w: HWND| {
        let mut pid = 0u32;
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(w, &mut pid) };
        pid
    };
    !target.is_null() && app(target) != 0 && app(window) != app(target)
}

/// Whether Windows has the key down. The tests press keys that no keyboard has.
fn windows_has_down(vk: u16) -> bool {
    cfg!(test) || unsafe { GetAsyncKeyState(vk as i32) } < 0
}

/// The talk key went down as part of another program's shortcut: it and its release pass by.
static PASSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(test)]
thread_local!(static OTHER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// Alt, Win or Ctrl already held as the talk key goes down (Alt + Ctrl, Alt + F4): not talking.
/// Shift stays out of it, as Shift + the talk key starts hands-free.
fn other_held(talk: u32) -> bool {
    #[cfg(test)]
    return talk != 0 && OTHER.with(|o| o.get());
    // (AltGr keyboards send a Left Ctrl of their own with Right Alt)
    #[cfg(not(test))]
    [0x5B, 0x5C, 0xA2, 0xA3, 0xA4, 0xA5]
        .iter()
        .any(|&vk| vk != talk && !(talk == 0xA5 && vk == 0xA2) && unsafe { GetAsyncKeyState(vk as i32) } < 0)
}

#[cfg(test)]
thread_local!(static MODS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });

/// Alt 1, Ctrl 2, Shift 4, Win 8, as RegisterHotKey counts them.
fn modifiers() -> u32 {
    #[cfg(test)]
    return MODS.with(|m| m.get());
    #[cfg(not(test))]
    {
        let down = |k: i32| unsafe { GetAsyncKeyState(k) } < 0;
        u32::from(down(0x12)) | u32::from(down(0x11)) << 1 | u32::from(down(0x10)) << 2 | u32::from(down(0x5B) || down(0x5C)) << 3
    }
}

/// Whether a key with these modifiers can be a global shortcut.
pub fn shortcut_fits(mods: u32, vk: u32) -> bool {
    mods & (1 | 2 | 8) != 0 || (0x70..=0x87).contains(&vk) // Shift alone types capitals
}

/// Ctrl, Alt and Caps Lock held with something else is a shortcut, not talking.
fn in_shortcuts(vk: u32) -> bool {
    matches!(vk, 0xA3 | 0xA5 | 0x14)
}

/// The window test reads which recording was asked for instead of hearing it.
#[cfg(feature = "uitest")]
pub fn play(file: &std::path::Path) {
    note("played.txt", &format!("{}\n", file.display()));
}

/// A soft two-note tick: rising when listening starts, falling when it ends.
pub fn tick(start: bool) {
    crate::player::pause();
    #[cfg(feature = "uitest")]
    if true {
        return note("ticks.txt", if start { "start " } else { "end " });
    }
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    static SOUNDS: std::sync::OnceLock<[Vec<u8>; 2]> = std::sync::OnceLock::new();
    let sounds = SOUNDS.get_or_init(|| [chime(587.0, 880.0), chime(880.0, 587.0)]);
    let wav = &sounds[usize::from(!start)];
    unsafe { PlaySoundW(wav.as_ptr().cast(), std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
}

fn chime(first: f32, second: f32) -> Vec<u8> {
    const RATE: u32 = 22_050;
    let half = RATE as usize * 45 / 1000;
    let data: Vec<u8> = (0..half * 2)
        .flat_map(|i| {
            let note = if i < half { first } else { second };
            let soft = ((i % half) as f32 / half as f32 * std::f32::consts::PI).sin().powi(2);
            let x = (i as f32 / RATE as f32 * note * std::f32::consts::TAU).sin() * soft * 0.16;
            ((x * i16::MAX as f32) as i16).to_le_bytes()
        })
        .collect();
    let mut wav = Vec::with_capacity(44 + data.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    // 16 bytes: PCM mono, the rate, bytes a second, 2-byte blocks of 16 bits
    for v in [16u32, 0x0001_0001, RATE, RATE * 2, 0x0010_0002] {
        wav.extend_from_slice(&v.to_le_bytes());
    }
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
    wav.extend_from_slice(&data);
    wav
}

/// Presses and releases of the talk key are posted to `hwnd` as message `id`.
pub fn hook_right_ctrl(hwnd: HWND, id: i32) {
    
    ID.store(id, Relaxed);
    if TARGET.swap(hwnd as isize, Relaxed) == 0 {
        watch_input();
        // told when the screen locks: a held key is let go where no hook hears it
        unsafe { windows_sys::Win32::System::RemoteDesktop::WTSRegisterSessionNotification(hwnd, 0) };
    }
}

unsafe extern "system" fn right_ctrl(code: i32, wp: usize, lp: isize) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    if code >= 0 {
        let key = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
        let down = wp as u32 == WM_KEYDOWN || wp as u32 == WM_SYSKEYDOWN;
        if key.flags & LLKHF_LOWER_IL_INJECTED != 0 || key.dwExtraInfo == OWN_KEY {
            return unsafe { CallNextHookEx(null_mut(), code, wp, lp) };
        }
        let injected = key.flags & LLKHF_INJECTED != 0;
        if !injected && captured(key.vkCode, down) {
            return 1;
        }
        let send = |what: usize| post(what, key.time);
        let talk = TALK.load(Relaxed);
        let (main, need) = (talk & 0xFFFF, talk >> 16);
        // Mouse software may send the chosen combination, never a single talk key.
        if need != 0 && key.vkCode == main {
            let enabled = !injected || (ALLOW_REMAPPED.load(Relaxed) && CAPTURE.load(Relaxed) == 0);
            let same = REMAPPED_HELD.load(Relaxed) == injected;
            // Even after switching remapping off, finish the press we already took.
            if !down && same && HELD.swap(false, Relaxed) {
                send(0);
                return 1;
            }
            // After a long silence a down is no repeat: the release never arrived.
            if down {
                let stale = key.time.wrapping_sub(LAST.load(Relaxed)) > 2500;
                if stale && enabled && (same || modifiers() == need) && HELD.swap(false, Relaxed) {
                    send(0);
                }
                let take = if HELD.load(Relaxed) { same } else { enabled && modifiers() == need };
                if take {
                    LAST.store(key.time, Relaxed);
                    if !HELD.swap(true, Relaxed) {
                        REMAPPED_HELD.store(injected, Relaxed);
                        send(1);
                        mask();
                    }
                    return 1;
                }
            }
        }
        if !injected {
            // Right Ctrl + ←: the last words again. The arrow, its repeats and its release are kept
            if key.vkCode == AGAIN_ARROW {
                if down {
                    let before = ARROW_TAKEN.load(Relaxed);
                    let repeat = before != 0 && key.time.wrapping_sub(before) <= 2500;
                    if repeat || (!ARROW_PLAIN.load(Relaxed) && ARROW_AGAIN.load(Relaxed) && right_ctrl_alone()) {
                        ARROW_TAKEN.store(key.time.max(1), Relaxed);
                        if !repeat {
                            // what Right Ctrl began to record was this shortcut: drop it first
                            if talk == 0xA3 && HELD.load(Relaxed) {
                                send(2);
                            }
                            send(7);
                        }
                        return 1;
                    }
                    ARROW_TAKEN.store(0, Relaxed);
                    ARROW_PLAIN.store(true, Relaxed);
                } else {
                    ARROW_PLAIN.store(false, Relaxed);
                    if ARROW_TAKEN.swap(0, Relaxed) != 0 {
                        return 1;
                    }
                }
            }
            // a real key (not a modifier) ends the run of pastes
            let modifier = matches!(key.vkCode, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5);
            if down && !modifier && key.vkCode != talk {
                TOUCHED.store(true, Relaxed);
            }
            if talk != 0 && key.vkCode == talk {
                // the repeats and the release of a key that was let by
                if PASSED.load(Relaxed) && (!down || windows_has_down(talk as u16)) {
                    if !down {
                        PASSED.store(false, Relaxed);
                    }
                    return unsafe { CallNextHookEx(null_mut(), code, wp, lp) };
                }
                PASSED.store(false, Relaxed);
                if down && !HELD.load(Relaxed) && other_held(talk) {
                    PASSED.store(true, Relaxed);
                    return unsafe { CallNextHookEx(null_mut(), code, wp, lp) };
                }
                if down {
                    // a held key repeats, and Windows already has it down; one that is still up in its
                    // eyes is a new press, so a release that never arrived is made good first
                    let was = HELD.swap(true, Relaxed);
                    // (a key kept from Windows shows no state there, but after a long silence a
                    // down of it is no repeat)
                    let gap = key.time.wrapping_sub(LAST.swap(key.time, Relaxed));
                    let lost = was && if talk == 0xA3 { !windows_has_down(0xA3) } else { gap > 2500 };
                    if lost {
                        send(0);
                    }
                    if !was || lost {
                        let shift = unsafe { GetAsyncKeyState(0x10) } < 0;
                        send(if shift { 3 } else { 1 });
                    }
                } else if HELD.swap(false, Relaxed) {
                    send(0);
                }
                // only Right Ctrl goes on to other programs: Alt would open a menu, Caps Lock
                // change case, and an F key or Insert do its own job there
                if talk != 0xA3 {
                    return 1;
                }
            } else if HELD.load(Relaxed) && !(talk == 0xA5 && key.vkCode == 0xA2) {
                // (AltGr keyboards send a Left Ctrl of their own with Right Alt: not a key of the user's)
                match key.vkCode {
                    // Print Screen keeps the panel up (hands-free) so it can be in the picture;
                    // some keyboards only report its release
                    0x2C => send(4),
                    // Shift: hands-free, also the middle of Win+Shift+S
                    0xA0 | 0xA1 if down && need & 4 == 0 => send(4),
                    // Win by itself is not a Ctrl shortcut
                    0x5B | 0x5C => {}
                    // Win + Shift + S takes a picture of the panel
                    _ if down && in_shortcuts(talk) && unsafe { GetAsyncKeyState(0x5B) >= 0 && GetAsyncKeyState(0x5C) >= 0 } => send(2),
                    _ => {}
                }
            }
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, wp, lp) }
}

/// Private memory of this process, in MB.
pub fn private_mb() -> usize {
    use windows_sys::Win32::System::ProcessStatus::*;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32);
        c.PrivateUsage >> 20
    }
}

/// Hands pages that are no longer in use back to Windows.
pub fn trim_memory() {
    use windows_sys::Win32::System::ProcessStatus::EmptyWorkingSet;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe { EmptyWorkingSet(GetCurrentProcess()) };
}

/// The languages of the keyboards on this PC, in their order.
pub fn keyboard_languages() -> Vec<&'static str> {
    // Windows primary language ids
    const IDS: [(usize, &str); 68] = [
        (0x36, "af"), (0x5e, "am"), (0x01, "ar"), (0x4d, "as"), (0x2c, "az"), (0x6d, "ba"), (0x23, "be"), (0x02, "bg"), (0x45, "bn"), (0x1a, "hr"),
        (0x05, "cs"), (0x06, "da"), (0x07, "de"), (0x08, "el"), (0x09, "en"), (0x0a, "es"), (0x25, "et"), (0x29, "fa"), (0x0b, "fi"), (0x0c, "fr"),
        (0x47, "gu"), (0x0d, "he"), (0x39, "hi"), (0x0e, "hu"), (0x2b, "hy"), (0x21, "id"), (0x0f, "is"), (0x10, "it"), (0x11, "ja"), (0x37, "ka"),
        (0x3f, "kk"), (0x53, "km"), (0x4b, "kn"), (0x12, "ko"), (0x92, "ku"), (0x40, "ky"), (0x54, "lo"), (0x27, "lt"), (0x26, "lv"), (0x2f, "mk"),
        (0x4c, "ml"), (0x50, "mn"), (0x4e, "mr"), (0x3e, "ms"), (0x55, "my"), (0x14, "no"), (0x13, "nl"), (0x48, "or"), (0x46, "pa"), (0x15, "pl"),
        (0x16, "pt"), (0x18, "ro"), (0x19, "ru"), (0x5b, "si"), (0x1b, "sk"), (0x24, "sl"), (0x1c, "sq"), (0x1d, "sv"), (0x49, "ta"), (0x4a, "te"),
        (0x28, "tg"), (0x1e, "th"), (0x42, "tk"), (0x1f, "tr"), (0x44, "tt"), (0x22, "uk"), (0x20, "ur"), (0x04, "zh"),
    ];
    let mut layouts = [null_mut(); 32];
    let n = unsafe { GetKeyboardLayoutList(32, layouts.as_mut_ptr()) }.max(0) as usize;
    let mut out = Vec::new();
    for &h in &layouts[..n] {
        if let Some(&(_, code)) = IDS.iter().find(|x| x.0 == h as usize & 0x3ff) {
            if !out.contains(&code) {
                out.push(code);
            }
        }
    }
    out
}

/// Every language of the installed packs: the ones you have a keyboard for first.
pub fn installed() -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(dictagram::models_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some(e.file_name().to_str()?.strip_suffix(".tzf")?.to_string()))
        .flat_map(|n| n.split('-').map(String::from).collect::<Vec<_>>())
        .collect();
    all.sort();
    all.dedup();
    let keys = keyboard_languages();
    // the English layout is usually only the default one, so your other keyboards lead
    all.sort_by_key(|c| if c == "en" { 50 } else { keys.iter().position(|k| *k == c.as_str()).unwrap_or(99) });
    all
}

/// Installed languages, without the Russian and Ukrainian that ride along in the English pack
/// unless this PC has a keyboard for them.
impl Config {
    pub fn parked(&self, code: &str) -> bool {
        self.archived.split(',').any(|c| c == code)
    }

    /// Installed languages that may be picked without being asked for.
    pub fn active(&self) -> Vec<String> {
        let all = languages();
        let on: Vec<String> = all.iter().filter(|c| !self.parked(c)).cloned().collect();
        if on.is_empty() { all } else { on }
    }

    /// Languages whose spoken commands are heard: the one picked, else the active ones, and always
    /// English. The one you have a keyboard for comes last, so it wins a phrase two languages share.
    pub fn command_langs(&self) -> Vec<String> {
        let mut list = if self.lang.is_empty() { self.active() } else { vec![self.lang.clone()] };
        list.retain(|l| l != "en");
        list.push("en".into());
        list.reverse();
        list
    }

    /// The active ones, and the one chosen by hand even if it is archived.
    pub fn usable(&self) -> Vec<String> {
        let mut list = self.active();
        if !self.lang.is_empty() && !list.contains(&self.lang) {
            list.push(self.lang.clone());
        }
        list
    }
}

pub fn languages() -> Vec<String> {
    let keys = keyboard_languages();
    installed().into_iter().filter(|c| !matches!(c.as_str(), "ru" | "uk") || keys.contains(&c.as_str())).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn private_settings_require_opt_in() {
        for c in [super::Config::new(), super::Config::read("agent_server=true\nauto_update=true\n")] {
            assert!(!c.agent_server && !c.autostart && !c.history);
            assert_eq!(c.keep_audio, 0);
        }
        assert!(super::Config::read("agent_integration=true").agent_server);
    }

    #[test]
    fn typing_without_the_clipboard_is_opt_in() {
        assert_eq!(Config::read("").paste_way, "ctrl-v");
        assert_eq!(Config::read("paste_way=type").paste_way, "type");
        assert_eq!(Config::read("paste_way=type-only\nkeep_clipboard=true").paste_way, TYPE_ONLY);
    }

    #[test]
    fn spoken_commands_are_on_until_switched_off() {
        let old = super::Config::read("voice_commands=false\n");
        assert!(old.voice_commands && old.live_commands);
        let chosen = super::Config::read("voice_commands=false\nlive_commands=false\nvoice_set=1\n");
        assert!(!chosen.voice_commands && !chosen.live_commands);
    }

    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    /// Feeds one key to the hook: what it told the app, and whether the key was kept from other programs.
    fn press(vk: u32, down: bool) -> (Vec<usize>, bool) {
        press_at(vk, down, 0)
    }

    fn press_at(vk: u32, down: bool, time: u32) -> (Vec<usize>, bool) {
        key_event(vk, down, time, 0, 0)
    }

    fn key_event(vk: u32, down: bool, time: u32, flags: u32, extra: usize) -> (Vec<usize>, bool) {
        let key = KBDLLHOOKSTRUCT { vkCode: vk, scanCode: 0, flags, time, dwExtraInfo: extra };
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE) };
        let what = match (down, flags & LLKHF_ALTDOWN != 0) {
            (true, true) => WM_SYSKEYDOWN,
            (false, true) => WM_SYSKEYUP,
            (true, false) => WM_KEYDOWN,
            (false, false) => WM_KEYUP,
        };
        let kept = unsafe { right_ctrl(0, what as usize, (&raw const key) as isize) } == 1;
        let mut sent = Vec::new();
        while unsafe { PeekMessageW(&mut msg, null_mut(), WM_APP, WM_APP, PM_REMOVE) } != 0 {
            sent.push(msg.wParam);
        }
        (sent, kept)
    }

    /// The hook's state is shared: one test at a time.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn remapped_combinations_require_opt_in_and_match_the_press() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        ID.store(WM_APP as i32, Relaxed);
        TARGET.store(0, Relaxed);
        let cfg = Config::read("talk_key=chord:1:32\n");
        assert!(!cfg.allow_remapped);
        set_talk_key(&cfg.talk_key, cfg.allow_remapped);
        let flags = LLKHF_INJECTED | LLKHF_ALTDOWN;
        let space = |down| key_event(0x20, down, 100, flags, 0);
        MODS.with(|m| m.set(1));
        assert_eq!(space(true), (vec![], false));
        let enabled = Config::read("allow_remapped=true\n").allow_remapped;
        set_talk_key(&cfg.talk_key, enabled);
        assert_eq!(key_event(0x20, true, 100, flags | LLKHF_LOWER_IL_INJECTED, 0), (vec![], false));
        assert_eq!(key_event(0x20, true, 100, flags, OWN_KEY), (vec![], false));
        assert_eq!(key_event(0x41, true, 100, flags, 0), (vec![], false));
        MODS.with(|m| m.set(3));
        assert_eq!(space(true), (vec![], false));
        MODS.with(|m| m.set(1));
        assert_eq!(space(true), (vec![1], true));
        assert_eq!(space(true), (vec![], true));
        assert_eq!(press(0x20, false), (vec![], false));
        MODS.with(|m| m.set(0)); // Alt can be released before Space
        set_talk_key(&cfg.talk_key, false);
        assert_eq!(space(false), (vec![0], true));
        assert_eq!(space(false), (vec![], false));
        MODS.with(|m| m.set(1));
        assert_eq!(space(true), (vec![], false));
        set_talk_key(&cfg.talk_key, true);
        assert_eq!(press(0x20, true), (vec![1], true));
        assert_eq!(space(false), (vec![], false));
        assert_eq!(press(0x20, false), (vec![0], true));
        MODS.with(|m| m.set(0));
        set_talk_key("rctrl", true);
        assert_eq!(key_event(0xA3, true, 100, LLKHF_INJECTED, 0), (vec![], false));
        set_talk_key("rctrl", false);
    }

    #[test]
    fn a_combination_talks_like_any_key() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        ID.store(WM_APP as i32, Relaxed);
        TARGET.store(0, Relaxed);
        TALK.store(talk_vk("chord:6:32"), Relaxed);
        HELD.store(false, Relaxed);
        let window = 7 as HWND;
        pasted(window);
        MODS.with(|m| m.set(6));
        assert_eq!(press_at(0x20, true, 10_000), (vec![1], true));
        assert_eq!(press_at(0x20, true, 10_030), (vec![], true)); // repeating
        assert_eq!(press(0xA0, true), (vec![], false)); // Shift is part of it: not hands-free
        MODS.with(|m| m.set(0)); // the modifiers let go first
        assert_eq!(press_at(0x20, false, 10_200), (vec![0], true));
        assert!(follows_on(window), "our own shortcut counted as typing");
        assert_eq!(press(0x20, true), (vec![], false)); // a plain space is typing
        assert_eq!(press(0x20, false), (vec![], false));
        assert!(!follows_on(window));
        MODS.with(|m| m.set(6)); // a release that never arrived
        press_at(0x20, true, 20_000);
        assert_eq!(press_at(0x20, true, 30_000).0, vec![0, 1]);
        press_at(0x20, false, 30_100);
        MODS.with(|m| m.set(0));
    }

    #[test]
    fn right_ctrl_and_left_arrow_paste_again() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        ID.store(WM_APP as i32, Relaxed);
        TARGET.store(0, Relaxed);
        TALK.store(0xA3, Relaxed);
        HELD.store(false, Relaxed);
        arrow_again(true);
        let ctrl = |down: bool| RIGHT_CTRL.with(|c| c.set(down));
        // on its own the arrow stays the program's
        assert_eq!(press(0x25, true), (vec![], false));
        assert_eq!(press(0x25, false), (vec![], false));
        // the recording Right Ctrl began is dropped, then the words are pasted
        ctrl(true);
        assert_eq!(press(0xA3, true), (vec![1], false));
        assert_eq!(press_at(0x25, true, 10_000), (vec![2, 7], true));
        assert_eq!(press_at(0x25, true, 10_030), (vec![], true));
        assert_eq!(press_at(0x25, false, 10_100), (vec![], true));
        assert_eq!(press(0xA3, false), (vec![0], false));
        // an arrow already held when Right Ctrl comes down: its release must reach Windows
        ctrl(false);
        press(0x25, true);
        ctrl(true);
        assert!(!press(0x25, true).1);
        assert!(!press(0x25, false).1);
        // with Shift it selects words, as everywhere
        MODS.with(|m| m.set(4));
        assert!(!press(0x25, true).1);
        press(0x25, false);
        MODS.with(|m| m.set(0));
        arrow_again(false);
        assert!(!press(0x25, true).1);
        press(0x25, false);
        ctrl(false);
    }

    #[test]
    fn combination_names() {
        assert_eq!(talk_name(0x20 | 6 << 16).as_deref(), Some("chord:6:32"));
        assert_eq!(talk_label("chord:3:68").as_deref(), Some("Ctrl + Alt + D"));
        assert_eq!(talk_name(0x41 | 4 << 16), None); // Shift + A types
        assert_eq!(talk_vk("chord:0:65"), 0xA3);
    }

    #[test]
    fn the_old_second_shortcut_moves_over() {
        let c = Config::read("talk_key=off\nmods=6\nvk=32\ncombo=true\n");
        assert_eq!((c.talk_key.as_str(), c.talk_mode.as_str()), ("chord:6:32", "tap"));
        assert_eq!(Config::read("talk_key=rctrl\nmods=3\nvk=68\ncombo=true\n").talk_key, "rctrl");
    }

    #[test]
    fn words_stay_in_their_program() {
        let (desktop, shell) = unsafe { (GetDesktopWindow(), GetShellWindow()) };
        assert!(strayed(shell, desktop));
        assert!(!strayed(shell, shell));
        assert!(!strayed(null_mut(), desktop)); // started from the tray: wherever the focus is
    }

    #[test]
    fn shift_alone_is_no_shortcut() {
        assert!(!shortcut_fits(4, 0x41), "Shift + A would take capital A away");
        assert!(shortcut_fits(3, 0x44) && shortcut_fits(0, 0x77) && shortcut_fits(4, 0x77));
    }

    #[test]
    fn double_tap_also_holds() {
        assert_eq!(how_to("rctrl", "double"), "Hold or double-tap Right Ctrl and speak");
    }

    #[test]
    fn talk_key_names() {
        assert_eq!(talk_label("rctrl").as_deref(), Some("Right Ctrl"));
        assert_eq!(talk_label("off"), None);
        assert_eq!(talk_name(0x77).as_deref(), Some("vk:119"));
        assert_eq!(talk_label("vk:119").as_deref(), Some("F8"));
        assert_eq!(talk_vk("vk:65"), 0xA3); // a letter can never be it
        assert_eq!(talk_name(0x41), None);
        assert_eq!(how_to("rctrl", "tap-hold"), "Tap or hold Right Ctrl and speak");
        assert_eq!(how_to("off", "tap"), "Choose a shortcut to start dictating");
    }

    fn talk_key_in_another_shortcut() {
        ID.store(WM_APP as i32, Relaxed);
        TARGET.store(0, Relaxed);
        for vk in [0xA3, 0x77] {
            TALK.store(vk, Relaxed);
            HELD.store(false, Relaxed);
            OTHER.with(|o| o.set(true));
            assert_eq!(press(vk, true), (vec![], false));
            OTHER.with(|o| o.set(false)); // Alt let go first, the key still down
            assert_eq!(press(vk, true), (vec![], false));
            assert_eq!(press(vk, false), (vec![], false));
            assert_eq!(press(vk, true).0, vec![1]); // on its own it talks again
            assert_eq!(press(vk, false).0, vec![0]);
        }
    }

    #[test]
    fn talk_key_choices() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        talk_key_in_another_shortcut();
        // no window: what the hook posts lands in this thread's own queue
        ID.store(WM_APP as i32, Relaxed);
        TARGET.store(0, Relaxed);
        for (vk, swallowed) in [(0xA3, false), (0xA5, true), (0x14, true), (0x77, true), (0x2D, true)] {
            TALK.store(vk, Relaxed);
            assert_eq!(press(vk, true), (vec![1], swallowed));
            assert_eq!(press(vk, true), (vec![], swallowed)); // the key repeating
            assert_eq!(press(vk, false), (vec![0], swallowed));
        }
        // AltGr keyboards add a Left Ctrl to Right Alt: it must not cancel the dictation
        TALK.store(0xA5, Relaxed);
        press(0xA5, true);
        assert_eq!(press(0xA2, true), (vec![], false));
        assert_eq!(press(0x41, true), (vec![2], false)); // a real key still does
        press(0xA5, false);
        // Shift while holding: hands-free
        TALK.store(0xA3, Relaxed);
        press(0xA3, true);
        assert_eq!(press(0xA0, true), (vec![4], false));
        press(0xA3, false);
        // taking a picture of the panel must not cancel it: Print Screen, and Win+Shift+S
        press(0xA3, true);
        assert_eq!(press(0x2C, true), (vec![4], false));
        assert_eq!(press(0x2C, false), (vec![4], false));
        assert_eq!(press(0x5B, true), (vec![], false));
        assert_eq!(press(0x5B, false), (vec![], false));
        press(0xA3, false);
        // an F key is part of no shortcut: typing while it is held changes nothing
        TALK.store(0x77, Relaxed);
        press(0x77, true);
        assert_eq!(press(0x41, true), (vec![], false));
        press(0x77, false);
        // a repeat is not a new press; after a release that never arrived, the next one still works
        assert_eq!(press_at(0x77, true, 10_000), (vec![1], true));
        assert_eq!(press_at(0x77, true, 10_030), (vec![], true));
        assert_eq!(press_at(0x77, true, 40_000), (vec![0, 1], true));
        press_at(0x77, false, 40_100);
        // switched off: the key is nobody's business
        TALK.store(0, Relaxed);
        assert_eq!(press(0xA3, true), (vec![], false));
    }
}
