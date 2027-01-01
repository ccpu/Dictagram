//! `--render DIR` draws every surface into PNG files over a busy stand-in desktop: a visual check
//! of the glass and the layout without opening a window.
use std::path::Path;

use tiny_skia::{Pixmap, PixmapPaint, Transform};

use dictagram::asr::{Kind, language_name, native_name};

use crate::canvas::{Backdrop, Painter};
use crate::settings::{self, Lang, State, Tab};
use crate::{jobs, overlay, popup};

const W: usize = 1000;
const H: usize = 640;

/// Colour on the left, a white page with lines of text on the right: the hard case for glass.
fn desktop() -> (Pixmap, Backdrop) {
    let mut rgba = Pixmap::new(W as u32, H as u32).expect("desktop");
    let mut bgra = vec![255u8; W * H * 4];
    for y in 0..H {
        for x in 0..W {
            let (r, g, b) = if (540..960).contains(&x) && (30..610).contains(&y) {
                if y % 26 < 9 && x % 88 < 68 { (44, 46, 56) } else { (250, 250, 252) }
            } else {
                ((x * 230 / W) as u8 + 20, (y * 180 / H) as u8, 215 - (x * 140 / W) as u8)
            };
            let i = (y * W + x) * 4;
            rgba.data_mut()[i..i + 4].copy_from_slice(&[r, g, b, 255]);
            bgra[i..i + 3].copy_from_slice(&[b, g, r]);
        }
    }
    let back = Backdrop::new(0, 0, &bgra, W, H);
    (rgba, back)
}

