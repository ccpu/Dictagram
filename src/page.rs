//! The settings window: what it shows and what a click, a key or a dropped file does in it.
use crate::edit;
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use dictagram::asr::{language_name, native_name};
use dictagram::models_dir;

use crate::canvas::{self, inside};
use crate::settings::{self, Item, Lang, State, Tab};
use crate::sys::{self, wide};
use crate::{After, App, Menu, after, download, downloads, history, jobs, point, with};

/// The window, hidden until asked for; also whether it got a glass backdrop, and its scale.
pub(crate) fn create(class: &[u16], instance: HINSTANCE) -> (HWND, bool, f32) {
    unsafe {
        let dpi = GetDpiForSystem();
        let s = dpi as f32 / 96.0;
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | // resizable, but never maximized: the page is one narrow column
        WS_MINIMIZEBOX | WS_THICKFRAME;
        let tall = (GetSystemMetrics(SM_CYSCREEN) - (120.0 * s) as i32).min((560.0 * s) as i32);
        let mut r = RECT { left: 0, top: 0, right: (590.0 * s) as i32, bottom: tall };
        AdjustWindowRectExForDpi(&mut r, style, 0, 0, dpi);
        let page = CreateWindowExW(WS_EX_LAYERED, class.as_ptr(), wide("Dictagram Settings").as_ptr(), style, CW_USEDEFAULT, CW_USEDEFAULT, r.right - r.left, r.bottom - r.top, null_mut(), null_mut(), instance, null());
        let dark = 1i32;
        DwmSetWindowAttribute(page, 20 as _, (&dark as *const i32).cast(), 4);
        for (attribute, colour) in [(35, 0x0012_1212u32), (36, 0x0012_1212), (34, 0x0026_2626)] {
            DwmSetWindowAttribute(page, attribute as _, (&colour as *const u32).cast(), 4);
        }
        let glass = false;
        SetWindowPos(page, null_mut(), 0, 0, 0, 0, 0x0037);
        DragAcceptFiles(page, 1);
        (page, glass, s)
    }
}

pub(crate) type Listing = (Vec<Lang>, Vec<settings::Pack>, String);

impl App {
    /// Every language the recogniser has, as the Languages page lists them.
    /// The language whose commands are listed, and whether nobody chose it: the one you picked for
    /// the list, else the first of your own that is heard, else your keyboard's, else English.
    fn said_in(&self) -> (&'static str, bool) {
        use dictagram::lexicon::code;
        if let Some(c) = code(&self.cfg.say_lang) {
            return (c, false);
        }
        let heard = self.cfg.command_langs().iter().rev().filter(|c| *c != "en").find_map(|c| code(c));
        let keys = || sys::keyboard_languages().into_iter().filter(|k| *k != "en").find_map(code);
        (heard.or_else(keys).unwrap_or("en"), true)
    }

    fn languages(&self) -> Vec<Lang> {
        let dir = models_dir();
        let keys = sys::keyboard_languages();
        // one look at the disk for each pack, not one for each language against every pack
        let here: Vec<&str> = download::PACKS.iter().filter(|p| dir.join(p.0).exists()).map(|p| p.0.trim_end_matches(".tzf")).collect();
        let mut list = Vec::new();
        for (pack, &(file, size, _)) in download::PACKS.iter().enumerate() {
            let codes: Vec<&'static str> = file.trim_end_matches(".tzf").split('-').collect();
            for &code in &codes {
                // two languages come in two packs: list each once, from its own pack
                if (code == "en" && !file.starts_with("en-ru")) || (code == "bn" && file != "bn.tzf") || (code == "fa" && file != "fa.tzf") {
                    continue;
                }
                let others: Vec<&str> = codes.iter().filter(|c| **c != code).map(|c| language_name(c)).collect();
                list.push(Lang {
                    code,
                    pack,
                    name: language_name(code),
                    native: native_name(code),
                    mb: (size + 500_000) / 1_000_000,
                    with: match others.len() {
                        0 => String::new(),
                        1 | 2 => others.join(" and "),
                        n => format!("{n} others"),
                    },
                    state: if here.iter().any(|p| p.split('-').any(|c| c == code)) { State::Installed } else { self.state_of(&dir, file) },
                    suggested: code == "en" || keys.contains(&code),
                    selected: self.cfg.lang == code,
                    archived: self.cfg.parked(code),
                });
            }
        }
        let rank = |l: &Lang| if l.code == "en" { 50 } else { keys.iter().position(|k| *k == l.code).unwrap_or(99) };
        list.sort_by_key(|l| (rank(l), l.name));
        list
    }

    fn state_of(&self, dir: &std::path::Path, file: &str) -> State {
        if let Some(t) = self.board.lock().unwrap().get(file) {
            return match &t.phase {
                downloads::Phase::Failed(e) => State::Failed(e.clone()),
                phase => State::Loading {
                    done: t.done,
                    total: t.total,
                    speed: t.speed,
                    core: t.core,
                    waiting: match phase {
                        downloads::Phase::Waiting(s) => Some(*s),
                        _ => None,
                    },
                    queued: *phase == downloads::Phase::Queued,
                },
            };
        }
        if dir.join(file).exists() {
            return State::Installed;
        }
        match download::partial(dir, file) {
            0 => State::Missing,
            n => State::Partial(n),
        }
    }

    /// Every model file, for the Models page.
    fn packs(&self) -> Vec<settings::Pack> {
        let dir = models_dir();
        download::PACKS.iter().enumerate().map(|(pack, &(file, bytes, _))| {
            let names: Vec<&str> = file.trim_end_matches(".tzf").split('-').map(language_name).collect();
            let title = match names.len() {
                1..=4 => names.join(" + "),
                n => format!("{} + {} more", names[..3].join(", "), n - 3),
            };
            settings::Pack { pack, file, title, bytes, state: self.state_of(&dir, file) }
        }).collect()
    }

    fn space(&self) -> String {
        let dir = models_dir();
        let used: u64 = std::fs::read_dir(&dir).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum();
        let free = download::free_space(&dir).unwrap_or(0);
        format!("Models use {} MB  \u{b7}  {:.1} GB free on this drive", used / 1_000_000, free as f64 / 1e9)
    }

