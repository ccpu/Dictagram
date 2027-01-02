//! Where the words go. When the keyboard is not in a text box of the window in front,
//! its text box is found through UI Automation and given the keyboard.

use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SysFreeString, SysStringLen};
use windows_sys::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, INPUT, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, SendInput};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GA_ROOT, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, PostMessageW, SetCursorPos, SetWindowLongPtrW, WS_EX_TRANSPARENT, WindowFromPoint};
use windows_sys::core::GUID;

type Obj = *mut core::ffi::c_void;

const EDIT: i32 = 50004;
const DOCUMENT: i32 = 50030;

/// The n-th method of a COM interface.
unsafe fn method<T>(object: Obj, n: usize) -> T {
    unsafe { std::mem::transmute_copy(&*(*(object as *const *const usize)).add(n)) }
}

/// A COM object that is let go of when it goes out of scope.
struct Com(Obj);

impl Drop for Com {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { method::<unsafe extern "system" fn(Obj) -> u32>(self.0, 2)(self.0) };
        }
    }
}

unsafe fn object(of: Obj, n: usize) -> Com {
    let mut out = null_mut();
    unsafe { method::<unsafe extern "system" fn(Obj, *mut Obj) -> i32>(of, n)(of, &mut out) };
    Com(out)
}

unsafe fn number(of: Obj, n: usize) -> i32 {
    let mut out = 0;
    unsafe { method::<unsafe extern "system" fn(Obj, *mut i32) -> i32>(of, n)(of, &mut out) };
    out
}

unsafe fn string(of: Obj, n: usize) -> String {
    let mut out: *const u16 = null();
    unsafe {
        method::<unsafe extern "system" fn(Obj, *mut *const u16) -> i32>(of, n)(of, &mut out);
        if out.is_null() {
            return String::new();
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(out, SysStringLen(out) as usize));
        SysFreeString(out);
        text
    }
}

/// Whether the element's value is locked; None when it has no value to ask about.
unsafe fn read_only(element: Obj) -> Option<bool> {
    let mut value = null_mut();
    unsafe { method::<unsafe extern "system" fn(Obj, i32, *mut Obj) -> i32>(element, 16)(element, 10002, &mut value) };
    let value = Com(value);
    (!value.0.is_null()).then(|| unsafe { number(value.0, 5) != 0 })
}

fn pressable(kind: i32) -> bool {
    matches!(kind, 50000 | 50002 | 50005..=50008 | 50012..=50015 | 50018 | 50019 | 50023 | 50024 | 50031)
}

unsafe fn pattern(element: Obj, id: i32) -> Com {
    let mut out = null_mut();
    unsafe { method::<unsafe extern "system" fn(Obj, i32, *mut Obj) -> i32>(element, 16)(element, id, &mut out) };
    Com(out)
}