fn save(dir: &Path, name: &str, desk: &Pixmap, pix: &Pixmap, x: i32, y: i32) {
    let mut stage = desk.clone();
    stage.draw_pixmap(x, y, pix.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    let _ = stage.save_png(dir.join(name));
}

pub fn render(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let mut p = Painter::new();
    let (desk, back) = desktop();
    let (centre, bottom) = (500, 620);
    let word = |t: &str, k: Kind| (t.to_string(), k, false);
    let fa = "\u{633}\u{644}\u{627}\u{645} \u{627}\u{645}\u{631}\u{648}\u{632} \u{645}\u{6CC}\u{200C}\u{62E}\u{648}\u{627}\u{645} \u{631}\u{627}\u{62C}\u{639} \u{628}\u{647}";
    let mut words: Vec<_> = fa.split(' ').map(|w| word(w, Kind::Final)).collect();
    words.extend([word("speech", Kind::Final), word("recognition", Kind::Final)]);
    words.push(word("\u{635}\u{62D}\u{628}\u{62A}", Kind::Open));
    words.push(word("\u{6A9}\u{646}\u{645}", Kind::Tail));
    let mut view = overlay::View { language: "Persian".into(), was: "English".into(), swap: 1.0, age: 0.9, copied: false, words, ms: 14_100, level: 0.5, paused: false, finishing: false, polishing: false, clock: 0.45, message: String::new(), made: Vec::new(), commands: Vec::new() };
    let panel = |name: &str, view: &overlay::View, p: &mut Painter| {
        overlay::draw(p, view, 1.5, None);
        std::thread::sleep(std::time::Duration::from_millis(2200));
        let (pix, _) = overlay::draw(p, view, 1.5, Some((&back, centre, bottom)));
        save(dir, name, &desk, &pix, centre - pix.width() as i32 / 2, bottom - pix.height() as i32);
    };
    for i in 0..56 {
        view.level = (i as f32 * 0.7).sin().abs() * (i as f32 * 0.17).cos().abs();
        overlay::draw(&mut p, &view, 1.5, None);
        std::thread::sleep(std::time::Duration::from_millis(46));
    }
    view.level = 0.5;
    panel("panel.png", &view, &mut p);
    let bench = |v: &overlay::View, p: &mut Painter| {
        let t = std::time::Instant::now();
        for _ in 0..60 {
            overlay::draw(p, v, 1.5, Some((&back, centre, bottom)));
        }
        t.elapsed().as_secs_f32() * 1000.0 / 60.0
    };
    let listening = bench(&view, &mut p);
    view.swap = 0.45;
    panel("panel-switching.png", &view, &mut p);
    (view.swap, view.polishing, view.paused) = (1.0, true, true);
    panel("panel-busy.png", &view, &mut p);
    let checking = bench(&view, &mut p);
    let _ = std::fs::write(dir.join("bench.txt"), format!("listening {listening:.1} ms, checking {checking:.1} ms"));
    // other scripts, a long language name and the longest the box gets
    (view.polishing, view.paused, view.language) = (false, false, "Azerbaijani".into());
    let many = "\u{4f60}\u{597d}\u{4e16}\u{754c} \u{3053}\u{3093}\u{306b}\u{3061}\u{306f} \u{c548}\u{b155} \u{0e2a}\u{0e27}\u{0e31}\u{0e2a}\u{0e14}\u{0e35} \u{0928}\u{092e}\u{0938}\u{094d}\u{0924}\u{0947} S\u{0259}lam d\u{00fc}nya";
    view.words = many.split(' ').cycle().take(90).map(|w| word(w, Kind::Final)).collect();
    panel("panel-long.png", &view, &mut p);
    view.words.clear();
    (view.language, view.was) = ("Auto".into(), String::new());
    panel("panel-empty.png", &view, &mut p);

    // spoken commands carried out while speaking: a mark landing, then a word taken back
    (view.language, view.was, view.age) = ("English".into(), String::new(), 0.9);
    let spoken = dictagram::asr::Spoken::new(&["en".to_string(), "fa".to_string()]);
    let mut say = |name: &str, heard: &str, p: &mut Painter| {
        let words: Vec<_> = heard.split(' ').map(|w| word(w, Kind::Open)).collect();
        let shown = dictagram::asr::live(&words, false, &spoken);
        (view.words, view.made, view.commands) = (shown.words, shown.made, shown.commands);
        overlay::draw(p, &view, 1.5, None);
        std::thread::sleep(std::time::Duration::from_millis(if name.is_empty() { 2500 } else { 260 }));
        let (pix, _) = overlay::draw(p, &view, 1.5, Some((&back, centre, bottom)));
        if !name.is_empty() {
            save(dir, name, &desk, &pix, centre - pix.width() as i32 / 2, bottom - pix.height() as i32);
        }
    };
    say("", "Hello comma are you there", &mut p);
    say("panel-command.png", "Hello comma are you there question mark", &mut p);
    say("", "Hello comma are you there question mark see you tomorrow", &mut p);
    say("panel-delete.png", "Hello comma are you there question mark see you tomorrow delete word", &mut p);
    say("", "\u{633}\u{644}\u{627}\u{645} \u{648}\u{6CC}\u{631}\u{6AF}\u{648}\u{644} \u{62E}\u{648}\u{628}\u{6CC}", &mut p);
    say("panel-command-fa.png", "\u{633}\u{644}\u{627}\u{645} \u{648}\u{6CC}\u{631}\u{6AF}\u{648}\u{644} \u{62E}\u{648}\u{628}\u{6CC} \u{639}\u{644}\u{627}\u{645}\u{62A} \u{633}\u{648}\u{627}\u{644}", &mut p);

    let list = [popup::entry(100, "Auto-Detect", true), popup::entry(101, "Persian", false), popup::entry(102, "English", false), popup::entry(103, "Turkish", false), popup::header("Archived"), popup::Entry { dim: true, ..popup::entry(104, "Azerbaijani", false) }, popup::separator(), popup::entry(5, "Add languages\u{2026}", false)];
    let menu = popup::draw(&mut p, &list, 2, 1.5, 620.0, Some(&back), |_, _| (380, 200));
    save(dir, "menu.png", &desk, &menu.pix, menu.at.0, menu.at.1);
    let row = |id, label: &str, on, indent, tag: &str| popup::Entry { indent, tag: tag.into(), ..popup::entry(id, label, on) };
    let pick = [row(500, "Auto-Detect", false, false, ""), row(501, "Persian", true, false, "en-fa"), row(1000, "Persian only", false, true, "fa.tzf"), row(1001, "English + Persian", true, true, "en-fa.tzf"), row(502, "English", true, false, "en-fa"), popup::header("Archived"), popup::Entry { dim: true, ..row(503, "Azerbaijani", false, false, "az") }, popup::separator(), row(5, "Manage languages and models\u{2026}", false, false, "")];
    let menu = popup::draw(&mut p, &pick, 3, 1.5, 620.0, Some(&back), |_, _| (380, 100));
    save(dir, "menu-files.png", &desk, &menu.pix, menu.at.0, menu.at.1);
    let long: Vec<_> = (0..40).map(|i| popup::entry(101 + i, &format!("Language number {}", i + 1), i == 3)).collect();
    let menu = popup::draw(&mut p, &long, 7, 1.5, 620.0, Some(&back), |_, _| (10, 10));
    save(dir, "menu-long.png", &desk, &menu.pix, menu.at.0, menu.at.1);
    let toast = overlay::toast(&mut p, "Copied. Press Ctrl + V to paste it.", 1.5, Some((&back, centre, bottom)));
    save(dir, "toast.png", &desk, &toast, centre - toast.width() as i32 / 2, bottom - toast.height() as i32);

    let lang = |code: &'static str, state, selected, suggested| Lang { code, pack: 0, name: language_name(code), native: native_name(code), mb: 33, with: if code == "tr" { "Azerbaijani".into() } else { String::new() }, state, suggested, selected, archived: code == "tr" };
    let mut model = settings::Model {
        onboard: None,
        tab: Tab::Dictation, job: None, queue: Vec::new(), staged: Vec::new(), subtitles: Default::default(), file_langs: vec![("az", false), ("en", true), ("fa", true), ("tr", false)], formats: "srt,txt".into(),
        talk: "rctrl".into(), talk_mode: "tap-hold".into(), allow_remapped: false, capturing_talk: false, panel: "normal".into(), sounds: false, no_period: false, latin_digits: true, voice_commands: true, live_commands: true, say_open: false, say_picking: false, say_in: "fa", say_auto: true, agent_server: false, agents: Vec::new(), keep_ready: 30, out_dir: String::new(), language: "Auto-Detect".into(), language_note: "Auto-Detect picks it sentence by sentence".into(), mixed: true, paragraphs: true, paste: true, enter: false, find_box: true, largest_box: false, paste_note: true, autostart: false,
        languages: vec![
            lang("fa", State::Installed, true, true), lang("en", State::Installed, false, true), lang("tr", State::Installed, false, false),
            lang("ar", State::Loading { done: 13_000_000, total: 31_000_000, speed: 240_000.0, waiting: None, core: false, queued: false }, false, true), lang("de", State::Missing, false, false), lang("zh", State::Missing, false, false),
        ],
        query: String::new(),
        words: Default::default(),
        status: String::new(), hover: Some(settings::Item::Select("en")), flip: None, entered: 1.0,
        data_folder: "C:\\Users\\you\\AppData\\Roaming\\Dictagram".into(),
        mic: "Windows default".into(), silence: "Off".into(), folder: "C:\\Users\\you\\AppData\\Local\\Dictagram\\models".into(),
        space: "Models use 154 MB \u{b7} 27.6 GB free on this drive".into(), keep_history: true, mute: false, keep_clipboard: false, paste_way: "ctrl-v".into(), cancel: "Esc".into(), capturing_cancel: false, again: crate::sys::again_name(0, crate::sys::AGAIN_ARROW), capturing_again: false, keep_audio: 5,
        history: vec![("12-27 14:05".into(), "Can you check why the application feels slow when I speak? It should show every word immediately.".into(), Some(8), true, "a.wav".into()), ("12-27 13:58".into(), fa.into(), None, false, "b".into())],
        packs: [("en-fa.tzf", "English + Persian", State::Missing), ("fa.tzf", "Persian", State::Installed), ("tr-az.tzf", "Turkish + Azerbaijani", State::Installed), ("ar.tzf", "Arabic", State::Loading { done: 13_000_000, total: 31_000_000, speed: 240_000.0, waiting: None, core: false, queued: false }), ("fr-de.tzf", "French + German", State::Partial(9_000_000)), ("ja.tzf", "Japanese", State::Failed("network error: the connection was reset".into())), ("zh.tzf", "Chinese", State::Missing)]
            .into_iter().enumerate().map(|(pack, (file, title, state))| settings::Pack { pack, file, title: title.into(), bytes: 31_300_000, state }).collect(),
    };
    let page = |name: &str, model: &settings::Model, p: &mut Painter, scroll: f32| {
        // let the sliding disc arrive first, as it has by the time anyone looks
        for _ in 0..24 {
            let _ = settings::draw(p, model, 885, 840, 1.5, scroll, false);
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        let _ = settings::draw(p, model, 885, 840, 1.5, scroll, false).0.save_png(dir.join(name));
    };
    model.hover = None;
    page("settings.png", &model, &mut p, 0.0);
    for i in 0..5 {
        settings::SECTION.store(i, std::sync::atomic::Ordering::SeqCst);
        let _ = settings::draw(&mut p, &model, 885, 1500, 1.5, 0.0, false).0.save_png(dir.join(format!("dictation_{i}.png")));
    }
    settings::SECTION.store(0, std::sync::atomic::Ordering::SeqCst);
    let _ = settings::draw(&mut p, &model, 885, 2500, 1.5, 0.0, false).0.save_png(dir.join("dictation_tall.png"));
    // both rows waiting for keys: their notes are the longest
    model.capturing_talk = true;
    let _ = settings::draw(&mut p, &model, 885, 1150, 1.5, 0.0, false).0.save_png(dir.join("dictation_keys.png"));
    model.capturing_talk = false;
    model.talk = "chord:6:32".into();
    let _ = settings::draw(&mut p, &model, 885, 1150, 1.5, 0.0, false).0.save_png(dir.join("dictation_chord.png"));
    model.talk = "rctrl".into();
    model.tab = Tab::Languages;
    *settings::OPEN.lock().unwrap() = "fa";
    page("languages.png", &model, &mut p, 0.0);
    let kept = model.languages.clone();
    model.languages.iter_mut().for_each(|l| (l.state, l.selected, l.archived) = (State::Missing, false, false));
    *settings::OPEN.lock().unwrap() = "";
    let packs = model.packs.clone();
    model.packs.iter_mut().for_each(|x| x.state = State::Missing);
    model.languages.iter_mut().for_each(|l| l.suggested = l.code == "fa" || l.code == "en");
    page("welcome.png", &model, &mut p, 0.0);
    let files: Vec<&'static str> = crate::download::PACKS.iter().map(|x| x.0).collect();
    let mut first = settings::onboard::Onboard::new(&["fa", "en"], &files);
    let all = std::mem::replace(&mut model.packs, files.iter().enumerate().map(|(pack, file)| settings::Pack { pack, file, title: file.trim_end_matches(".tzf").split('-').map(language_name).collect::<Vec<_>>().join(" + "), bytes: crate::download::PACKS[pack].1, state: State::Missing }).collect());
    for step in 0..4u8 {
        first.step = step;
        first.since = std::time::Instant::now() - std::time::Duration::from_millis(3600);
        if step == 2 {
            let i = first.picked[0];
            model.packs[i].state = State::Loading { done: 13_000_000, total: 33_000_000, speed: 90_000.0, waiting: None, core: false, queued: false };
        }
        model.onboard = Some(first.clone());
        let _ = settings::draw(&mut p, &model, 885, 840, 1.5, 0.0, false).0.save_png(dir.join(format!("first-{step}.png")));
    }
    model.onboard = None;
    model.packs = all;
    model.packs = packs;
    model.languages = kept;
    model.tab = Tab::Files;
    model.job = Some(jobs::Job { path: "meeting.mp3".into(), progress: 0.42, text: "This is the live text of the file, appearing while it is transcribed.".into(), state: jobs::JobState::Running, error: String::new(), cues: Vec::new(), saved: String::new(), ends: Vec::new(), files: Vec::new(), dirty: 0, folder: Default::default() });
    model.queue = vec!["interview.mkv".into(), "lecture.mp4".into()];
    page("files.png", &model, &mut p, 0.0);
    let running = (model.job.take(), std::mem::take(&mut model.queue));
    model.staged = vec!["E01 - The End.mkv".into(), "گفتگوی تیم.m4a".into(), "lecture.mp4".into()];
    model.hover = None;
    page("files_ready.png", &model, &mut p, 0.0);
    model.hover = None;
    model.staged.clear();
    (model.job, model.queue) = running;
    model.queue.clear();
    if let Some(j) = model.job.as_mut() {
        (j.state, j.progress, j.saved) = (jobs::JobState::Done, 1.0, ".txt .srt .vtt".into());
        j.cues = vec![(0.0, "این فایل رو push کردم روی GitHub.".into()), (3.0, "هذا التقرير يعتمد على الوثائق.".into()), (6.0, "הדוח מבוסס על המסמכים.".into()), (9.0, "यह रिपोर्ट दस्तावेज़ों पर आधारित है।".into()), (12.0, "এই প্রতিবেদন নথির উপর ভিত্তি করে।".into()), (15.0, "这份报告基于泄露的文件。".into()), (18.0, "この報告は文書に基づいています。".into()), (21.0, "이 보고서는 문서를 바탕으로 합니다.".into()), (24.0, "รายงานนี้อ้างอิงจากเอกสาร".into()), (27.0, "របាយការណ៍នេះផ្អែកលើឯកសារ".into()), (30.0, "ဤအစီရင်ခံစာသည် မှတ်တမ်းများ".into()), (33.0, "Այս զեկույցը հիմնված է։".into()), (36.0, "ეს ანგარიში ეფუძნება.".into()), (39.0, "ይህ ዘገባ የተመሠረተ ነው።".into()), (42.0, "Этот отчёт основан на документах.".into())];
    }
    page("files_done.png", &model, &mut p, 0.0);
    if let Some(j) = model.job.as_mut() { j.dirty = 1; }
        let _ = settings::draw(&mut p, &model, 885, 1500, 1.5, 0.0, false).0.save_png(dir.join("scripts.png"));
    model.tab = Tab::Models;
    model.hover = Some(settings::Item::Row(0));
    page("models.png", &model, &mut p, 0.0);
    model.tab = Tab::History;
    page("history.png", &model, &mut p, 0.0);
    crate::player::open(&model.history[0].4);
    std::thread::sleep(std::time::Duration::from_millis(400));
    page("history-open.png", &model, &mut p, 0.0);
    model.tab = Tab::Dictation;
    model.words = crate::words::Sheet { open: true, list: crate::words::examples().to_vec(), ..Default::default() };
    page("words.png", &model, &mut p, 0.0);
    model.words = Default::default();
    (model.tab, model.say_open) = (settings::Tab::Dictation, true);
    for (name, code) in [("say-fa.png", "fa"), ("say-ja.png", "ja"), ("say-de.png", "de")] {
        model.say_in = code;
        let _ = settings::draw(&mut p, &model, 885, 1500, 1.5, 0.0, false).0.save_png(dir.join(name));
    }
    model.say_picking = true;
    page("say-pick.png", &model, &mut p, 0.0);
    (model.say_open, model.say_picking) = (false, false);
    model.words.draft = Some(crate::words::Draft { fix: true, part: 1, text: ["\u{0622}\u{067e}\u{062f}\u{06cc}\u{062a}".into(), String::new()], ..Default::default() });
    page("words-new.png", &model, &mut p, 0.0);
    model.words = crate::words::Sheet { open: true, ..Default::default() };
    page("words-empty.png", &model, &mut p, 0.0);
    model.words = Default::default();
    model.tab = Tab::About;
    model.entered = 2.4;
    model.hover = None;
    page("about.png", &model, &mut p, 0.0);
    crate::changelog::came_from("0.1.4".into());
    settings::NEWS.store(true, std::sync::atomic::Ordering::SeqCst);
    page("releases.png", &model, &mut p, 0.0);
    page("releases-scrolled.png", &model, &mut p, 700.0);
    settings::NEWS.store(false, std::sync::atomic::Ordering::SeqCst);
    let _ = settings::draw(&mut p, &model, 885, 1600, 1.5, 0.0, false).0.save_png(dir.join("about_tall.png"));

    (model.tab, model.entered, model.hover) = (Tab::Agents, 2.4, None);
    page("agents.png", &model, &mut p, 0.0);
    let _ = settings::draw(&mut p, &model, 885, 1600, 1.5, 0.0, false).0.save_png(dir.join("agents_tall.png"));

    // what one frame of the settings window costs, at the size and scale of a 125% screen
    let mut times = String::new();
    for tab in [Tab::Dictation, Tab::Files, Tab::Languages, Tab::History, Tab::About, Tab::Agents] {
        (model.tab, model.hover) = (tab, None);
        let start = std::time::Instant::now();
        for i in 0..40 {
            model.entered = i as f32 * 0.04;
            std::hint::black_box(settings::draw(&mut p, &model, 737, 700, 1.25, 0.0, false));
        }
        times += &format!("{:?}: {:.1} ms\n", ["Dictation", "Files", "Languages", "", "History", "About", "Agents"][tab as usize], start.elapsed().as_secs_f32() * 1000.0 / 40.0);
    }
    let _ = std::fs::write(dir.join("timing.txt"), times);
}

/// `--promo DIR`: the panel in action, frame by frame at 20 a second, for the README animation.
pub fn promo(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let mut p = Painter::new();
    let (w, h) = (1100u32, 640u32);
    let mut stage = Pixmap::new(w, h).expect("stage");
    for (i, px) in stage.data_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i as u32 % w) as f32, (i as u32 / w) as f32);
        let near = (1.0 - ((x - 550.0).powi(2) / 1.9 + (y - 640.0).powi(2)).sqrt() / 640.0).max(0.0);
        px.copy_from_slice(&[(11.0 + 14.0 * near) as u8, (13.0 + 40.0 * near) as u8, (20.0 + 84.0 * near) as u8, 255]);
    }
    let scenes = [
        ("English", "Hold right control and just speak. Your words appear while you are still talking."),
        ("Persian", "امروز با تیم یه meeting داریم و بعدش این feature جدید رو push می‌کنیم روی GitHub."),
    ];
    let mut frames = Vec::new();
    let mut view = overlay::View { language: "Auto".into(), was: String::new(), swap: 1.0, age: 0.0, copied: false, words: Vec::new(), ms: 0, level: 0.0, paused: false, finishing: false, polishing: false, clock: 0.0, message: String::new(), made: Vec::new(), commands: Vec::new() };
    let start = std::time::Instant::now();
    let mut tick = 0u32;
    let mut shoot = |view: &mut overlay::View, p: &mut Painter| {
        let due = start + std::time::Duration::from_millis(50 * tick as u64);
        std::thread::sleep(due.saturating_duration_since(std::time::Instant::now()));
        let t = tick as f32 * 0.05;
        (view.age, view.clock, view.ms) = (t, t, (t * 1000.0) as u128);
        view.swap = (view.swap + 0.14).min(1.0);
        let (pix, _) = overlay::draw(p, view, 2.0, None);
        let mut frame = stage.clone();
        frame.draw_pixmap((w as i32 - pix.width() as i32) / 2, h as i32 - pix.height() as i32 - 16, pix.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        frames.push(frame);
        tick += 1;
    };
    let voice = |i: u32| ((i as f32 * 0.55).sin().abs() * 0.6 + (i as f32 * 0.19).cos().abs() * 0.4).min(1.0);
    let mut i = 0u32;
    for (language, text) in scenes {
        view.words.clear();
        view.polishing = false;
        for _ in 0..12 {
            view.level = 0.05;
            shoot(&mut view, &mut p);
        }
        view.was = std::mem::replace(&mut view.language, language.into());
        view.swap = 0.0;
        for word in text.split(' ') {
            let n = view.words.len();
            if n >= 2 {
                view.words[n - 2].1 = Kind::Final;
            }
            view.words.push((word.to_string(), Kind::Tail, false));
            for _ in 0..5 {
                i += 1;
                view.level = voice(i);
                shoot(&mut view, &mut p);
            }
        }
        for word in &mut view.words {
            word.1 = Kind::Final;
        }
        view.polishing = true;
        for _ in 0..18 {
            view.level = 0.0;
            shoot(&mut view, &mut p);
        }
        view.polishing = false;
        for _ in 0..22 {
            shoot(&mut view, &mut p);
        }
    }
    for (n, frame) in frames.iter().enumerate() {
        let _ = frame.save_png(dir.join(format!("{n:04}.png")));
    }
}
