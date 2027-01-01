//! The dictation panel: Telegram's, laid out from its source and from a recording of it (all in dp).

use std::sync::{LazyLock, Mutex};
use std::time::Instant;

use tiny_skia::{Pixmap, PixmapPaint, Transform};

use dictagram::asr::{Command, Kind};

use crate::canvas::*;
use crate::glow;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Gear, Language, Send, Copy, Pause, Cancel }

pub struct View {
    pub language: String,
    /// The language shown before this one, and how far the change has animated (0..1).
    pub was: String,
    pub swap: f32,
    /// Seconds the panel has been open.
    pub age: f32,
    pub copied: bool,
    pub words: Vec<(String, Kind, bool)>,
    /// Which words a spoken command wrote, and the commands carried out so far (both empty
    /// unless commands are shown live).
    pub made: Vec<bool>,
    pub commands: Vec<Command>,
    pub ms: u128,
    pub level: f32,
    pub paused: bool,
    pub finishing: bool,
    pub polishing: bool,
    /// Seconds since the last state change; drives the animations.
    #[allow(dead_code)]
    pub clock: f32,
    pub message: String,
}

/// What the window will cover: the backdrop, the screen x of its centre and y of its bottom edge.
pub type Behind<'a> = Option<(&'a Backdrop, i32, i32)>;

/// Width of the panel and its height at the tallest, in dp.
pub const WIDTH: f32 = 476.0;
pub const TALLEST: f32 = 312.0;

const LEFT: f32 = 28.0; // room for the glow
const FIELD_WIDE: f32 = 346.0;
const FIELD_TOP: f32 = 52.0;
const LINE: f32 = 22.0;

/// How the panel looks, as chosen in Settings: bits of `VOICE`, `STILL`, `OFF` and `TOP`.
pub static LOOK: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub const VOICE: u8 = 1;
pub const STILL: u8 = 2;
pub const OFF: u8 = 4;
pub const TOP: u8 = 8;

pub fn look(style: &str, top: bool, motion: bool) {
    let bits = match style { "voice" => VOICE, "off" => OFF, _ => 0 } | if top { TOP } else { 0 } | if motion { 0 } else { STILL };
    LOOK.store(bits, std::sync::atomic::Ordering::SeqCst);
}

fn chosen(bit: u8) -> bool {
    LOOK.load(std::sync::atomic::Ordering::SeqCst) & bit != 0
}

/// Transparent room above what is drawn, in dp.
pub fn empty_above() -> f32 {
    if chosen(VOICE) { 68.0 } else { 0.0 }
}

const WHITE: Rgba = [255, 255, 255, 255];
/// Telegram's blue, as on the app icon.
const ACCENT: Rgba = [65, 156, 255, 255];
const GREY: Rgba = [142, 145, 152, 255];
/// What a spoken command wrote.
const GOLD: Rgba = [255, 196, 92, 255];
/// Seconds the note about a command stays.
const NOTED: f32 = 2.2;
const PILL: [u8; 3] = [12, 12, 15];
const BAR: [u8; 3] = [12, 12, 15];
const FIELD: [u8; 3] = [12, 12, 15];
const NOTE: Glass = Glass { tint: [12, 12, 15], body: 0.95, shadow: 0.2 };

struct Word { text: String, born: Instant, pops: bool, sparked: bool, draft: bool, settled: Option<Instant> }

struct Motion { words: Vec<Word>, send: Option<Instant>, height: f32, level: f32, last: Instant, trail: Vec<f32>, stepped: Instant,
    commands: Vec<Command>, noted: Option<(Command, Instant)>,
    /// Where the last words stood (from the text's left and the field's bottom), and those a command took.
    places: Vec<(usize, String, Area)>, ghosts: Vec<(String, Area, Instant)> }