/// What a box holds; None when it will not say, or holds too much to compare.
unsafe fn text_of(element: Obj) -> Option<String> {
    const MOST: usize = 20_000;
    unsafe {
        let all = pattern(element, 10014); // TextPattern
        let text = if all.0.is_null() {
            let value = pattern(element, 10002); // ValuePattern
            if value.0.is_null() {
                return None;
            }
            string(value.0, 4)
        } else {
            let range = object(all.0, 7); // DocumentRange
            if range.0.is_null() {
                return None;
            }
            let mut out: *const u16 = null();
            method::<unsafe extern "system" fn(Obj, i32, *mut *const u16) -> i32>(range.0, 12)(range.0, MOST as i32, &mut out);
            if out.is_null() {
                return None;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(out, SysStringLen(out) as usize));
            SysFreeString(out);
            text
        };
        (text.encode_utf16().count() < MOST).then_some(text)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Typing,
    Elsewhere,
    Unsure,
}

unsafe fn focus_of(uia: Obj) -> Focus {
    unsafe {
        let element = object(uia, 8); // GetFocusedElement
        if element.0.is_null() {
            return Focus::Unsure;
        }
        match number(element.0, 21) {
            // buttons, links, lists, trees, tabs, sliders and the like
            kind if pressable(kind) => Focus::Elsewhere,
            // a page you are only reading says so
            DOCUMENT if read_only(element.0) == Some(true) => Focus::Elsewhere,
            EDIT | DOCUMENT => Focus::Typing,
            _ if read_only(element.0) == Some(false) => Focus::Typing,
            _ => Focus::Unsure,
        }
    }
}

/// Whether to move the keyboard to a text box, and which one to take when there are several.
#[derive(Clone, Copy, PartialEq)]
pub enum Seek {
    Off,
    Lowest,
    Largest,
}

/// A VARIANT holding a whole number.
#[repr(C)]
struct Variant {
    kind: u16,
    reserved: [u16; 3],
    value: i64,
    more: i64,
}

unsafe fn of_type(uia: Obj, control: i32) -> Com {
    let value = Variant { kind: 3, reserved: [0; 3], value: control as i64, more: 0 };
    let mut out = null_mut();
    unsafe { method::<unsafe extern "system" fn(Obj, i32, Variant, *mut Obj) -> i32>(uia, 23)(uia, 30003, value, &mut out) };
    Com(out)
}

#[cfg_attr(not(test), allow(dead_code))]
struct Field {
    element: Com,
    kind: i32,
    name: String,
    /// What it is chosen by: how low it sits and how big it is, in the order asked for.
    rank: (i64, i64),
    rect: RECT,
}

/// The box in `window` a message would be written in: the lowest one, which is where message
/// boxes sit. Search boxes are left alone, so dictated words never start a search.
unsafe fn find(uia: Obj, window: HWND, seek: Seek) -> Option<Field> {
    // File Explorer has only its address and search bars, and words do not belong in either
    if class_of(window) == "CabinetWClass" {
        return None;
    }
    unsafe {
        let mut root = null_mut();
        method::<unsafe extern "system" fn(Obj, HWND, *mut Obj) -> i32>(uia, 6)(uia, window, &mut root);
        let root = Com(root);
        let (edit, document) = (of_type(uia, EDIT), of_type(uia, DOCUMENT));
        if root.0.is_null() || edit.0.is_null() || document.0.is_null() {
            return None;
        }
        let mut either = null_mut();
        method::<unsafe extern "system" fn(Obj, Obj, Obj, *mut Obj) -> i32>(uia, 28)(uia, edit.0, document.0, &mut either);
        let either = Com(either);
        if either.0.is_null() {
            return None;
        }
        let mut list = null_mut();
        method::<unsafe extern "system" fn(Obj, i32, Obj, *mut Obj) -> i32>(root.0, 6)(root.0, 4, either.0, &mut list);
        let list = Com(list);
        if list.0.is_null() {
            return None;
        }
        let mut frame: RECT = std::mem::zeroed();
        GetWindowRect(window, &mut frame);
        let mut best: Option<Field> = None;
        let count = number(list.0, 3);
        for i in (count.saturating_sub(400).max(0)..count).rev() {
            let mut element = null_mut();
            method::<unsafe extern "system" fn(Obj, i32, *mut Obj) -> i32>(list.0, 4)(list.0, i, &mut element);
            let element = Com(element);
            let e = element.0;
            if e.is_null() {
                continue;
            }
            let mut r: RECT = std::mem::zeroed();
            method::<unsafe extern "system" fn(Obj, *mut RECT) -> i32>(e, 43)(e, &mut r);
            let (w, h) = (r.right.min(frame.right) - r.left.max(frame.left), r.bottom.min(frame.bottom) - r.top.max(frame.top));
            let (low, area) = (r.bottom as i64, w as i64 * h as i64);
            let rank = if seek == Seek::Largest { (area, low) } else { (low, area) };
            if w < 200 || h < 12 || best.as_ref().is_some_and(|b| rank <= b.rank) {
                continue;
            }
            // it can take the keyboard, is switched on and on the screen, and is not a password or locked
            if number(e, 27) == 0 || number(e, 28) == 0 || number(e, 38) != 0 || number(e, 35) != 0 || read_only(e) == Some(true) {
                continue;
            }
            // the browser's address bar is not where a message goes
            if string(e, 30) == "OmniboxViewViews" || string(e, 29) == "urlbar-input" {
                continue;
            }
            let (kind, name) = (number(e, 21), string(e, 23));
            let lower = name.to_lowercase();
            if lower.contains("search") || lower.contains("جستجو") {
                continue;
            }
            best = Some(Field { element, kind, name, rank, rect: r });
        }
        best
    }
}

fn with_uia(work: impl FnOnce(Obj)) {
    const CLASS: GUID = GUID::from_u128(0xff48dba4_60ef_4201_aa87_54103eef594e);
    const IFACE: GUID = GUID::from_u128(0x30cbe57d_d9d0_452a_ab13_7ac5ac4825ee);
    unsafe {
        CoInitializeEx(null(), COINIT_MULTITHREADED as u32);
        {
            let mut uia = null_mut();
            if CoCreateInstance(&CLASS, null_mut(), CLSCTX_INPROC_SERVER, &IFACE, &mut uia) >= 0 {
                let uia = Com(uia);
                work(uia.0);
            }
        }
        CoUninitialize();
    }
}

fn class_of(window: HWND) -> String {
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) }.max(0) as usize;
    String::from_utf16_lossy(&name[..n])
}

