//! Every release and what it brought: assets/whatsnew.txt, newest first. A test holds the first
//! one to this build, so no version goes out without saying what it added.
use std::sync::atomic::AtomicU64;
use std::sync::{Mutex, OnceLock};

const TEXT: &str = include_str!("../assets/whatsnew.txt");

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    New,
    Better,
    Fix,
}

pub struct Release {
    pub version: &'static str,
    pub date: &'static str,
    pub title: &'static str,
    /// What kind of change, its name, and a line about it.
    pub items: Vec<(Kind, &'static str, &'static str)>,
}

pub fn releases() -> &'static [Release] {
    static ALL: OnceLock<Vec<Release>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut out: Vec<Release> = Vec::new();
        for line in TEXT.lines() {
            let mut parts = line.split('|');
            let (Some(first), Some(second), Some(third)) = (parts.next(), parts.next(), parts.next()) else { continue };
            if let Some(version) = first.strip_prefix('@') {
                out.push(Release { version, date: second, title: third, items: Vec::new() });
            } else if let Some(r) = out.last_mut() {
                let kind = match first {
                    "fix" => Kind::Fix,
                    "better" => Kind::Better,
                    _ => Kind::New,
                };
                r.items.push((kind, second, third));
            }
        }
        out
    })
}

/// "2026-12-31" as "Dec 31, 2026".
pub fn day(date: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut n = date.split('-').map(|p| p.parse::<usize>().unwrap_or(0));
    match (n.next(), n.next(), n.next()) {
        (Some(y), Some(m @ 1..=12), Some(d)) => format!("{} {d}, {y}", MONTHS[m - 1]),
        _ => date.to_string(),
    }
}

/// The version this PC came from, while its news is unread.
static SINCE: Mutex<String> = Mutex::new(String::new());

/// Releases folded or unfolded by hand, one bit each.
pub static FLIPPED: AtomicU64 = AtomicU64::new(0);

pub fn came_from(version: String) {
    *SINCE.lock().unwrap() = version;
}

pub fn since() -> String {
    SINCE.lock().unwrap().clone()
}

/// How many releases came after `version`: the first that many in the list.
pub fn newer_than(version: &str) -> usize {
    releases().iter().take_while(|r| newer(r.version, version)).count()
}

fn numbers(v: &str) -> Option<[u32; 3]> {
    let mut out = [0; 3];
    let mut parts = v.trim().trim_start_matches('v').split('.');
    for n in &mut out {
        match parts.next() {
            Some(p) => *n = p.parse().ok()?,
            None => break,
        }
    }
    parts.next().is_none().then_some(out)
}

pub fn newer(tag: &str, than: &str) -> bool {
    matches!((numbers(tag), numbers(than)), (Some(a), Some(b)) if a > b)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert!(newer("v0.2.0", "0.1.0") && newer("0.10", "0.9.9") && newer("v1", "0.1.0"));
        assert!(!newer("v0.1.0", "0.1.0") && !newer("v0.0.9", "0.1.0") && !newer("nightly", "0.1.0") && !newer("1.2.3.4", "0.1.0"));
    }

    #[test]
    fn every_build_says_what_it_brought() {
        let all = releases();
        assert_eq!(all[0].version, env!("CARGO_PKG_VERSION"));
        assert!(all.windows(2).all(|w| newer(w[0].version, w[1].version)), "newest first");
        let listed = all.iter().map(|r| 1 + r.items.len()).sum::<usize>();
        assert_eq!(listed, TEXT.lines().filter(|l| !l.trim().is_empty()).count(), "a line was not understood");
        for r in all {
            assert!(!r.items.is_empty() && day(r.date) != r.date, "{}", r.version);
            // a line that does not fit its card is cut off
            assert!(r.items.iter().all(|i| i.1.chars().count() <= 22 && i.2.chars().count() <= 50), "{}", r.version);
        }
    }

    #[test]
    fn a_long_jump_lists_everything_between() {
        assert_eq!(newer_than(env!("CARGO_PKG_VERSION")), 0);
        assert_eq!(newer_than("0.0.1"), releases().len());
        // 0.1.3 was the second release out; 0.1.1 and 0.1.2 never were
        assert_eq!(newer_than("0.1.1"), releases().len() - 1);
        assert_eq!(day("2026-12-09"), "Dec 9, 2026");
    }
}
