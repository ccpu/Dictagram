//! The About page, and behind it every release on one line of time.
use super::*;

impl Page<'_> {
    pub(super) fn about(&mut self, m: &Model) {
        if NEWS.load(std::sync::atomic::Ordering::SeqCst) {
            return self.releases();
        }
        self.hero("about", 128.0, Self::paint_about);
        self.title("Your data");
        let managed = std::env::var_os("DICTAGRAM_DATA").is_some();
        let label = if managed { "Data folder set by DICTAGRAM_DATA" } else { "Data folder" };
        let mut rows = vec![row(label, &m.data_folder, Right::Value("Open".into()), Item::DataFolder)];
        if !managed {
            rows.push(row("Use one folder for everything", "Copies data and models. New exports go here too.", Right::Value("Choose\u{2026}".into()), Item::DataChoose));
        }
        self.group(rows);
        self.news_card();
        self.support();
        self.title("Built on");
        self.tiles(&[
            ("TinyASR models", "Speech recognition by Telegram", Item::Web("https://huggingface.co/TelegramMessenger/TinyASR")),
            ("tinyasr engine", "Rust, by dkaraush, Apache-2.0", Item::Web("https://github.com/dkaraush/tinyasr")),
            ("Telegram for Android", "Icons and type, GPL-2.0+", Item::Web("https://github.com/DrKLO/Telegram")),
            ("Silero VAD", "Speech detection, MIT", Item::Web("https://github.com/snakers4/silero-vad")),
        ]);
        self.title("The Evilenor");
        self.links(&[
            ("Website", "https://the-evilenor.vercel.app"),
            ("GitHub", "https://github.com/Evilenor"),
            ("X", "https://x.com/evilenor0"),
            ("Telegram", "https://t.me/TheEvilenor"),
        ]);
        self.tiles(&[
            ("Source code", "Open source, GPL-3.0", Item::Web("https://github.com/Evilenor/Dictagram")),
        ]);
        let (s, x, w, y) = (self.s, self.x, self.w, self.y);
        self.text("An independent project, not made by or affiliated with Telegram.", x, y, w, 11.5, GREY, false, Some(Align::Center));
        self.y += 24.0 * s;
    }

    /// The app's mark beside its name and what it promises.
    fn paint_about(&mut self, _: &str, a: Area, moment: f32) {
        let (s, [x, y, w, h]) = (self.s, a);
        crate::overlay::slab(&mut self.pix, a, 26.0 * s, [12, 12, 15], true, s);
        crate::glow::draw(&mut self.pix, a, 26.0 * s, s, 1.7 + moment, 0.45, false);
        let logo = crate::mark::draw((76.0 * s).round() as u32);
        let top = (y + (h - logo.height() as f32) / 2.0).round() as i32;
        self.pix.draw_pixmap((x + 24.0 * s).round() as i32, top, logo.as_ref(), &Default::default(), tiny_skia::Transform::identity(), None);
        let (left, room) = (x + 122.0 * s, w - 138.0 * s);
        // `Page::text` hands back the height; the chip has to follow the width
        let named = self.p.text(&mut self.pix, "Dictagram", left, y + 24.0 * s, room, 24.0 * s, WHITE, true, None).0;
        let chip = [left + named + 10.0 * s, y + 31.0 * s, 52.0 * s, 21.0 * s];
        fill(&mut self.pix, chip, 10.5 * s, [255, 255, 255, 24]);
        self.text(env!("CARGO_PKG_VERSION"), chip[0], chip[1] + 2.5 * s, chip[2], 11.5, LINK, true, Some(Align::Center));
        if dictagram::portable().is_some() {
            let beside = [chip[0] + chip[2] + 6.0 * s, chip[1], 62.0 * s, chip[3]];
            fill(&mut self.pix, beside, 10.5 * s, [65, 156, 255, 52]);
            self.text("Portable", beside[0], beside[1] + 2.5 * s, beside[2], 11.5, LINK, true, Some(Align::Center));
        }
        let line = self.fit("Personal build · Built-in updates disabled", room, 13.5);
        self.text(&line, left, y + 63.0 * s, room, 13.5, WHITE, true, None);
        let engine = format!("TinyASR {} · API {}", tinyasr::VERSION, tinyasr::version());
        let line = self.fit(&engine, room, 12.5);
        self.text(&line, left, y + 88.0 * s, room, 12.5, GREY, false, None);
    }

    /// The door to the releases, with a dot while some are unread.
    fn news_card(&mut self) {
        let since = crate::changelog::since();
        let fresh = crate::changelog::newer_than(&since);
        let (s, x, w, y) = (self.s, self.x, self.w, self.y);
        let a = [x, y, w, 72.0 * s];
        self.card(a, 24.0);
        if self.hover == Some(Item::News) { fill(&mut self.pix, a, 30.0 * s, [255, 255, 255, 14]); }
        crate::canvas::face(&mut self.pix, [x + 18.0 * s, y + 16.0 * s, 40.0 * s, 40.0 * s], 20.0 * s, s, 1.0);
        self.p.glyph(&mut self.pix, '\u{E735}', x + 38.0 * s, y + 36.0 * s, 18.0 * s, WHITE);
        let room = w - 130.0 * s;
        self.text("What\u{2019}s new", x + 70.0 * s, y + 15.0 * s, room, 15.0, WHITE, true, None);
        let note = match fresh {
            0 => "Every release since the first one".to_string(),
            1 => format!("1 new release since your {since}"),
            n => format!("{n} new releases since your {since}"),
        };
        let note = self.fit(&note, room, 12.0);
        self.text(&note, x + 70.0 * s, y + 39.0 * s, room, 12.0, if fresh > 0 { LINK } else { GREY }, false, None);
        self.p.glyph(&mut self.pix, '\u{E76C}', x + w - 32.0 * s, y + 36.0 * s, 13.0 * s, GREY);
        self.hits.push((a, Item::News));
        self.y += 86.0 * s;
    }

    fn support(&mut self) {
        let (s, x, w, y) = (self.s, self.x, self.w, self.y);
        self.card([x, y, w, 72.0 * s], 24.0);
        disc(&mut self.pix, x + 38.0 * s, y + 36.0 * s, 20.0 * s, [232, 115, 122, 46]);
        self.p.glyph(&mut self.pix, '\u{EB52}', x + 38.0 * s, y + 36.0 * s, 18.0 * s, RED);
        let room = w - 216.0 * s;
        self.text("Support Dictagram", x + 70.0 * s, y + 15.0 * s, room, 15.0, WHITE, true, None);
        let note = self.fit("Free and open source. Donations help it grow.", room, 12.0);
        self.text(&note, x + 70.0 * s, y + 39.0 * s, room, 12.0, GREY, false, None);
        self.button(x + w - 134.0 * s, y + 19.0 * s, "Donate", LINK, Item::Web("https://the-evilenor.vercel.app/support"));
        self.y += 86.0 * s;
    }

    /// Small cards, two to a row.
    fn tiles(&mut self, list: &[(&str, &str, Item)]) {
        self.heading();
        let (s, x, w) = (self.s, self.x, self.w);
        let each = (w - 10.0 * s) / 2.0;
        for pair in list.chunks(2) {
            let y = self.y;
            for (i, &(name, note, item)) in pair.iter().enumerate() {
                let a = [x + i as f32 * (each + 10.0 * s), y, each, 62.0 * s];
                self.card(a, 16.0);
                if self.hover == Some(item) { fill(&mut self.pix, a, 22.0 * s, [255, 255, 255, 16]); }
                let room = each - 54.0 * s;
                let name = self.fit(name, room, 13.5);
                self.text(&name, a[0] + 18.0 * s, y + 11.0 * s, room, 13.5, WHITE, true, None);
                let note = self.fit(note, room, 11.5);
                self.text(&note, a[0] + 18.0 * s, y + 34.0 * s, room, 11.5, GREY, false, None);
                self.p.glyph(&mut self.pix, '\u{E8A7}', a[0] + each - 24.0 * s, y + 31.0 * s, 12.0 * s, if self.hover == Some(item) { LINK } else { GREY });
                self.hits.push((a, item));
            }
            self.y += 70.0 * s;
        }
        self.y += 6.0 * s;
    }

    /// A row of round-ended buttons that open in the browser.
    fn links(&mut self, links: &[(&str, &'static str)]) {
        self.heading();
        let (s, x, w, y) = (self.s, self.x, self.w, self.y);
        self.card([x, y, w, 58.0 * s], 23.0);
        let n = links.len() as f32;
        let each = (w - 22.0 * s - (n - 1.0) * 8.0 * s) / n;
        for (i, &(name, address)) in links.iter().enumerate() {
            let a = [x + 11.0 * s + i as f32 * (each + 8.0 * s), y + 11.0 * s, each, 36.0 * s];
            let item = Item::Web(address);
            fill(&mut self.pix, a, 18.0 * s, [255, 255, 255, if self.hover == Some(item) { 52 } else { 22 }]);
            self.text(name, a[0], a[1] + 8.0 * s, each, 13.0, WHITE, true, Some(Align::Center));
            self.hits.push((a, item));
        }
        self.y += 68.0 * s;
    }

    /// Every release, newest first; the ones you have not had yet start open.
    fn releases(&mut self) {
        use crate::changelog::{self, Kind};
        const AMBER: Rgba = [236, 170, 80, 255];
        let all = changelog::releases();
        let since = changelog::since();
        let fresh = changelog::newer_than(&since);
        let flipped = changelog::FLIPPED.load(std::sync::atomic::Ordering::SeqCst);
        let (s, x, w, y) = (self.s, self.x, self.w, self.y);
        self.card([x, y, w, 66.0 * s], 22.0);
        let back = [x + 12.0 * s, y + 17.0 * s, 32.0 * s, 32.0 * s];
        fill(&mut self.pix, back, 16.0 * s, [255, 255, 255, if self.hover == Some(Item::News) { 52 } else { 22 }]);
        self.p.glyph(&mut self.pix, '\u{E72B}', back[0] + 16.0 * s, back[1] + 16.0 * s, 12.0 * s, WHITE);
        self.hits.push((back, Item::News));
        let room = w - 170.0 * s;
        self.text("What\u{2019}s new", x + 56.0 * s, y + 11.0 * s, room, 16.0, WHITE, true, None);
        let note = if fresh > 0 { format!("Since your {since}") } else { format!("{} releases so far", all.len()) };
        let note = self.fit(&note, room, 12.0);
        self.text(&note, x + 56.0 * s, y + 37.0 * s, room, 12.0, GREY, false, None);
        let github = Item::Web("https://github.com/Evilenor/Dictagram/releases");
        let a = [x + w - 102.0 * s, y + 18.0 * s, 90.0 * s, 30.0 * s];
        fill(&mut self.pix, a, 15.0 * s, [255, 255, 255, if self.hover == Some(github) { 46 } else { 18 }]);
        self.text("GitHub", a[0], a[1] + 6.0 * s, a[2], 12.0, GREY, true, Some(Align::Center));
        self.hits.push((a, github));
        self.y += 78.0 * s;

        let rail = x + 10.0 * s;
        let bottom = self.pix.height() as f32;
        for (i, r) in all.iter().enumerate() {
            let new = i < fresh;
            let open = (new || (fresh == 0 && i == 0)) != (flipped & (1 << i.min(63)) != 0);
            let head = 60.0 * s;
            let tall = head + if open { r.items.len() as f32 * 42.0 * s + 8.0 * s } else { 0.0 };
            let at = self.y;
            self.y += tall + 10.0 * s;
            if at > bottom || at + tall + 10.0 * s < 0.0 {
                continue;
            }
            // the line of time runs from this release down to the next
            if i + 1 < all.len() {
                fill(&mut self.pix, [rail - s, at + 30.0 * s, 2.0 * s, tall + 10.0 * s], 0.0, [255, 255, 255, 28]);
            }
            if new {
                disc(&mut self.pix, rail, at + 30.0 * s, 10.0 * s, [65, 156, 255, 60]);
            }
            disc(&mut self.pix, rail, at + 30.0 * s, 5.0 * s, if new { BLUE } else { GREY });
            let (cx, cw) = (x + 28.0 * s, w - 28.0 * s);
            self.card([cx, at, cw, tall], 20.0);
            let item = Item::Release(i as u8);
            if self.hover == Some(item) {
                fill(&mut self.pix, [cx, at, cw, head], 20.0 * s, [255, 255, 255, 12]);
            }
            self.hits.push(([cx, at, cw, head], item));
            let wide = self.p.text(&mut self.pix, r.version, cx + 16.0 * s, at + 9.0 * s, cw - 60.0 * s, 15.5 * s, WHITE, true, None).0;
            let mut next = cx + 26.0 * s + wide;
            self.text(&changelog::day(r.date), next, at + 12.0 * s, 100.0 * s, 11.5, GREY, false, None);
            next += 92.0 * s;
            if new && next + 40.0 * s < cx + cw - 36.0 * s {
                fill(&mut self.pix, [next, at + 11.0 * s, 40.0 * s, 19.0 * s], 9.5 * s, [65, 156, 255, 52]);
                self.text("New", next, at + 12.5 * s, 40.0 * s, 11.0, LINK, true, Some(Align::Center));
            }
            let title = self.fit(r.title, cw - 56.0 * s, 12.5);
            self.text(&title, cx + 16.0 * s, at + 33.0 * s, cw - 56.0 * s, 12.5, GREY, false, None);
            self.p.glyph(&mut self.pix, if open { '\u{E70E}' } else { '\u{E70D}' }, cx + cw - 24.0 * s, at + 30.0 * s, 11.0 * s, GREY);
            if !open {
                continue;
            }
            for (n, &(kind, name, about)) in r.items.iter().enumerate() {
                let ry = at + head + n as f32 * 42.0 * s;
                let (tag, c) = match kind {
                    Kind::New => ("New", BLUE),
                    Kind::Better => ("Better", GREEN),
                    Kind::Fix => ("Fixed", AMBER),
                };
                fill(&mut self.pix, [cx + 14.0 * s, ry + 8.0 * s, 50.0 * s, 20.0 * s], 10.0 * s, [c[0], c[1], c[2], 34]);
                self.text(tag, cx + 14.0 * s, ry + 10.0 * s, 50.0 * s, 10.5, c, true, Some(Align::Center));
                let room = cw - 88.0 * s;
                let name = self.fit(name, room, 13.0);
                self.text(&name, cx + 76.0 * s, ry + 1.0 * s, room, 13.0, WHITE, true, None);
                let about = self.fit(about, room, 11.5);
                self.text(&about, cx + 76.0 * s, ry + 20.0 * s, room, 11.5, GREY, false, None);
            }
        }
    }
}