/// Native editors (including Notepad) can take the whole selection replacement at once.
/// Only fall back to keystrokes when no edit message was sent. A timeout can still land.
pub fn insert_at_caret(window: HWND, text: &str) -> Option<bool> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GUITHREADINFO, GetGUIThreadInfo};
    let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    if unsafe { GetGUIThreadInfo(0, &mut info) } == 0 || info.hwndFocus.is_null() {
        return None;
    }
    if info.hwndActive != window || unsafe { GetAncestor(info.hwndFocus, GA_ROOT) } != window {
        return Some(false);
    }
    replace_selection(info.hwndFocus, text)
}

fn replace_selection(edit: HWND, text: &str) -> Option<bool> {
    use windows_sys::Win32::UI::Controls::EM_REPLACESEL;
    use windows_sys::Win32::UI::WindowsAndMessaging::{ES_READONLY, GWL_STYLE, SMTO_ABORTIFHUNG, SMTO_BLOCK, SendMessageTimeoutW};
    if !matches!(class_of(edit).as_str(), "Edit" | "RichEdit20W" | "RICHEDIT50W" | "RichEditD2DPT") {
        return None;
    }
    if unsafe { GetWindowLongPtrW(edit, GWL_STYLE) } as i32 & ES_READONLY != 0 {
        return Some(false);
    }
    let words = crate::sys::wide(&text.replace('\r', "").replace('\n', "\r\n"));
    // TRUE keeps the replacement undoable. The timeout result reports delivery, not the edit's reply.
    Some(unsafe {
        SendMessageTimeoutW(edit, EM_REPLACESEL, 1, words.as_ptr() as isize, SMTO_ABORTIFHUNG | SMTO_BLOCK, 1000, null_mut()) != 0
    })
}

/// The desktop or the taskbar has the focus, so there is nowhere to type.
fn is_shell(window: HWND) -> bool {
    ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "NotifyIconOverflowWindow", "TopLevelWindowForOverflowXamlIsland"].contains(&class_of(window).as_str())
}

fn is_terminal(window: HWND) -> bool {
    ["CASCADIA_HOSTING_WINDOW_CLASS", "ConsoleWindowClass", "VirtualConsoleClass"].contains(&class_of(window).as_str())
}

/// Chromium and Firefox build their accessibility tree only once somebody asks.
fn describes_itself(window: HWND) -> bool {
    matches!(class_of(window).as_str(), "Chrome_WidgetWin_1" | "MozillaWindowClass")
}