static MOTION: LazyLock<Mutex<Motion>> = LazyLock::new(|| Mutex::new(Motion { words: Vec::new(), send: None, height: 0.0, level: 0.0, last: Instant::now(), trail: Vec::new(), stepped: Instant::now(), commands: Vec::new(), noted: None, places: Vec::new(), ghosts: Vec::new() }));
static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

fn ease_back(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0) - 1.0;
    1.0 + 2.4 * u * u * u + 1.4 * u * u
}

fn blend(a: Rgba, b: Rgba, t: f32) -> Rgba {
    std::array::from_fn(|k| (a[k] as f32 + (b[k] as f32 - a[k] as f32) * t.clamp(0.0, 1.0)) as u8)
}

/// Telegram's flat glass: a soft shadow, a dark fill and a faint rim.
/// A shape is painted once and copied afterwards: with its shadow it is eight fills.
pub(crate) fn slab(pix: &mut Pixmap, a: Area, r: f32, tint: [u8; 3], shadow: bool, s: f32) {
    type Shape = (u32, u32, u32, [u8; 3], bool, u32);
    thread_local!(static SHAPES: std::cell::RefCell<std::collections::HashMap<Shape, Pixmap>> = Default::default());
    let (w, h) = (a[2].round().max(1.0), a[3].round().max(1.0));
    let pad = if shadow { (11.0 * s).ceil() + 1.0 } else { 1.0 };
    SHAPES.with_borrow_mut(|shapes| {
        if shapes.len() > 160 {
            shapes.clear(); // sizes that only lived for one frame of an animation
        }
        let shape = shapes.entry((w as u32, h as u32, r.to_bits(), tint, shadow, s.to_bits())).or_insert_with(|| {
            let mut made = Pixmap::new((w + 2.0 * pad) as u32, (h + 2.0 * pad) as u32).expect("slab size");
            paint_slab(&mut made, [pad, pad, w, h], r, tint, shadow, s);
            made
        });
        crate::canvas::lay(pix, shape, (a[0].round() - pad) as i32, (a[1].round() - pad) as i32);
    });
}

fn paint_slab(pix: &mut Pixmap, a: Area, r: f32, tint: [u8; 3], shadow: bool, s: f32) {
    if shadow {
        for (grow, alpha) in [(9.0, 4), (7.0, 6), (5.0, 8), (3.5, 10), (2.0, 12), (1.0, 14)] {
            let g = grow * s;
            fill(pix, [a[0] - g, a[1] - g + 2.0 * s, a[2] + 2.0 * g, a[3] + 2.0 * g], r + g, [0, 0, 0, alpha]);
        }
    }
    fill(pix, a, r, [tint[0], tint[1], tint[2], 244]);
    let w = s.floor().max(1.0);
    outline(pix, [a[0] + w / 2.0, a[1] + w / 2.0, a[2] - w, a[3] - w], r - w / 2.0, [255, 255, 255, 30], w);
}

/// The chat bubble with two lines on the "Send as text" pill.
fn bubble(pix: &mut Pixmap, x: f32, y: f32, s: f32) {
    let k = |v: f32| v * s;
    ring(pix, x, y, k(7.6), WHITE, k(1.5));
    line(pix, (x - k(5.4), y + k(5.4)), (x - k(7.8), y + k(8.2)), WHITE, k(1.5));
    line(pix, (x - k(3.4), y - k(2.0)), (x + k(3.4), y - k(2.0)), WHITE, k(1.4));
    line(pix, (x - k(3.4), y + k(1.8)), (x + k(1.0), y + k(1.8)), WHITE, k(1.4));
}