    /// The Languages page's lists. Reading them takes the disk, so the frames of an animation
    /// share one reading; `refresh` throws it away whenever something has changed.
    fn listing(&self) -> Listing {
        let mut kept = self.listed.borrow_mut();
        match kept.as_ref() {
            Some((read, listing)) if read.elapsed() < Duration::from_millis(400) => listing.clone(),
            _ => {
                let listing = (self.languages(), self.packs(), self.space());
                *kept = Some((Instant::now(), listing.clone()));
                listing
            }
        }
    }

    fn model(&self) -> settings::Model {
        let (languages, packs, space) = if matches!(self.tab, Tab::Languages | Tab::Models) || self.say_open || self.onboard.is_some() { self.listing() } else { Listing::default() };
        // one lock, released here: a second `lock()` inside the struct below would wait on the first forever
        let (job, queue) = {
            let s = self.shared.lock().unwrap();
            (s.job.clone(), s.queue.iter().map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect())
        };
        settings::Model {
            onboard: self.onboard.clone(),
            tab: self.tab,
            job,
            queue,
            staged: self.staged.iter().map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect(),
            subtitles: dictagram::subs::Style::from_name(&self.cfg.subtitles),
            file_langs: if self.tab != Tab::Files { Vec::new() } else {
                let have = sys::languages();
                let mut codes: Vec<&'static str> = download::PACKS.iter().flat_map(|p| p.0.trim_end_matches(".tzf").split('-')).filter(|c| have.iter().any(|h| h == c)).collect();
                codes.sort_unstable();
                codes.dedup();
                codes.into_iter().map(|c| (c, self.cfg.file_langs.split(',').any(|o| o == c))).collect()
            },
            formats: self.cfg.formats.clone(),
            talk: self.cfg.talk_key.clone(),
            talk_mode: self.cfg.talk_mode.clone(),
            allow_remapped: self.cfg.allow_remapped,
            capturing_talk: self.capturing_talk,
            panel: self.cfg.panel.clone(),
            sounds: self.cfg.sounds,
            no_period: self.cfg.no_period,
            voice_commands: self.cfg.voice_commands,
            live_commands: self.cfg.live_commands,
            say_open: self.say_open,
            say_picking: self.say_picking,
            say_in: self.said_in().0,
            say_auto: self.said_in().1,
            agent_server: self.cfg.agent_server,
            agents: self.agents.clone(),
            latin_digits: self.cfg.latin_digits,
            keep_ready: self.cfg.keep_ready,
            out_dir: self.cfg.out_dir.clone(),
            language: if self.cfg.lang.is_empty() { "Auto-Detect".into() } else { language_name(&self.cfg.lang).to_string() },
            language_note: if self.tab != Tab::Dictation || self.cfg.lang.is_empty() { "Auto-Detect picks it sentence by sentence".into() } else { format!("Only this is written  \u{b7}  model {}", crate::model_name(&self.cfg.lang)) },
            mixed: self.cfg.mixed,
            paragraphs: self.cfg.paragraphs,
            paste: self.cfg.paste,
            enter: self.cfg.enter,
            find_box: self.cfg.find_box,
            largest_box: self.cfg.largest_box,
            paste_note: self.cfg.paste_note,
            autostart: self.cfg.autostart && !sys::autostart_blocked(),
            languages,
            mic: if self.cfg.mic.is_empty() { "Windows default".into() } else { self.cfg.mic.clone() },
            silence: crate::silence_name(self.cfg.auto_stop),
            packs,
            folder: models_dir().display().to_string(),
            data_folder: dictagram::data_dir().display().to_string(),
            space,
            keep_history: self.cfg.history,
            mute: self.cfg.mute,
            keep_clipboard: self.cfg.keep_clipboard,
            paste_way: self.cfg.paste_way.clone(),
            cancel: if self.cfg.cancel_vk == 0 { String::new() } else { sys::chord_name(self.cfg.cancel_mods, self.cfg.cancel_vk) },
            capturing_cancel: self.capturing_cancel,
            again: sys::again_name(self.cfg.again_mods, self.cfg.again_vk),
            capturing_again: self.capturing_again,
            keep_audio: self.cfg.keep_audio,
            history: if self.tab == Tab::History { self.history.iter().rev().map(|e| (e.when.clone(), e.text.clone(), (!e.audio.is_empty()).then(|| history::seconds(&e.audio)), e.star, e.key())).collect() } else { Vec::new() },
            query: self.query.clone(),
            words: self.words.clone(),
            status: self.status.clone(),
            hover: self.page_hover,
            flip: self.flip.map(|(i, t)| (i, (t.elapsed().as_secs_f32() / 0.18).min(1.0))),
            // seconds since the tab opened: the cards rise and the header dots move by it, then rest
            entered: self.entered.elapsed().as_secs_f32().min(2.4),
        }
    }

    fn client(&self) -> (i32, i32) {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        unsafe { GetClientRect(self.page, &mut r) };
        (r.right, r.bottom)
    }

    /// Draws the settings window, but only while someone can see it.
    fn paint_page(&mut self) {
        if unsafe { IsIconic(self.page) != 0 || windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(self.page) == 0 } { return; }
        self.render_page();
    }