/// A web page shown inside another program's own window (WinUI, WPF, WinForms or Tauri around
/// WebView2, as in Muse). Browsers and Electron programs are not these.
fn hosts_web(window: HWND) -> bool {
    unsafe extern "system" fn each(child: HWND, found: isize) -> i32 {
        if class_of(child).starts_with("Chrome_") {
            unsafe { *(found as *mut bool) = true };
            return 0;
        }
        1
    }
    let mut found = false;
    if !describes_itself(window) && !is_terminal(window) {
        unsafe { EnumChildWindows(window, Some(each), (&raw mut found) as isize) };
    }
    found
}

/// The window whose text box is being looked for, and since when.
static SEARCHING: Mutex<Option<(isize, Instant)>> = Mutex::new(None);

/// A box in a hosted web page: it is only ever clicked, and only if the keyboard is still not seen in a box.
static LOOSE: Mutex<Option<(isize, RECT)>> = Mutex::new(None);

/// Finds the text box of `window` and gives it the keyboard. True when a box has it.
unsafe fn focus_box(uia: Obj, window: HWND, seek: Seek, give_up: &AtomicBool) -> bool {
    unsafe {
        let hosted = hosts_web(window);
        let mut field = find(uia, window, seek);
        // a browser builds its accessibility tree when first asked, so an empty answer is asked again
        for _ in 0..3 {
            if field.is_some() || !(describes_itself(window) || hosted) || give_up.load(Relaxed) || GetForegroundWindow() != window {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
            // the tree may now show that the keyboard was in a box all along
            if focus_of(uia) == Focus::Typing {
                return true;
            }
            field = find(uia, window, seek);
        }
        let Some(field) = field else { return false };
        if give_up.load(Relaxed) || GetForegroundWindow() != window {
            return false;
        }
        // Such a page takes an asked-for focus in its own tree while the keyboard stays behind, and
        // asking can take the keyboard out of the box you had clicked. So it is never asked, only clicked.
        if hosted || (!describes_itself(window) && string(field.element.0, 40) == "Chrome") {
            *LOOSE.lock().unwrap() = Some((window as isize, field.rect));
            return true;
        }
        method::<unsafe extern "system" fn(Obj) -> i32>(field.element.0, 3)(field.element.0); // SetFocus
        (0..25).any(|_| {
            std::thread::sleep(Duration::from_millis(30));
            focus_of(uia) == Focus::Typing
        })
    }
}

/// Run when dictation starts, on a side thread: the keyboard is brought to the text box while
/// you are still speaking, so even a program that is slow to answer is ready in time. It is also
/// the first question a browser gets, which is what makes it build its accessibility tree.
pub fn warm_up(seek: Seek) {
    // a test build never touches the desktop
    if cfg!(feature = "uitest") {
        return;
    }
    let target = unsafe { GetForegroundWindow() } as isize;
    *LOOSE.lock().unwrap() = None;
    *SEARCHING.lock().unwrap() = Some((target, Instant::now()));
    std::thread::spawn(move || {
        with_uia(|uia| unsafe {
            let window = target as HWND;
            if focus_of(uia) != Focus::Typing && seek != Seek::Off && !is_shell(window) && !is_terminal(window) {
                focus_box(uia, window, seek, &AtomicBool::new(false));
            }
        });
        let mut searching = SEARCHING.lock().unwrap();
        if searching.is_some_and(|(window, _)| window == target) {
            *searching = None;
        }
    });
}

/// A point of the box that nothing is lying on, tried from its far end, then its middle and start.
unsafe fn spot(uia: Obj, window: HWND, r: RECT) -> Option<POINT> {
    let (width, y) = (r.right - r.left, (r.top + r.bottom) / 2);
    for x in [r.right - 12, r.left + width / 2, r.left + 12] {
        let at = POINT { x, y };
        unsafe {
            if GetAncestor(WindowFromPoint(at), GA_ROOT) != window {
                continue;
            }
            let mut hit = null_mut();
            method::<unsafe extern "system" fn(Obj, POINT, *mut Obj) -> i32>(uia, 7)(uia, at, &mut hit);
            let hit = Com(hit);
            if hit.0.is_null() {
                continue;
            }
            let mut h: RECT = std::mem::zeroed();
            method::<unsafe extern "system" fn(Obj, *mut RECT) -> i32>(hit.0, 43)(hit.0, &mut h);
            let inside = h.left >= r.left - 8 && h.top >= r.top - 8 && h.right <= r.right + 8 && h.bottom <= r.bottom + 8;
            let kind = number(hit.0, 21);
            // the box or something in it, or the pane that holds the page; never a button or a dialog over it
            if (inside && !pressable(kind)) || matches!(kind, 50032 | 50033) {
                return Some(at);
            }
        }
    }
    None
}

/// Our own clicks carry this, so they are not taken for yours.
pub const OWN_CLICK: usize = 0x44_47;

/// The popup may be lying over the very box: while this lives, a click goes through it.
struct ClickThrough(HWND, isize);

impl ClickThrough {
    fn new(window: HWND) -> ClickThrough {
        unsafe {
            let was = GetWindowLongPtrW(window, GWL_EXSTYLE);
            SetWindowLongPtrW(window, GWL_EXSTYLE, was | WS_EX_TRANSPARENT as isize);
            ClickThrough(window, was)
        }
    }
}

impl Drop for ClickThrough {
    fn drop(&mut self) {
        unsafe { SetWindowLongPtrW(self.0, GWL_EXSTYLE, self.1) };
    }
}

/// Clicks the box that was left waiting for it, the way a hand would, and puts the pointer back.
/// None when no box was waiting; otherwise whether it was clicked.
fn click_box(window: HWND, popup: HWND) -> Option<bool> {
    let (target, r) = LOOSE.lock().unwrap().take()?;
    let held = [1, 2, 4].iter().any(|&button| unsafe { GetAsyncKeyState(button) } < 0);
    if target != window as isize || held || unsafe { GetForegroundWindow() } != window {
        return Some(false);
    }
    let _through = (!popup.is_null()).then(|| ClickThrough::new(popup));
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || with_uia(|uia| unsafe { let _ = tx.send(spot(uia, target as HWND, r).map(|p| (p.x, p.y))); }));
    let Ok(Some((x, y))) = rx.recv_timeout(Duration::from_secs(1)) else { return Some(false) };
    unsafe {
        let mut was: POINT = std::mem::zeroed();
        GetCursorPos(&mut was);
        SetCursorPos(x, y);
        for flag in [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP] {
            let mut input: INPUT = std::mem::zeroed();
            input.Anonymous.mi.dwFlags = flag;
            input.Anonymous.mi.dwExtraInfo = OWN_CLICK;
            SendInput(1, &input, size_of::<INPUT>() as i32);
        }
        std::thread::sleep(Duration::from_millis(40));
        SetCursorPos(was.x, was.y);
    }
    std::thread::sleep(Duration::from_millis(80));
    crate::sys::caret_to_end();
    Some(true)
}