/// Draws the panel at scale `s` and returns it with the places that can be clicked.
pub fn draw(p: &mut Painter, v: &View, s: f32, _behind: Behind) -> (Pixmap, Vec<(Area, Hit)>) {
    let k = |x: f32| x * s;
    let now = Instant::now();
    let t = if chosen(STILL) { 0.0 } else { EPOCH.elapsed().as_secs_f32() };
    let voice = chosen(VOICE) && v.message.is_empty();
    let busy = v.polishing || v.finishing;
    let mut motion = MOTION.lock().unwrap_or_else(|e| e.into_inner());
    let m = &mut *motion;
    let dt = now.duration_since(m.last).as_secs_f32();
    m.last = now;

    // the voice, smoothed as Telegram does: quick to rise, slow to fall
    let loud = if v.paused { 0.0 } else if busy { 0.55 } else { v.level.clamp(0.0, 1.0) };
    let tau = if loud > m.level { 0.12 } else { 0.40 };
    m.level += (loud - m.level) * (1.0 - (-dt.min(0.1) / tau).exp());
    let level = m.level;

    // a command just carried out is said once; what it removed lifts off the page
    if v.age < 0.05 {
        (m.noted, m.commands) = (None, Vec::new());
        m.ghosts.clear();
    }
    let count = |list: &[Command], said: &str| list.iter().filter(|c| c.said == said).count();
    if let Some(command) = v.commands.iter().rev().find(|c| count(&v.commands, c.said) > count(&m.commands, c.said)) {
        if !command.removed.is_empty() {
            let kept = m.words.iter().zip(&v.words).take_while(|(was, is)| was.text == is.0).count();
            m.ghosts = m.places.iter()
                .filter(|(i, word, _)| *i >= kept && command.removed.split_whitespace().any(|r| r == word.as_str()))
                .take(8)
                .map(|(_, word, at)| (word.clone(), *at, now))
                .collect();
        }
        m.noted = Some((command.clone(), now));
    }
    m.commands.clone_from(&v.commands);
    let noting = m.noted.as_ref().map_or(0.0, |(_, at)| {
        let age = at.elapsed().as_secs_f32();
        ease_out(age / 0.18).min(ease_out((NOTED - age) / 0.3))
    });

    // new words form one after another; a revised word only turns blue again
    if v.words.is_empty() { m.words.clear(); }
    m.words.truncate(v.words.len());
    let mut wait = 0.0f32;
    for (i, (text, kind, _)) in v.words.iter().enumerate() {
        let draft = matches!(kind, Kind::Tail);
        if i >= m.words.len() {
            let born = now + std::time::Duration::from_secs_f32(wait);
            wait = (wait + 0.022 * text.chars().count() as f32).min(0.9);
            m.words.push(Word { text: text.clone(), born, pops: true, sparked: false, draft, settled: None });
            continue;
        }
        let w = &mut m.words[i];
        if w.text != *text {
            (w.text, w.born, w.pops) = (text.clone(), now, false);
        }
        if w.draft && !draft { w.settled = Some(now); }
        w.draft = draft;
    }

    // what the field says, and how each run of it looks
    let mut spans: Vec<(String, Rgba)> = Vec::new();
    let mut looks: Vec<(Rgba, f32)> = Vec::new();
    if !v.message.is_empty() {
        spans.push((v.message.clone(), WHITE));
        looks.push(([255, 170, 150, 255], 1.0));
    } else if v.words.is_empty() {
        let hint = if v.paused { "Paused" } else if v.finishing { "Writing\u{2026}" } else { "Listening\u{2026}" };
        spans.push((hint.to_string(), WHITE));
        looks.push((GREY, 1.0));
    } else {
        for (i, ((word, _, join), w)) in v.words.iter().zip(&m.words).enumerate() {
            let space = if i > 0 && !join { " " } else { "" };
            spans.push((format!("{space}{word}"), WHITE));
            let age = now.checked_duration_since(w.born).map(|d| d.as_secs_f32());
            let (mut colour, mut size) = (ACCENT, 1.0);
            match age {
                None => colour[3] = 0,
                Some(age) => {
                    let made = v.made.get(i) == Some(&true);
                    colour = if made { blend(GOLD, WHITE, ease_in_out((age - 0.9) / 0.9)) } else { blend(ACCENT, WHITE, ease_in_out((age - 0.45) / 0.75)) };
                    let mut alpha = if w.pops { ease_out(age / 0.2) } else { 1.0 };
                    if w.draft {
                        alpha *= 0.5;
                    } else if let Some(at) = w.settled {
                        alpha *= 0.5 + 0.5 * ease_in_out(at.elapsed().as_secs_f32() / 0.3);
                    }
                    colour[3] = (255.0 * alpha) as u8;
                    if w.pops && age < 0.32 { size = 0.6 + 0.4 * ease_back(age / 0.32); }
                    // a mark you asked for lands large
                    if made && age < 0.45 { size = 1.0 + 0.9 * (1.0 - ease_out(age / 0.45)); }
                }
            }
            looks.push((colour, size));
        }
        if !v.finishing {
            let on = (v.ms / 500) % 2 == 0;
            spans.push(("|".to_string(), WHITE));
            looks.push((if on { ACCENT } else { BLANK }, 1.0));
        }
    }
    let text = p.lines(&spans, k(18.0), k(LINE), k(FIELD_WIDE - 34.0));

    // the field grows and shrinks smoothly
    let target = (text.height + k(22.0)).clamp(k(44.0), k(22.0 + 6.0 * LINE));
    if m.height <= 0.0 || v.age < 0.05 { m.height = target; }
    m.height += (target - m.height) * (1.0 - (-dt / 0.06).exp());
    let box_h = m.height.round();
    let box_y = k(FIELD_TOP);
    let mid = box_y + box_h + k(30.0);
    let height = mid + k(74.0);
    let mut pix = Pixmap::new(k(WIDTH) as u32, height.ceil() as u32).expect("panel size");
    let mut hits = Vec::new();
    let left = k(LEFT);
    let cy = box_y - k(26.0);

    // the field and its light
    let field = [left.round(), box_y.round(), k(FIELD_WIDE).round(), box_h];
    slab(&mut pix, field, k(22.0), FIELD, false, s);
    glow::draw(&mut pix, field, k(22.0), s, t, level, busy);

    if voice {
        pix.fill(tiny_skia::Color::TRANSPARENT); // the field and its light stay away
    }

    // bottom bar: cancel, the red dot, the time, then the voice as a trail of dots
    slab(&mut pix, [left, mid - k(22.0), k(392.0), k(44.0)], k(22.0), BAR, true, s);
    let cx = left + k(23.0);
    disc(&mut pix, cx, mid, k(15.0), [255, 255, 255, 20]);
    for side in [-1.0f32, 1.0] {
        line(&mut pix, (cx - k(4.5), mid - k(4.5) * side), (cx + k(4.5), mid + k(4.5) * side), GREY, k(1.8));
    }
    hits.push(([cx - k(18.0), mid - k(18.0), k(36.0), k(36.0)], Hit::Cancel));
    let pulse = if v.paused { 1.0 } else { 0.62 + 0.38 * (t * 3.6).cos() };
    disc(&mut pix, left + k(52.0), mid, k(4.5), [229, 78, 70, (255.0 * pulse) as u8]);
    let timer = format!("{}:{:02},{}", v.ms / 60_000, v.ms / 1000 % 60, v.ms / 100 % 10);
    p.text(&mut pix, &timer, left + k(64.0), mid - k(12.0), k(70.0), k(16.0), WHITE, true, None);

    // Dictator's dot scope: the newest sound enters on the right and drifts left
    const DOTS: usize = 54;
    if v.age < 0.05 { m.trail.clear(); }
    if !v.paused && !busy && now.duration_since(m.stepped).as_secs_f32() >= 0.045 {
        m.stepped = now;
        m.trail.push(v.level.clamp(0.0, 1.0).sqrt());
        if m.trail.len() > DOTS { m.trail.remove(0); }
    }
    for i in 0..DOTS {
        let heard = (i + m.trail.len()).checked_sub(DOTS).map_or(0.0, |j| m.trail[j]);
        let n = i as f32 / (DOTS - 1) as f32;
        let hue = if n < 0.5 { blend([84, 214, 236, 255], [88, 168, 243, 255], n * 2.0) } else { blend([88, 168, 243, 255], [162, 124, 255, 255], n * 2.0 - 1.0) };
        for j in -4i32..=4 {
            let lit = j == 0 || j.abs() as f32 <= heard * 4.4;
            // the voice steps back while the note about a command is up
            let dim = 1.0 - 0.95 * noting;
            let c = if lit { [hue[0], hue[1], hue[2], ((90.0 + 165.0 * n) * dim) as u8] } else { [255, 255, 255, (14.0 * dim) as u8] };
            disc(&mut pix, left + k(134.0 + 3.45 * i as f32), mid + k(3.2 * j as f32), k(1.15), c);
        }
    }

    if let Some((command, _)) = m.noted.as_ref().filter(|_| noting > 0.0) {
        note_command(p, &mut pix, command, noting, left + k(226.0), mid + k(7.0) * (1.0 - noting), s);
    }

    if !voice {
    // the words, with a few sparks where each one starts to form
    let (text_x, text_y) = (left + k(17.0), box_y + box_h - k(11.0) - text.height);
    if !v.words.is_empty() {
        for (i, w) in m.words.iter_mut().enumerate() {
            if w.sparked || now < w.born { continue; }
            w.sparked = true;
            if let Some([wx, wy, ww, wh]) = Painter::place(&text, i).filter(|_| w.pops) {
                glow::word(field, [text_x + wx, text_y + wy, ww, wh], level, s);
            }
        }
    }
    glow::sparks(&mut pix, field, k(22.0), level, s);
    // the accurate pass: blue and violet drift through the letters
    let band = k(150.0);
    let (near, far) = (blend(WHITE, [91, 140, 255, 255], 0.6), blend(WHITE, [162, 124, 255, 255], 0.6));
    let shimmer = busy && !v.words.is_empty();
    let paint = |i: usize, x: f32| {
        let (colour, _) = looks[i];
        if !shimmer || colour == BLANK { return colour; }
        let mut u = ((x - t * k(190.0)) / band).rem_euclid(2.0);
        if u > 1.0 { u = 2.0 - u; }
        let mut c = if u < 0.3 {
            blend(WHITE, near, u / 0.3)
        } else if u < 0.7 {
            blend(near, far, (u - 0.3) / 0.4)
        } else {
            blend(far, WHITE, (u - 0.7) / 0.3)
        };
        c[3] = colour[3];
        c
    };
    p.put_fx(&mut pix, &text, text_x, text_y, box_y + k(3.0), box_y + box_h - k(3.0), &paint, &|i| looks[i].1);

    // only the last words can be taken back by a command, so only theirs are remembered
    m.places.clear();
    if !v.made.is_empty() && v.message.is_empty() {
        let floor = box_y + box_h;
        for (i, (word, ..)) in v.words.iter().enumerate().skip(v.words.len().saturating_sub(24)) {
            if let Some([x, y, w, h]) = Painter::place(&text, i) {
                m.places.push((i, word.clone(), [x, text_y + y - floor, w, h]));
            }
        }
    }
    m.ghosts.retain(|g| g.2.elapsed().as_secs_f32() < 0.8);
    for (word, [x, y, w, h], at) in &m.ghosts {
        let age = at.elapsed().as_secs_f32() / 0.8;
        let red = [255, 112, 102, (255.0 * (1.0 - ease_in_out(age))) as u8];
        let (x, y) = (text_x + x, box_y + box_h + y - k(16.0) * ease_out(age));
        let block = p.lines(&[(word.clone(), WHITE)], k(18.0), k(LINE), k(FIELD_WIDE - 34.0));
        // right-to-left words sit against the far side of their block
        let own = Painter::place(&block, 0).map_or(0.0, |a| a[0]);
        p.put_fx(&mut pix, &block, x - own, y, box_y + k(3.0), box_y + box_h - k(3.0), &|_, _| red, &|_| 1.0);
        if y > box_y && y + h < box_y + box_h {
            line(&mut pix, (x, y + h * 0.56), (x + w, y + h * 0.56), red, k(1.5));
        }
    }

    // gear
    let gx = left + k(20.0);
    let gear = [gx - k(18.0), cy - k(18.0), k(36.0), k(36.0)];
    slab(&mut pix, gear, k(18.0), PILL, true, s);
    stamp(&mut pix, include_bytes!("../assets/telegram/settings.png"), gx, cy, k(22.0), WHITE);
    hits.push((gear, Hit::Gear));

    // language pill: globe, name, chevron; a new language rolls in from below
    let swap = ease_out(v.swap);
    let shade = |name: &str, a: f32| {
        let dim = if name.ends_with('\u{2026}') { 128.0 } else { 255.0 };
        [255, 255, 255, (dim * a.clamp(0.0, 1.0)) as u8]
    };
    let new = p.rich(&[(v.language.clone(), shade(&v.language, swap))], k(15.0), k(220.0), true, None);
    let old = p.rich(&[(v.was.clone(), shade(&v.was, 1.0 - swap))], k(15.0), k(220.0), true, None);
    let label_w = if v.was.is_empty() { new.width } else { old.width + (new.width - old.width) * swap };
    let pill = [left + k(46.0), cy - k(18.0), label_w + k(65.0), k(36.0)];
    slab(&mut pix, pill, k(18.0), PILL, true, s);
    stamp(&mut pix, include_bytes!("../assets/telegram/globe.png"), pill[0] + k(21.0), cy, k(19.0), WHITE);
    let (clip_top, clip_bottom) = (pill[1] + k(4.0), pill[1] + pill[3] - k(4.0));
    let label_y = cy - new.height / 2.0;
    let fade_in = shade(&v.language, (swap - 0.2) / 0.8);
    p.put_fx(&mut pix, &new, pill[0] + k(36.0), label_y + k(11.0) * (1.0 - swap), clip_top, clip_bottom, &|_, _| fade_in, &|_| 1.0);
    if v.swap < 1.0 && !v.was.is_empty() {
        let fade_out = shade(&v.was, 1.0 - swap * 1.8);
        // never above the resting line, so the scrolled-text fade stays out of it
        p.put_fx(&mut pix, &old, pill[0] + k(36.0), label_y - k(11.0) * swap, clip_top.min(label_y - k(11.0)), clip_bottom, &|_, _| fade_out, &|_| 1.0);
    }
    let ax = pill[0] + pill[2] - k(18.0);
    line(&mut pix, (ax - k(4.5), cy + k(2.0)), (ax, cy - k(2.5)), WHITE, k(1.7));
    line(&mut pix, (ax, cy - k(2.5)), (ax + k(4.5), cy + k(2.0)), WHITE, k(1.7));
    hits.push((pill, Hit::Language));

    // "Send" as text springs in with the first words, with our copy button beside it
    if v.words.is_empty() || v.finishing {
        m.send = None;
    } else {
        let born = *m.send.get_or_insert(now);
        let at = born.elapsed().as_secs_f32();
        let grow = 0.6 + 0.4 * ease_back(at / 0.28);
        let margin = k(10.0);
        let send = [pill[0] + pill[2] + k(8.0), cy - k(18.0), k(92.0), k(36.0)];
        let copy = [send[0] + send[2] + k(8.0), cy - k(18.0), k(36.0), k(36.0)];
        let whole = copy[0] + copy[2] - send[0];
        let mut row = Pixmap::new((whole + 2.0 * margin) as u32, (k(36.0) + 2.0 * margin) as u32).expect("pill row");
        let (mx, my) = (margin, margin + k(18.0));
        slab(&mut row, [mx, margin, send[2], send[3]], k(18.0), PILL, true, s);
        bubble(&mut row, mx + k(22.0), my, s);
        p.text(&mut row, "Send", mx + k(38.0), my - k(11.5), k(60.0), k(15.0), WHITE, true, None);
        let cx = mx + copy[0] - send[0] + k(18.0);
        slab(&mut row, [cx - k(18.0), margin, k(36.0), k(36.0)], k(18.0), PILL, true, s);
        if v.copied {
            let green = [70, 215, 120, 255];
            line(&mut row, (cx - k(6.0), my), (cx - k(2.0), my + k(4.0)), green, k(2.0));
            line(&mut row, (cx - k(2.0), my + k(4.0)), (cx + k(6.0), my - k(4.0)), green, k(2.0));
        } else {
            stamp(&mut row, include_bytes!("../assets/telegram/copy.png"), cx, my, k(19.0), WHITE);
        }
        let look = PixmapPaint { opacity: ease_out(at / 0.18), quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
        let (px, py) = (send[0] - margin, send[1] - margin);
        let at_row = Transform::from_row(grow, 0.0, 0.0, grow, px * grow + send[0] * (1.0 - grow), py * grow + cy * (1.0 - grow));
        pix.draw_pixmap(0, 0, row.as_ref(), &look, at_row, None);
        hits.push((send, Hit::Send));
        hits.push((copy, Hit::Copy));
    }

    // pause sits a fixed step above the field's bottom
    let (px, py) = (left + k(374.0), box_y + box_h - k(48.0));
    let pause = [px - k(18.0), py - k(18.0), k(36.0), k(36.0)];
    slab(&mut pix, pause, k(18.0), PILL, true, s);
    let dim = [205, 208, 214, 255];
    if v.paused {
        polygon(&mut pix, &[(px - k(4.0), py - k(7.0)), (px + k(7.0), py), (px - k(4.0), py + k(7.0))], dim);
    } else {
        fill(&mut pix, [px - k(5.5), py - k(6.5), k(4.0), k(13.0)], k(1.5), dim);
        fill(&mut pix, [px + k(1.5), py - k(6.5), k(4.0), k(13.0)], k(1.5), dim);
    }
    hits.push((pause, Hit::Pause));

    }

    // the send button: two soft blobs ripple round it, wider and wilder the louder the voice
    let bx = left + k(374.0);
    for (base, grow, wave, turn, alpha) in [(37.0, 10.0, 6.0, 1.0f32, 42), (34.5, 5.0, 3.5, -1.4, 84)] {
        let rim: Vec<(f32, f32)> = (0..90).map(|i| {
            let a = i as f32 / 90.0 * std::f32::consts::TAU;
            let w = 0.55 * (3.0 * a + t * 2.6 * turn).sin() + 0.3 * (5.0 * a - t * 3.7 * turn).sin() + 0.15 * (2.0 * a + t * 1.3).sin();
            let r = k(base + grow * level + w * (0.7 + wave * level));
            (bx + r * a.cos(), mid + r * a.sin())
        }).collect();
        polygon(&mut pix, &rim, [ACCENT[0], ACCENT[1], ACCENT[2], alpha]);
    }
    crate::mark::button(&mut pix, bx, mid, k(32.0 + 3.0 * level), level, t);
    hits.push(([bx - k(36.0), mid - k(36.0), k(72.0), k(72.0)], Hit::Send));

    let open = if chosen(STILL) { 1.0 } else { (0.2 + v.age / 0.18).min(1.0) }; // the panel fades in
    if open < 1.0 { for b in pix.data_mut() { *b = (*b as f32 * open) as u8; } }
    (pix, hits)
}

/// What a spoken command just did: its mark, the words that asked for it, and what it removed.
#[allow(clippy::too_many_arguments)]
fn note_command(p: &mut Painter, pix: &mut Pixmap, c: &Command, alpha: f32, centre: f32, y: f32, s: f32) {
    let k = |x: f32| x * s;
    let fade = |v: f32| (v * alpha) as u8;
    let said = p.rich(&[(c.said.to_string(), WHITE)], k(13.5), k(320.0), true, None);
    let mut gone: String = c.removed.split_whitespace().collect::<Vec<_>>().join(" ");
    if gone.chars().count() > 12 {
        gone = gone.chars().take(11).chain(['\u{2026}']).collect();
    }
    let gone = (!gone.is_empty()).then(|| p.rich(&[(gone, WHITE)], k(13.0), k(320.0), false, None));
    let extent = |b: &Block| Painter::place(b, 0).map_or((0.0, b.width), |a| (a[0], a[2]));
    let (said_at, said_w) = extent(&said);
    let gone_w = gone.as_ref().map(|b| extent(b).1 + k(8.0)).filter(|w| k(44.0) + said_w + w <= k(194.0));
    let wide = k(44.0) + said_w + gone_w.unwrap_or(0.0);
    let x = (centre - wide / 2.0).round();
    fill(pix, [x, y - k(14.0), wide, k(28.0)], k(14.0), [255, 255, 255, fade(22.0)]);
    let cx = x + k(15.0);
    disc(pix, cx, y, k(10.5), [GOLD[0], GOLD[1], GOLD[2], fade(255.0)]);
    let bottom = pix.height() as f32;
    let mark = p.rich(&[(c.got.to_string(), WHITE)], k(15.0), k(60.0), true, None);
    let (mark_at, mark_w) = extent(&mark);
    // full stops and commas sit on the baseline: lift them to the middle of the coin
    let lift = if matches!(c.got, "." | "," | "\u{60C}") { k(4.0) } else { 0.0 };
    let ink = [28, 20, 4, fade(255.0)];
    p.put_fx(pix, &mark, cx - mark_w / 2.0 - mark_at, y - mark.height / 2.0 - lift, 0.0, bottom, &|_, _| ink, &|_| 1.0);
    let white = [255, 255, 255, fade(255.0)];
    p.put_fx(pix, &said, x + k(32.0) - said_at, y - said.height / 2.0, 0.0, bottom, &|_, _| white, &|_| 1.0);
    if let (Some(block), Some(w)) = (gone, gone_w) {
        let red = [255, 128, 118, fade(230.0)];
        let gx = x + k(32.0) + said_w + k(8.0);
        p.put_fx(pix, &block, gx - extent(&block).0, y - block.height / 2.0, 0.0, bottom, &|_, _| red, &|_| 1.0);
        line(pix, (gx, y + k(1.0)), (gx + w - k(8.0), y + k(1.0)), red, k(1.2));
    }
}

/// The small note that says where the text went.
pub fn toast(p: &mut Painter, message: &str, s: f32, behind: Behind) -> Pixmap {
    let k = |x: f32| x * s;
    let mut text = p.rich(&[(message.to_string(), WHITE)], k(13.5), k(420.0), true, None);
    let body = [k(14.0), k(12.0), text.width + k(58.0), k(40.0)];
    let mut pix = Pixmap::new((body[2] + k(28.0)).ceil() as u32, k(68.0) as u32).expect("toast size");
    let seen = behind.map(|(b, centre, bottom)| (b, (centre - pix.width() as i32 / 2) as f32, (bottom - pix.height() as i32) as f32));
    glass(&mut pix, seen, body, k(20.0), &NOTE, s);
    let (cx, cy) = (body[0] + k(21.0), body[1] + k(20.0));
    disc(&mut pix, cx, cy, k(10.0), [52, 199, 89, 255]);
    line(&mut pix, (cx - k(4.5), cy), (cx - k(1.2), cy + k(3.2)), WHITE, k(1.8));
    line(&mut pix, (cx - k(1.2), cy + k(3.2)), (cx + k(4.8), cy - k(3.2)), WHITE, k(1.8));
    let (x, y, bottom) = (body[0] + k(40.0), cy - text.height / 2.0, pix.height() as f32);
    p.put(&mut pix, &mut text, x, y, 0.0, bottom);
    pix
}