    pub(crate) fn render_page(&mut self) {
        let (w, h) = self.client();
        if w <= 0 || h <= 0 { return; }
        let model = self.model();
        let (pix, hits, full) = settings::draw(&mut self.painter, &model, w as u32, h as u32, self.s, self.scroll, self.glass);
        (self.page_hits, self.full) = (hits, full);
        #[cfg(feature = "uitest")]
        crate::sys::probe("page.txt", &self.page_hits.iter().map(|(a, i)| format!("{i:?}\t{}\t{}\n", a[0] + a[2] / 2.0, a[1] + a[3] / 2.0)).collect::<String>());
        let mut r: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetWindowRect(self.page, &mut r) };
        canvas::present(self.page, &pix, r.left, r.top, 255);
    }

    fn animate(&self) {
        unsafe { SetTimer(self.page, 6, 15, None) };
    }

    fn wheel(&mut self, delta: i16) {
        let typing = self.words_scrolling();
        self.end_edit(edit::KEEP);
        let limit = (self.full - self.client().1 as f32).max(0.0);
        self.scroll = (self.scroll - delta as f32 / 120.0 * 70.0 * self.s).clamp(0.0, limit);
        self.animate();
        self.refresh();
        self.words_scrolled(typing);
    }

    fn hover_at(&mut self, at: Option<(f32, f32)>) {
        let item = at.and_then(|(x, y)| self.page_hits.iter().rev().find(|h| inside(h.0, x, y)).map(|h| h.1));
        if item != self.page_hover {
            self.page_hover = item;
            self.animate();
            self.refresh();
        }
    }

    /// Typing on the Languages, History, or My words page searches the list.
    fn type_char(&mut self, code: u32) {
        if code == 27 || edit::file() == Some(sys::words_file()) {
            return; // Escape is handled as a key press; inline edits go to Win32 EDIT
        }
        let target = if self.tab == Tab::Dictation && self.words.open && self.onboard.is_none() {
            &mut self.words.query
        } else if (matches!(self.tab, Tab::Languages | Tab::History) || self.say_picking) && self.onboard.is_none() {
            &mut self.query
        } else {
            return;
        };
        match code {
            8 => {
                target.pop();
            }
            _ => match char::from_u32(code) {
                Some(c) if !c.is_control() && target.chars().count() < 24 => target.push(c),
                _ => return,
            },
        }
        self.scroll = 0.0;
        self.refresh();
    }

    /// Reads each agent's settings when the page is opened or changed, never while drawing.
    pub(crate) fn look_agents(&mut self) {
        self.agents.clear();
        if !self.cfg.agent_server {
            return;
        }
        use dictagram::agents::{AGENTS, Roots, state};
        let (roots, cli) = (Roots::here(), cli_path());
        self.agents = AGENTS.iter().enumerate().map(|(i, (id, _))| (i as u8, state(id, &roots, &cli))).collect();
    }

    /// One agent's button connects or removes it; "Connect all" only ever connects.
    fn set_agents(&mut self, which: Option<u8>) {
        if !self.cfg.agent_server {
            return;
        }
        use dictagram::agents::{AGENTS, Roots, State, connect, disconnect};
        // a test never touches the settings of the agents on this PC
        #[cfg(feature = "uitest")]
        if true {
            return sys::probe("agent.txt", &format!("{which:?}"));
        }
        let (roots, cli) = (Roots::here(), cli_path());
        if !cli.is_file() {
            self.status = "dictagram-cli.exe is missing. Install Dictagram again.".into();
            return;
        }
        let (mut done, mut failed, mut removed) = (Vec::new(), None, false);
        for (i, state) in self.agents.clone() {
            let picked = which.map_or(matches!(state, State::Ready | State::Moved), |w| w == i);
            if !picked {
                continue;
            }
            let (id, name) = AGENTS[i as usize];
            removed = which.is_some() && state == State::Connected;
            match if removed { disconnect(id, &roots) } else { connect(id, &roots, &cli) } {
                Ok(()) => done.push(name),
                Err(e) => failed = Some(format!("{name}: {e}")),
            }
        }
        self.status = failed.unwrap_or_else(|| match done.as_slice() {
            [name] if removed => format!("Removed from {name}."),
            [name] => format!("Connected. Restart {name} to load Dictagram."),
            _ => format!("Connected {} agents. Restart them to load Dictagram.", done.len()),
        });
        self.look_agents();
    }

    fn toggle(&mut self, item: Item) {
        match item {
            Item::Mixed => self.cfg.mixed = !self.cfg.mixed,
            Item::Paragraphs => self.cfg.paragraphs = !self.cfg.paragraphs,
            Item::Paste => self.cfg.paste = !self.cfg.paste,
            Item::Enter => self.cfg.enter = !self.cfg.enter,
            Item::FindBox => self.cfg.find_box = !self.cfg.find_box,
            Item::PasteNote => self.cfg.paste_note = !self.cfg.paste_note,
            Item::Mute => self.cfg.mute = !self.cfg.mute,
            Item::KeepClipboard => self.cfg.keep_clipboard = !self.cfg.keep_clipboard,
            Item::KeepHistory => self.cfg.history = !self.cfg.history,
            Item::Sounds => {
                self.cfg.sounds = !self.cfg.sounds;
                if self.cfg.sounds {
                    sys::tick(true); // let it be heard
                }
            }
            Item::NoPeriod => self.cfg.no_period = !self.cfg.no_period,
            Item::Digits => self.cfg.latin_digits = !self.cfg.latin_digits,
            Item::Commands => self.cfg.voice_commands = !self.cfg.voice_commands,
            Item::LiveCommands => self.cfg.live_commands = !self.cfg.live_commands,
            Item::AgentServer => {
                self.cfg.agent_server = !self.cfg.agent_server;
                self.scroll = 0.0;
                self.look_agents();
            }
            Item::Autostart => {
                self.cfg.autostart = !(self.cfg.autostart && !sys::autostart_blocked());
                sys::set_autostart(self.cfg.autostart);
            }
            _ => return,
        }
        self.flip = Some((item, Instant::now()));
        self.animate();
    }

    fn click_page(&mut self, x: f32, y: f32) -> Option<After> {
        // later entries lie on top of earlier ones
        let item = self.page_hits.iter().rev().find(|h| inside(h.0, x, y))?.1;
        self.status.clear();
        if matches!(item, Item::Tab(_) | Item::Forget(_) | Item::ClearHistory | Item::Again(_)) {
            crate::player::pause();
        }
        if let Item::Entry(i) | Item::Play(i) | Item::Seek(i) = item
            && let Some(e) = self.history.iter().rev().nth(i)
        {
            let (key, path) = (e.key(), history::recordings().join(&e.audio));
            match item {
                Item::Play(_) => crate::player::toggle(&key, &path),
                Item::Seek(_) => {
                    if let Some(h) = self.page_hits.iter().rev().find(|h| h.1 == item) {
                        crate::player::seek(&key, &path, (x - h.0[0]) / h.0[2]);
                    }
                }
                _ => crate::player::open(&key),
            }
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::SetTimer(self.page, 6, 16, None) };
        }
        if (self.words.open || item == Item::Words) && self.words_click(item) {
            return None;
        }
        if let Item::Tab(_) = item {
            settings::NEWS.store(false, std::sync::atomic::Ordering::SeqCst);
        }
        // whatever was clicked, the line being edited is kept first
        if !matches!(item, Item::Cue(_)) {
            self.end_edit(edit::KEEP);
        }
        if item != Item::AgainCapture {
            self.capturing_again = false;
        }
        if self.capturing_cancel && item != Item::CancelCapture {
            self.capturing_cancel = false;
        }
        if self.capturing_talk && item != Item::TalkCapture {
            self.capturing_talk = false;
            sys::capture_talk_key(null_mut());
        }
        match item {
            Item::Win(n) => unsafe {
                if n == 2 {
                    PostMessageW(self.page, WM_CLOSE, 0, 0);
                } else {
                    ShowWindow(self.page, 6);
                }
            },
            Item::Language | Item::Mic | Item::Silence | Item::FileLangs => {
                // a second click on the row that opened the list closes it
                let toggled = self.menu_from == Some(item) && self.menu_closed.is_some_and(|t| t.elapsed() < Duration::from_millis(250));
                if !toggled {
                    let mut at = POINT { x: 0, y: 0 };
                    unsafe { GetCursorPos(&mut at) };
                    let menu = match item {
                        Item::Mic => Menu::Mic,
                        Item::Silence => Menu::Silence,
                        Item::FileLangs => Menu::Files,
                        _ => Menu::Language,
                    };
                    self.open_menu(menu, at.x, at.y);
                    self.menu_from = Some(item);
                }
            }
            Item::Mixed | Item::Paragraphs | Item::Paste | Item::Enter | Item::Autostart | Item::KeepHistory | Item::Sounds | Item::NoPeriod | Item::Commands | Item::LiveCommands | Item::AgentServer | Item::Digits | Item::FindBox | Item::PasteNote | Item::Mute | Item::KeepClipboard => self.toggle(item),
            Item::PickBox(big) => self.cfg.largest_box = big,
            Item::TalkKey(name) => {
                self.cfg.talk_key = name.into();
                sys::set_talk_key(name, self.cfg.allow_remapped);
            }
            Item::TalkCapture => {
                self.capturing_talk = true;
                sys::capture_talk_key(self.page);
                self.refresh();
            }
            Item::TalkMode(mode) => self.cfg.talk_mode = mode.into(),
            Item::AllowRemapped => {
                self.cfg.allow_remapped = !self.cfg.allow_remapped;
                sys::set_talk_key(&self.cfg.talk_key, self.cfg.allow_remapped);
            }
            Item::PanelSize(name) => self.cfg.panel = name.into(),
            Item::KeepReady(seconds) => {
                self.cfg.keep_ready = seconds;
                crate::worker::KEEP_READY.store(seconds, Ordering::SeqCst);
                let _ = self.tx.send(crate::worker::Cmd::Wake);
            }
            Item::Reset => {
                if confirmed(settings::ARM_RESET) {
                    if self.cfg.autostart {
                        sys::set_autostart(false);
                    }
                    self.cfg = sys::Config::new();
                    self.agents.clear();
                    self.register();
                    let _ = self.tx.send(crate::worker::Cmd::Wake);
                    self.status = "All settings are back to how they were installed.".into();
                }
            }
            Item::Web(address) => open(std::path::Path::new(address)),
            Item::Section(n) => {
                settings::SECTION.store(n, Ordering::SeqCst);
                self.scroll = 0.0;
            }
            Item::PanelStyle(style) => {
                self.cfg.panel_style = style.into();
                crate::overlay::look(&self.cfg.panel_style, self.cfg.panel_top, self.cfg.motion);
            }
            Item::PanelTop(top) => {
                self.cfg.panel_top = top;
                crate::overlay::look(&self.cfg.panel_style, self.cfg.panel_top, self.cfg.motion);
            }
            Item::Motion => {
                self.cfg.motion = !self.cfg.motion;
                crate::overlay::look(&self.cfg.panel_style, self.cfg.panel_top, self.cfg.motion);
            }
            Item::News => {
                if !settings::NEWS.fetch_xor(true, std::sync::atomic::Ordering::SeqCst) {
                    sys::news_read(env!("CARGO_PKG_VERSION"));
                }
                crate::changelog::FLIPPED.store(0, std::sync::atomic::Ordering::SeqCst);
                self.scroll = 0.0;
                self.entered = Instant::now();
                self.animate();
            }
            Item::Release(i) => {
                crate::changelog::FLIPPED.fetch_xor(1 << i.min(63), std::sync::atomic::Ordering::SeqCst);
                self.animate();
            }
            Item::DataFolder => open(&sys::data_dir()),
            Item::ExportsOpen => {
                if let Some(dir) = dictagram::data::exports_dir() {
                    let _ = std::fs::create_dir_all(&dir);
                    open(&dir);
                }
            }
            Item::DataChoose => return Some(After::ChooseData),
            Item::Forget(i) => {
                if i < self.history.len() {
                    let at = self.history.len() - 1 - i;
                    history::forget(&mut self.history, at);
                }
            }
            Item::PasteWay(way) => self.cfg.paste_way = way.into(),
            Item::CancelKey(vk) => (self.cfg.cancel_vk, self.cfg.cancel_mods) = (vk, 0),
            Item::CancelCapture => self.capturing_cancel = true,
            Item::AgainCapture => self.capturing_again = true,
            Item::AgainKey(vk) => {
                (self.cfg.again_vk, self.cfg.again_mods) = (vk, 0);
                self.cfg.save();
                if !self.bind_again() {
                    self.status = "Another program already uses that combination.".into();
                }
            }
            Item::KeepAudio(n) => {
                self.cfg.keep_audio = n;
                history::trim(&mut self.history, n as usize);
                history::save(&self.history);
            }
            Item::Entry(_) | Item::Play(_) | Item::Seek(_) => {}
            Item::Again(i) => {
                if let Some(audio) = self.history.iter().rev().nth(i).map(|e| e.audio.clone()) {
                    self.status = "Writing the recording out again\u{2026}".into();
                    let main = self.main as isize;
                    crate::worker::again(self.shared.clone(), audio, self.forced(), self.cfg.mixed, self.cfg.paragraphs, sys::phrases(), self.cfg.usable(), move || crate::news(main));
                }
            }
            Item::Star(i) => {
                if i < self.history.len() {
                    let at = self.history.len() - 1 - i;
                    self.history[at].star = !self.history[at].star;
                    history::save(&self.history);
                }
            }
            Item::SaveAudio(i) => {
                if let Some(e) = self.history.iter().rev().nth(i) {
                    return Some(After::SaveAudio(e.audio.clone()));
                }
            }
            Item::Recordings => {
                let _ = std::fs::create_dir_all(history::recordings());
                open(&history::recordings());
            }
            Item::Export => return Some(After::ExportHistory),
            Item::Unqueue(i) => {
                let mut s = self.shared.lock().unwrap();
                if i < s.queue.len() {
                    s.queue.remove(i);
                }
            }
            Item::Start => self.start_files(),
            Item::Unstage(i) => {
                if i < self.staged.len() {
                    self.staged.remove(i);
                }
            }
            Item::ClearStaged => self.staged.clear(),
            Item::OutHere => self.cfg.out_dir.clear(),
            Item::OutPick => return Some(After::ChooseOut),
            Item::Cue(i) => self.edit_line(i),
            Item::SaveCues(copy) => {
                let said = self.shared.lock().unwrap().job.as_mut().map(|j| j.save(copy));
                if let Some(said) = said {
                    self.shared.lock().unwrap().notice = Some(said.unwrap_or_else(|e| format!("Not saved: {e}")));
                    crate::news(self.main as isize);
                }
            }
            Item::Tab(t) => {
                (self.tab, self.scroll, self.entered) = (t, 0.0, Instant::now());
                self.query.clear();
                (self.say_open, self.say_picking) = (false, false);
                if t == Tab::Agents {
                    self.look_agents();
                }
                self.animate();
            }
            Item::Agent(i) => self.set_agents(Some(i)),
            Item::AgentAll => self.set_agents(None),
            Item::AgentCopy if !self.cfg.agent_server => return None,
            Item::AgentCopy => {
                let text = dictagram::agents::manual(&cli_path());
                self.status = if sys::deliver(self.main, &text, false, false) { "Copied the setup.".into() } else { "The clipboard is busy, try again.".into() };
            }
            Item::Onboard(n) => self.first_run(n),
            Item::Pick(i) => {
                if let Some(o) = &mut self.onboard {
                    match o.picked.iter().position(|p| *p == i) {
                        Some(at) => _ = o.picked.remove(at),
                        None => o.picked.push(i),
                    }
                    // fetched in the order they are listed, the recommended first
                    let offered = &o.offered;
                    o.picked.sort_by_key(|p| offered.iter().position(|x| x == p).unwrap_or(usize::MAX));
                }
                self.refresh();
            }
            Item::Setup => {
                let keys = sys::keyboard_languages();
                let mut codes = keys.clone();
                if !codes.contains(&"en") {
                    codes.push("en");
                }
                codes.sort_by_key(|c| *c == "en");
                let files: Vec<&'static str> = download::PACKS.iter().map(|p| p.0).collect();
                self.status.clear();
                for f in settings::starter(&codes, &files) {
                    if let Some(i) = download::PACKS.iter().position(|p| p.0 == f) {
                        self.download(i);
                    }
                }
                self.refresh();
            }
            Item::Auto => self.set_language(String::new()),
            Item::SayOpen | Item::SayBack | Item::SayPick => {
                // back leaves the list of languages first, then the page
                if item == Item::SayBack && !self.say_picking {
                    self.say_open = false;
                } else {
                    (self.say_open, self.say_picking) = (true, item == Item::SayPick);
                }
                (self.scroll, self.entered) = (0.0, Instant::now());
                self.query.clear();
                self.animate();
                self.refresh();
            }
            Item::SayIn(code) => {
                self.cfg.say_lang = code.into();
                self.cfg.save();
                (self.say_picking, self.scroll) = (false, 0.0);
                self.query.clear();
                self.refresh();
            }
            Item::Archive(code) => self.archive(code),
            Item::Select(code) => self.set_language(code.to_string()),
            Item::Stop => jobs::STOP.store(true, Ordering::SeqCst),
            Item::Redo => {
                // the same file with the options as they are now; earlier results are not overwritten
                let path = {
                    let mut s = self.shared.lock().unwrap();
                    if let Some(old) = s.job.as_mut().filter(|j| j.dirty == 1) {
                        let _ = old.save(true);
                    }
                    s.job.take().map(|j| j.path)
                };
                if let Some(path) = path {
                    self.queue_file(path);
                }
            }
            Item::Subs(style) => {
                self.cfg.subtitles = style.name().into();
                self.cfg.save();
                self.refresh();
            }
            Item::Format(kind) => {
                let mut on: Vec<&str> = self.cfg.formats.split(',').filter(|c| !c.is_empty()).collect();
                match on.iter().position(|c| *c == kind) {
                    Some(i) if on.len() > 1 => drop(on.remove(i)),
                    Some(_) => {}
                    None => on.push(kind),
                }
                self.cfg.formats = on.join(",");
                self.cfg.save();
                self.refresh();
            }
            Item::Close => {
                let mut s = self.shared.lock().unwrap();
                if let Some(old) = s.job.as_mut().filter(|j| j.dirty == 1) {
                    let _ = old.save(true);
                }
                s.job = None;
            }
            Item::Copy => {
                let text = self.shared.lock().unwrap().job.as_ref().map(|j| j.text.clone()).unwrap_or_default();
                if sys::deliver(self.main, &text, false, false) {
                    self.status = "Copied to the clipboard.".into();
                }
            }
            Item::Folder => {
                let dir = self.shared.lock().unwrap().job.as_ref().map(|j| wide(&j.folder.to_string_lossy()));
                if let Some(d) = dir {
                    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), d.as_ptr(), null(), null(), SW_SHOWNORMAL) };
                }
            }
            Item::File => return Some(After::OpenFile),
            Item::Words | Item::WordsBack | Item::WordsOpenFile | Item::WordsFilter(_) | Item::WordAdd(_) | Item::WordEdit(..) | Item::WordBox(_) | Item::WordSave | Item::WordDrop | Item::WordDel(_) | Item::WordsExamples => {}
            Item::Download(i) => self.download(i),
            Item::Pause(i) => downloads::pause(&self.board, download::PACKS[i].0),
            Item::Discard(i) => downloads::cancel(&self.board, download::PACKS[i].0),
            Item::CopyLink(i) => {
                let dir = models_dir();
                let mut links: Vec<String> = download::BASE.iter().filter(|f| !dir.join(f.0).exists()).map(|f| download::link(f.0)).collect();
                links.push(download::link(download::PACKS[i].0));
                if sys::deliver(self.main, &links.join("\r\n"), false, false) {
                    self.status = format!("Copied {} link(s). Download, then use Import a file.", links.len());
                }
            }
            Item::ModelsOpen => {
                let dir = models_dir();
                let _ = std::fs::create_dir_all(&dir);
                open(&dir);
            }
            Item::ModelsMove => return Some(After::ChooseFolder),
            Item::Import => return Some(After::Import),
            Item::Row(_) => {}
            Item::Expand(code) => {
                let mut open = settings::OPEN.lock().unwrap();
                *open = if *open == code { "" } else { code };
            }
            Item::Use(code, i) => {
                let _ = std::fs::write(models_dir().join(format!("{code}.use")), download::PACKS[i].0.trim_end_matches(".tzf"));
            }
            Item::CopyEntry(i) => {
                if let Some(e) = self.history.iter().rev().nth(i)
                    && sys::deliver(self.main, &e.text, false, false)
                {
                    self.status = "Copied to the clipboard.".into();
                }
            }
            Item::ClearHistory => {
                self.last.clear();
                if confirmed(settings::ARM_CLEAR) {
                    history::clear(&mut self.history);
                    if !self.history.is_empty() {
                        self.status = "Starred entries were kept.".into();
                    }
                }
            }
            Item::Remove(i) if settings::ARMED.compare_exchange(i, usize::MAX, std::sync::atomic::Ordering::Relaxed, std::sync::atomic::Ordering::Relaxed).is_err() => settings::ARMED.store(i, std::sync::atomic::Ordering::Relaxed),
            Item::Remove(i) => {
                let file = download::PACKS[i].0;
                if let Err(e) = std::fs::remove_file(models_dir().join(file)) {
                    self.status = format!("Could not remove {file}: {e}");
                }
                // a removed language cannot stay chosen
                if file.trim_end_matches(".tzf").split('-').any(|c| c == self.cfg.lang) && !sys::installed().contains(&self.cfg.lang) {
                    self.set_language(String::new());
                }
            }
        }
        crate::worker::RECORD.store(self.cfg.history && self.cfg.keep_audio > 0, Ordering::SeqCst);
        self.cfg.save();
        self.refresh();
        None
    }

    /// The buttons of the first run.
    fn first_run(&mut self, n: u8) {
        let Some(o) = &mut self.onboard else { return };
        let mut fetch = Vec::new();
        match n {
            0 => o.go(1),
            2 => {
                let dir = models_dir();
                fetch = o.picked.iter().copied().filter(|&i| !dir.join(download::PACKS[i].0).exists()).collect();
                o.go(if fetch.is_empty() { 3 } else { 2 });
            }
            4 => o.more = !o.more,
            6 => o.go(3),
            // done, or put off: the window becomes Settings
            _ => {
                self.onboard = None;
                (self.tab, self.entered) = (Tab::Languages, Instant::now());
                self.listed.replace(None);
            }
        }
        self.scroll = 0.0;
        for i in fetch {
            self.download(i);
        }
        self.animate();
        self.refresh();
    }

    /// Once everything chosen has arrived, the lesson starts by itself.
    fn first_run_advance(&mut self) {
        if let Some(o) = self.onboard.as_mut().filter(|o| o.step == 2) {
            let dir = models_dir();
            if o.picked.iter().all(|&i| dir.join(download::PACKS[i].0).exists()) {
                o.go(3);
                self.scroll = 0.0;
            }
        }
    }

    fn download(&mut self, i: usize) {
        let (shared, hwnd) = (self.shared.clone(), self.main as isize);
        let post = move || {
            crate::PAGE_NEWS.store(true, std::sync::atomic::Ordering::SeqCst);
            crate::news(hwnd);
        };
        let pack = download::PACKS[i];
        let how = format!("{}.", sys::how_to(&self.cfg.talk_key, &self.cfg.talk_mode));
        downloads::start(&self.board, pack, post, move |result| {
            let what = pack.0.trim_end_matches(".tzf").split('-').map(language_name).collect::<Vec<_>>().join(" + ");
            match result {
                Ok(()) => shared.lock().unwrap().notice = Some(format!("{what} is ready. {how}")),
                Err(e) if e != download::STOPPED => shared.lock().unwrap().notice = Some(format!("Download stopped: {e}")),
                Err(_) => {}
            }
        });
    }

    /// A key pressed while the cancel key is being chosen.
    fn capture(&mut self, vk: u16) {
        if !(self.capturing_cancel || self.capturing_again) || matches!(vk, VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN) {
            return;
        }
        let down = |k: u16| unsafe { GetKeyState(k as i32) } < 0;
        let mut mods = 0;
        for (keys, bit) in [([VK_CONTROL, VK_CONTROL], MOD_CONTROL), ([VK_MENU, VK_MENU], MOD_ALT), ([VK_SHIFT, VK_SHIFT], MOD_SHIFT), ([VK_LWIN, VK_RWIN], MOD_WIN)] {
            if keys.into_iter().any(down) {
                mods |= bit;
            }
        }
        if vk != VK_ESCAPE && !sys::shortcut_fits(mods, vk as u32) {
            return;
        }
        let code = vk as u32 | mods << 16;
        if self.capturing_again {
            if vk != VK_ESCAPE {
                if code == sys::talk_vk(&self.cfg.talk_key) || code == self.cfg.cancel_vk | self.cfg.cancel_mods << 16 {
                    self.status = "That key is already a dictation shortcut. Pick another one.".into();
                    return self.refresh();
                }
                (self.cfg.again_mods, self.cfg.again_vk) = (mods, vk as u32);
                self.cfg.save();
                self.status = if self.bind_again() { String::new() } else { "Another program already uses that combination.".into() };
            }
            self.capturing_again = false;
            return self.refresh();
        }
        if vk != VK_ESCAPE && code == self.cfg.again_vk | self.cfg.again_mods << 16 {
            self.status = "That key already pastes again. Pick another one.".into();
            return self.refresh();
        }
        if vk as u32 | mods << 16 == sys::talk_vk(&self.cfg.talk_key) {
            self.status = "That key already starts dictation. Pick another one to cancel with.".into();
            return self.refresh();
        }
        (self.cfg.cancel_mods, self.cfg.cancel_vk) = (mods, vk as u32);
        self.capturing_cancel = false;
        self.cfg.save();
        self.refresh();
    }

    /// The key or combination pressed while "Other" was waiting; it waits on until one fits.
    pub fn talk_captured(&mut self, code: u32) {
        if !self.capturing_talk {
            return;
        }
        if code != VK_ESCAPE as u32 {
            if code == self.cfg.again_vk | self.cfg.again_mods << 16 {
                self.status = "That key already pastes again. Pick another one.".into();
                return self.refresh();
            }
            if code == self.cfg.cancel_vk | self.cfg.cancel_mods << 16 {
                self.status = "That key already cancels dictation. Pick another one.".into();
                return self.refresh();
            }
            let Some(name) = sys::talk_name(code) else {
                self.status = "That key types text. Add Ctrl or Alt to it, or use an F key, Insert, Scroll Lock, Menu or a mouse side button.".into();
                return self.refresh();
            };
            self.cfg.talk_key = name;
            self.cfg.save();
            sys::set_talk_key(&self.cfg.talk_key, self.cfg.allow_remapped);
        }
        self.status.clear();
        self.capturing_talk = false;
        sys::capture_talk_key(null_mut());
        self.refresh();
    }
}