/// Asks the box that has the keyboard something, without waiting long for a program that is stuck.
fn ask<T: Send + 'static>(question: unsafe fn(Obj, Obj) -> Option<T>) -> Option<T> {
    if cfg!(feature = "uitest") {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        with_uia(|uia| unsafe {
            let element = object(uia, 8);
            if !element.0.is_null() {
                let _ = tx.send(question(uia, element.0));
            }
        })
    });
    rx.recv_timeout(Duration::from_secs(1)).ok().flatten()
}

fn focused_text() -> Option<String> {
    ask(|_, element| unsafe { text_of(element) })
}

static LOST: AtomicBool = AtomicBool::new(false);
/// How many pastes were seen not to land, ever.
static MISSED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn missed() -> u32 {
    MISSED.load(Relaxed)
}

/// After the paste: a box that still reads exactly as before did not get the words.
pub fn check(before: String, notify: HWND, message: u32) {
    let notify = notify as isize;
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        if focused_text().is_some_and(|after| after == before) {
            note("paste not seen");
            LOST.store(true, Relaxed);
            MISSED.fetch_add(1, Relaxed);
            unsafe { PostMessageW(notify as HWND, message, 0, 0) };
        }
    });
}

/// True once when the last paste never showed up.
pub fn lost() -> bool {
    LOST.swap(false, Relaxed)
}

/// Whether the target can accept the words.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    /// A text box has the keyboard: typed.
    Typed,
    /// The program does not say where the keyboard is: typed, with a note on how to get them back.
    Blind,
    /// Nothing can take them: copy only if the chosen mode allows it.
    Copied,
}

/// A dictation on its way to its box.
pub struct Job {
    pub id: u64,
    pub window: isize,
    pub text: String,
    /// Going in: `Copied` when it must not be typed. Coming out: what to do.
    pub way: Way,
    pub seek: Seek,
    /// Coming out: what the box held just before the words go in, when it will say.
    pub before: Option<String>,
}

static DONE: Mutex<Vec<Job>> = Mutex::new(Vec::new());

/// Gets the box ready away from the window's own thread, so a slow program never freezes the
/// popup, then posts `message` to `notify`. Jobs come out in the order they went in.
pub fn send(job: Job, notify: HWND, message: u32) {
    static QUEUE: OnceLock<mpsc::Sender<(Job, isize, u32)>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<(Job, isize, u32)>();
        std::thread::spawn(move || {
            for (mut job, notify, message) in rx {
                if job.way != Way::Copied {
                    let (window, started) = (job.window as HWND, Instant::now());
                    // whatever goes wrong while asking, the words are still delivered
                    let how;
                    (job.way, job.before, how) = std::panic::catch_unwind(|| settle(window, job.seek, notify as HWND)).unwrap_or_else(|_| (Way::Copied, None, " failed".into()));
                    let web = if hosts_web(window) { " web" } else { "" };
                    note(&format!("{} {:?} {} ms{web}{how}", class_of(window), job.way, started.elapsed().as_millis()));
                }
                DONE.lock().unwrap().push(job);
                unsafe { PostMessageW(notify as HWND, message, 0, 0) };
            }
        });
        tx
    });
    let _ = queue.send((job, notify as isize, message));
}

/// The jobs that are ready to be typed or copied.
pub fn done() -> Vec<Job> {
    std::mem::take(&mut DONE.lock().unwrap())
}

/// One line per event, with no words in it, so a paste that goes wrong can be explained.
fn note(line: &str) {
    use std::io::Write;
    if cfg!(any(test, feature = "uitest")) {
        return;
    }
    let path = crate::sys::data_dir().join("paste.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 64 * 1024) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = writeln!(file, "{now} {line}");
    }
}

/// Finds the way in, clicks where only a click will do, and notes what the box held.
/// The last value is for the log: how many milliseconds had passed after each step.
fn settle(window: HWND, seek: Seek, popup: HWND) -> (Way, Option<String>, String) {
    let started = Instant::now();
    let mut reused = false;
    let mut way = way_for(window, seek, &mut reused);
    let mut how = format!(" found={}", started.elapsed().as_millis());
    let mut clicked = click_box(window, popup);
    // a box found when you started talking may have moved since: it is looked for once more
    if clicked == Some(false) && reused {
        way = way_for(window, seek, &mut reused);
        how.push_str(" again");
        clicked = click_box(window, popup);
    }
    if let Some(clicked) = clicked {
        // the click brings the keyboard even to a program that will not say where it is
        let elsewhere = ask(|uia, _| unsafe { Some(focus_of(uia) == Focus::Elsewhere) }) == Some(true);
        way = if clicked && !elsewhere { Way::Typed } else { Way::Blind };
        let what = if clicked { "click" } else { "click-missed" };
        how.push_str(&format!(" {what}={}", started.elapsed().as_millis()));
    }
    let before = if way == Way::Typed && !is_terminal(window) { focused_text() } else { None };
    (way, before, how)
}