/// The command line the agents start, beside this program.
fn cli_path() -> std::path::PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name("dictagram-cli.exe")
}

fn open(path: &std::path::Path) {
    #[cfg(feature = "uitest")]
    return crate::sys::probe("opened.txt", &path.to_string_lossy());
    let p = wide(&path.to_string_lossy());
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), p.as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

pub(crate) unsafe extern "system" fn page_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let next = match msg {
        WM_PAINT => unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            BeginPaint(hwnd, &mut ps);
            with(|a| {
                a.paint_page();
                None
            });
            EndPaint(hwnd, &ps);
            None
        },
        WM_TIMER if wp == 7 => with(|a| {
            unsafe { KillTimer(a.page, 7) };
            crate::PAGE_DUE.store(false, std::sync::atomic::Ordering::SeqCst);
            a.paint_page();
            None
        }),
        WM_ERASEBKGND => return 1,
        WM_NCCALCSIZE if wp != 0 => return 0,
        // other window tools can still ask for it (SC_MAXIMIZE)
        0x0112 if wp & 0xFFF0 == 0xF030 => return 0,
        WM_NCHITTEST => unsafe {
            let mut p = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
            ScreenToClient(hwnd, &mut p);
            let mut c: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut c);
            let (l, r, t, b) = (p.x < 6, p.x >= c.right - 6, p.y < 6, p.y >= c.bottom - 6);
            let edge = match (t, b, l, r) {
                (true, _, true, _) => 13, (true, _, _, true) => 14, (_, true, true, _) => 16, (_, true, _, true) => 17,
                (true, ..) => 12, (_, true, ..) => 15, (_, _, true, _) => 10, (_, _, _, true) => 11,
                _ => 0,
            };
            if edge != 0 { return edge; }
            let mut free = false;
            with(|a| {
                free = !a.page_hits.iter().any(|h| inside(h.0, p.x as f32, p.y as f32));
                None
            });
            return if free { 2 } else { 1 };
        },
        WM_DPICHANGED => {
            let r = unsafe { &*(lp as *const RECT) };
            with(|a| {
                a.s = (wp & 0xffff) as f32 / 96.0;
                None
            });
            unsafe { SetWindowPos(hwnd, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE) };
            None
        }
        0x0006 if wp & 0xffff != 0 => with(|a| {
            a.animate();
            None
        }),
        0x0006 => with(|a| {
            // words.txt may have been changed by hand meanwhile
            if wp & 0xffff != 0 && a.words.open && a.words.draft.is_none() {
                a.words_reload();
                a.refresh();
            }
            if std::mem::take(&mut a.capturing_talk) {
                sys::capture_talk_key(null_mut());
                a.refresh();
            }
            // left for another app while waiting for a key: stop waiting
            if std::mem::take(&mut a.capturing_cancel) | std::mem::take(&mut a.capturing_again) {
                a.refresh();
            }
            None
        }),
        // the edit box floats over its row, so it cannot stay when the window moves or changes size
        0x0003 => with(|a| {
            a.end_edit(edit::KEEP);
            None
        }),
        0x0005 => with(|a| {
            a.end_edit(edit::KEEP);
            a.refresh();
            None
        }),
        0x0024 => {
            let s = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd) } as f32 / 96.0;
            let info = unsafe { &mut *(lp as *mut windows_sys::Win32::UI::WindowsAndMessaging::MINMAXINFO) };
            (info.ptMinTrackSize.x, info.ptMinTrackSize.y) = ((500.0 * s) as i32, (420.0 * s) as i32);
            // any wider and the rail drifts away from the column
            info.ptMaxTrackSize.x = (700.0 * s) as i32;
            return 0;
        }
        WM_MOUSEWHEEL => with(|a| {
            a.wheel((wp >> 16) as u16 as i16);
            None
        }),
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            // a test posts its moves; the real pointer is elsewhere and must not cancel them
            if !cfg!(feature = "uitest") {
                unsafe { TrackMouseEvent(&mut track) };
            }
            with(|a| {
                a.hover_at(Some(point(lp)));
                None
            })
        }
        WM_MOUSELEAVE => with(|a| {
            a.hover_at(None);
            None
        }),
        WM_SETCURSOR if (lp & 0xffff) as u32 == HTCLIENT => {
            let mut hand = false;
            with(|a| {
                hand = a.page_hover.is_some();
                None
            });
            if !hand {
                return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
            }
            unsafe { SetCursor(LoadCursorW(null_mut(), IDC_HAND)) };
            return 1;
        }
        edit::DONE => with(|a| {
            // a box already closed may still have something on the way
            if edit::is(lp) {
                a.end_edit(wp);
            }
            None
        }),
        0x0133 /* WM_CTLCOLOREDIT */ => return edit::colors(wp as _),
        WM_LBUTTONUP => with(|a| a.click_page(point(lp).0, point(lp).1)),
        WM_KEYDOWN | WM_SYSKEYDOWN => with(|a| {
            // Escape: give up a new shortcut, else clear the search, else close the window
            if wp as u16 == VK_ESCAPE && settings::NEWS.swap(false, std::sync::atomic::Ordering::SeqCst) {
                a.scroll = 0.0;
                a.refresh();
            } else if wp as u16 != VK_ESCAPE || a.capturing_cancel || a.capturing_again {
                a.capture(wp as u16);
            } else if a.tab == Tab::Dictation && a.words.open {
                a.words_escape();
            } else if a.tab == Tab::Dictation && a.say_open {
                (a.say_open, a.say_picking) = (a.say_picking, false);
                a.scroll = 0.0;
                a.query.clear();
                a.refresh();
            } else if a.query.is_empty() {
                unsafe { PostMessageW(a.page, WM_CLOSE, 0, 0) };
            } else {
                a.query.clear();
                a.refresh();
            }
            None
        }),
        WM_CHAR => with(|a| {
            a.type_char(wp as u32);
            None
        }),
        WM_TIMER if wp == 6 => with(|a| {
            a.first_run_advance();
            a.paint_page();
            // long enough for the first run to melt away
            let done = Duration::from_millis(700);
            let hidden = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(a.page) } == 0;
            if hidden || (a.onboard.is_none() && !settings::moving() && !crate::player::busy() && a.entered.elapsed() > done && a.flip.is_none_or(|(_, t)| t.elapsed() > done)) {
                if hidden {
                    crate::player::pause();
                }
                unsafe { KillTimer(a.page, 6) };
            }
            None
        }),
        WM_DROPFILES => {
            let drop = wp as HDROP;
            let count = unsafe { DragQueryFileW(drop, u32::MAX, null_mut(), 0) };
            let paths: Vec<std::path::PathBuf> = (0..count)
                .map(|i| {
                    let mut buf = [0u16; 1024];
                    let len = unsafe { DragQueryFileW(drop, i, buf.as_mut_ptr(), buf.len() as u32) } as usize;
                    String::from_utf16_lossy(&buf[..len]).into()
                })
                .collect();
            unsafe { DragFinish(drop) };
            with(|a| {
                a.stage(paths);
                None
            })
        }
        WM_CLOSE => {
            unsafe { ShowWindow(hwnd, SW_HIDE) };
            with(|a| {
                a.words_leave();
                a.end_edit(edit::KEEP);
                a.capturing_cancel = false;
                a.capturing_talk = false;
                sys::capture_talk_key(null_mut());
                a.query.clear();
                None
            })
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    };
    if let Some(n) = next {
        after(n);
    }
    0
}

/// The first click on something that cannot be undone arms it; the second does it.
fn confirmed(code: usize) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    if settings::ARMED.compare_exchange(code, usize::MAX, Relaxed, Relaxed).is_ok() {
        return true;
    }
    settings::ARMED.store(code, Relaxed);
    false
}

impl App {
    fn cue_area(&self, i: usize) -> Option<[f32; 4]> {
        self.page_hits.iter().find(|h| h.1 == Item::Cue(i)).map(|h| h.0)
    }

    fn edit_line(&mut self, i: usize) {
        self.end_edit(edit::KEEP);
        let Some((of, text)) = self.shared.lock().unwrap().job.as_ref().and_then(|j| j.cues.get(i).map(|c| (j.path.clone(), c.1.clone()))) else { return };
        self.paint_page();
        let Some(mut r) = self.cue_area(i) else { return };
        let mut c: windows_sys::Win32::Foundation::RECT = unsafe { std::mem::zeroed() };
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(self.page, &mut c) };
        // keep a row of room above and below, so the arrows always find the next line
        let (top, bottom) = (110.0 * self.s, c.bottom as f32 - 44.0 * self.s);
        let by = if r[1] + r[3] > bottom { r[1] + r[3] - bottom } else if r[1] < top { r[1] - top } else { 0.0 };
        if by != 0.0 {
            self.scroll = (self.scroll + by).max(0.0);
            self.paint_page();
            let Some(now) = self.cue_area(i) else { return };
            r = now;
        }
        let s = self.s;
        settings::EDITING.store(i, std::sync::atomic::Ordering::Relaxed);
        self.paint_page();
        let area = [r[0] + 84.0 * s, r[1] + 3.0 * s, r[2] - 94.0 * s, r[3] - 6.0 * s];
        let mut field = edit::open(self.page, i, &text, area, s, dictagram::subs::rtl(&text));
        field.of = of;
        edit::put(field);
    }

    /// Nothing typed is lost when the program goes: the open line is kept, and lines not yet
    /// saved are written beside the files as a new version.
    pub fn keep_edits(&mut self) {
        self.end_edit(edit::KEEP);
        if let Some(j) = self.shared.lock().unwrap().job.as_mut().filter(|j| j.dirty == 1) {
            let _ = j.save(true);
        }
    }

    /// The box goes with its line: another file has taken the page over.
    pub fn check_edit(&mut self) {
        let Some(of) = edit::file() else { return };
        if self.words.open && of == sys::words_file() {
            return;
        }
        let there = self.shared.lock().unwrap().job.as_ref().is_some_and(|j| j.path == of && !j.cues.is_empty());
        if !there {
            self.end_edit(edit::DROP);
        }
    }

    fn end_edit(&mut self, what: usize) {
        let Some(f) = edit::take() else { return };
        let (line, text) = (f.line, f.text());
        if f.of == sys::words_file() {
            f.close();
            return self.words_edit_done(what, text);
        }
        settings::EDITING.store(usize::MAX, std::sync::atomic::Ordering::Relaxed);
        if what != edit::DROP {
            if let Some(j) = self.shared.lock().unwrap().job.as_mut().filter(|j| j.path == f.of) {
                j.set(line, text);
            }
        }
        f.close();
        self.paint_page();
        match what {
            edit::NEXT => self.edit_line(line + 1),
            edit::BACK if line > 0 => self.edit_line(line - 1),
            _ => {}
        }
    }
}

#[path = "words_app.rs"]
mod words_app;