/// Where the words can go in `window`, which is given the keyboard first if need be.
/// Each question has its own thread: a program that has stopped answering must not stall the queue.
fn way_for(window: HWND, seek: Seek, reused: &mut bool) -> Way {
    #[cfg(feature = "uitest")]
    if true {
        let told = |name: &str| std::env::var_os("DG_HITS").is_some_and(|d| std::path::PathBuf::from(d).join(name).exists());
        return if told("no_target") { Way::Copied } else if told("blind") { Way::Blind } else { Way::Typed };
    }
    if is_shell(window) {
        return Way::Copied;
    }
    if is_terminal(window) {
        return Way::Typed;
    }
    // the search that started with the dictation may still be running
    let waited = Instant::now();
    while waited.elapsed() < Duration::from_secs(5)
        && SEARCHING.lock().unwrap().is_some_and(|(w, since)| w == window as isize && since.elapsed() < Duration::from_secs(10))
    {
        std::thread::sleep(Duration::from_millis(30));
    }
    // a hosted page is slow to search, so the box found while you were talking is not looked for twice
    let known = LOOSE.lock().unwrap().is_some_and(|(w, _)| w == window as isize);
    *reused = known;
    let (tx, rx) = mpsc::channel();
    let gave_up = Arc::new(AtomicBool::new(false));
    let (stop, target) = (gave_up.clone(), window as isize);
    std::thread::spawn(move || {
        with_uia(|uia| unsafe {
            let focus = focus_of(uia);
            let _ = tx.send((focus, false));
            if focus != Focus::Typing && seek != Seek::Off {
                let there = known || focus_box(uia, target as HWND, seek, &stop);
                let _ = tx.send((focus, there));
            }
        })
    });
    // no answer at all: nothing is known
    let Ok((focus, _)) = rx.recv_timeout(Duration::from_secs(1)) else { return Way::Blind };
    if focus == Focus::Typing {
        // the keyboard is already in a box, perhaps one you chose: nothing is to be clicked
        LOOSE.lock().unwrap().take();
        return Way::Typed;
    }
    let there = rx.recv_timeout(Duration::from_secs(4)).is_ok_and(|(_, there)| there);
    gave_up.store(true, Relaxed);
    match (there, focus) {
        (true, _) => Way::Typed,
        (false, Focus::Unsure) => Way::Blind,
        (false, _) => Way::Copied,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible};

    #[test]
    fn native_edit_replaces_only_the_selection_with_the_whole_dictation() {
        use crate::sys::wide;
        use windows_sys::Win32::UI::Controls::EM_SETSEL;
        use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, ES_MULTILINE, GetWindowTextW, SendMessageW};

        unsafe {
            let edit = CreateWindowExW(0, wide("Edit").as_ptr(), wide("Before old after").as_ptr(),
                ES_MULTILINE as u32, 0, 0, 500, 200, null_mut(), null_mut(), null_mut(), null());
            assert!(!edit.is_null());
            SendMessageW(edit, EM_SETSEL, 7, 10);
            let sent = replace_selection(edit, "Hello, how you doing today?\nسلام 👋");
            let mut buf = [0u16; 128];
            let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
            DestroyWindow(edit);
            assert_eq!(sent, Some(true));
            assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), "Before Hello, how you doing today?\r\nسلام 👋 after");
        }
    }

    /// Reads the open windows without touching them and names the box each one would get.
    #[test]
    #[ignore = "reads the desktop"]
    fn probe_open_windows() {
        unsafe extern "system" fn each(window: HWND, list: isize) -> i32 {
            unsafe {
                if IsWindowVisible(window) != 0 && IsIconic(window) == 0 && GetWindowTextLengthW(window) > 0 {
                    (*(list as *mut Vec<HWND>)).push(window);
                }
            }
            1
        }
        let mut windows: Vec<HWND> = Vec::new();
        unsafe { EnumWindows(Some(each), (&raw mut windows) as isize) };
        with_uia(|uia| {
            for window in windows {
                let (start, mut id) = (Instant::now(), 0);
                unsafe { GetWindowThreadProcessId(window, &mut id) };
                let found = unsafe { find(uia, window, Seek::Lowest) };
                // only how long the text is, never what it says
                let what = found.map_or("nothing".into(), |f| unsafe {
                    let held = text_of(f.element.0).map(|t| t.chars().count());
                    let framework = string(f.element.0, 40);
                    format!("type {} {:?} bottom {} framework {framework} chars {held:?}", f.kind, f.name.chars().take(30).collect::<String>(), f.rank.0)
                });
                println!("pid={id} [{}] {} ms -> {what}", class_of(window), start.elapsed().as_millis());
            }
        });
    }

    fn type_one(unit: u16) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{INPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput};
        for up in [0, KEYEVENTF_KEYUP] {
            let mut i: INPUT = unsafe { std::mem::zeroed() };
            i.r#type = 1;
            i.Anonymous.ki.wScan = unit;
            i.Anonymous.ki.dwFlags = KEYEVENTF_UNICODE | up;
            unsafe { SendInput(1, &i, size_of::<INPUT>() as i32) };
        }
    }

    /// Runs the real path against the window whose title starts with DG_TITLE (tools\field-test.ps1
    /// opens them on a desktop nobody sees) and says what happened.
    #[test]
    #[ignore = "needs a window of its own"]
    fn drive_window() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowTextW, SetForegroundWindow};
        unsafe extern "system" fn each(window: HWND, found: isize) -> i32 {
            unsafe {
                let mut name = [0u16; 256];
                let n = GetWindowTextW(window, name.as_mut_ptr(), 256).max(0) as usize;
                if String::from_utf16_lossy(&name[..n]).starts_with("DGT ") && IsWindowVisible(window) != 0 {
                    *(found as *mut isize) = window as isize;
                    return 0;
                }
            }
            1
        }
        let title = |w: HWND| {
            let mut name = [0u16; 256];
            let n = unsafe { GetWindowTextW(w, name.as_mut_ptr(), 256) }.max(0) as usize;
            String::from_utf16_lossy(&name[..n])
        };
        let focused = || {
            with_uia(|uia| unsafe {
                let e = object(uia, 8);
                let kind = if e.0.is_null() { 0 } else { number(e.0, 21) };
                let name = if e.0.is_null() { String::new() } else { string(e.0, 23) };
                let as_word = match focus_of(uia) { Focus::Typing => "Typing", Focus::Elsewhere => "Elsewhere", Focus::Unsure => "Unsure" };
                println!("    focused: type {kind} {:?} -> {as_word}", name.chars().take(30).collect::<String>());
            })
        };
        let mut found = 0isize;
        unsafe { EnumWindows(Some(each), (&raw mut found) as isize) };
        assert!(found != 0, "no test window");
        let window = found as HWND;
        // Windows lets a process take the front only right after its own input: a mouse move of nothing
        unsafe {
            let nothing: windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT = std::mem::zeroed();
            windows_sys::Win32::UI::Input::KeyboardAndMouse::SendInput(1, &nothing, size_of_val(&nothing) as i32);
            SetForegroundWindow(window);
        }
        std::thread::sleep(Duration::from_millis(400));
        println!("    in front: {} [{}] {:?}", unsafe { GetForegroundWindow() } == window, class_of(window), title(window));
        // the first question a browser gets should be the one dictation itself asks, unless peeking
        if std::env::var_os("DG_PEEK").is_some() {
            focused();
        }
        if std::env::var_os("DG_COLD").is_none() {
            warm_up(Seek::Lowest);
            std::thread::sleep(Duration::from_millis(1500));
        }
        let started = Instant::now();
        send(Job { id: 1, window: found, text: "hello".into(), way: Way::Typed, seek: Seek::Lowest, before: None }, null_mut(), 0);
        let job = loop {
            if let Some(job) = done().pop() {
                break job;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        println!("    paste: {:?} after {} ms", job.way, started.elapsed().as_millis());
        // one real keystroke shows where the words would land, without touching the clipboard
        if job.way != Way::Copied && unsafe { GetForegroundWindow() } == window {
            type_one(b'z' as u16);
            std::thread::sleep(Duration::from_millis(350));
        }
        focused();
        println!("    title: {:?}", title(window));
    }
}
