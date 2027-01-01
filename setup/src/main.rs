//! The Dictagram installer: one small window. It copies the app into Program Files\The Evilenor,
//! makes the shortcuts and the Apps-list entry, and is its own uninstaller.
#![windows_subsystem = "windows"]

#[allow(dead_code)]
#[path = "../../src/canvas.rs"]
mod canvas;
#[allow(dead_code)]
#[path = "../../src/mark.rs"]
mod mark;

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};

use canvas::*;
use cosmic_text::Align;
use tiny_skia::Pixmap;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
use windows_sys::Win32::System::Com::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::GUID;

const NOTICES: [(&str, &str); 3] = [
    ("LICENSE.txt", include_str!("../../LICENSE")),
    ("LICENSE-APACHE.txt", include_str!("../../engine/LICENSE")),
    ("NOTICE.txt", include_str!("../../assets/telegram/NOTICE.txt")),
];
const APP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/app.z"));
/// The command line for scripts and AI agents, and the skill file that tells an agent how to use it.
const CLI: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/cli.z"));
const SKILL: &str = include_str!("../../assets/skill/SKILL.md");
/// The app's version, which build.rs reads from its Cargo.toml.
const VERSION: &str = env!("APP_VERSION");
const TEST: bool = cfg!(feature = "uitest");

/// 0 ready, 1 working, 2 done, 3 failed
static STAGE: AtomicU32 = AtomicU32::new(0);
static PROGRESS: AtomicU32 = AtomicU32::new(0);
static ERROR: Mutex<String> = Mutex::new(String::new());
static DESKTOP: AtomicBool = AtomicBool::new(true);
static AUTOSTART: AtomicBool = AtomicBool::new(false);
/// Set when a running Dictagram was closed for the update, so that it comes back.
static RELAUNCH: AtomicBool = AtomicBool::new(false);

fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain([0]).collect()
}

fn var(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(name).unwrap_or_default())
}

struct Places { dir: PathBuf, start: PathBuf, desktop: PathBuf, settings: PathBuf }

fn places() -> Places {
    if TEST {
        let r = var("DG_SETUP_ROOT");
        return Places { dir: r.join("The Evilenor\\Dictagram"), start: r.join("start"), desktop: r.join("desktop"), settings: r.join("settings.txt") };
    }
    Places {
        dir: var("ProgramW6432").join("The Evilenor").join("Dictagram"),
        start: var("ProgramData").join("Microsoft\\Windows\\Start Menu\\Programs"),
        desktop: var("PUBLIC").join("Desktop"),
        settings: var("APPDATA").join("Dictagram\\settings.txt"),
    }
}

struct Keys { hive: HKEY, entry: &'static str, run: &'static str, approved: &'static str }

/// The Apps-list entry, the startup list, and Task Manager's switches for that list.
fn keys() -> Keys {
    if TEST {
        Keys { hive: HKEY_CURRENT_USER, entry: "Software\\Dictagram-uitest\\Uninstall", run: "Software\\Dictagram-uitest\\Run", approved: "Software\\Dictagram-uitest\\Approved" }
    } else {
        Keys { hive: HKEY_LOCAL_MACHINE, entry: "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Dictagram", run: "Software\\Microsoft\\Windows\\CurrentVersion\\Run", approved: "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run" }
    }
}

fn reg_delete(key: &str, name: &str) {
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr()) };
}

/// True when Task Manager's Startup page has switched Dictagram off.
fn blocked() -> bool {
    let (mut data, mut len) = ([0u8; 12], 12u32);
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(keys().approved).as_ptr(), wide("Dictagram").as_ptr(), RRF_RT_REG_BINARY, null_mut(), data.as_mut_ptr() as _, &mut len) };
    read == 0 && data[0] & 1 == 1
}

fn reg_text(hive: HKEY, key: &str, name: &str, value: &str) -> Result<(), String> {
    let v = wide(value);
    let code = unsafe { RegSetKeyValueW(hive, wide(key).as_ptr(), wide(name).as_ptr(), REG_SZ, v.as_ptr() as _, (v.len() * 2) as u32) };
    if code == 0 { Ok(()) } else { Err(format!("Cannot write to the registry (error {code})")) }
}

fn reg_number(hive: HKEY, key: &str, name: &str, value: u32) {
    unsafe { RegSetKeyValueW(hive, wide(key).as_ptr(), wide(name).as_ptr(), REG_DWORD, &value as *const u32 as _, 4) };
}

/// Calls entry `i` of a COM object's table.
unsafe fn method<F: Copy>(object: *mut c_void, i: usize) -> F {
    unsafe { std::mem::transmute_copy(&*(*(object as *const *const *const c_void)).add(i)) }
}

fn shortcut(link: &Path, target: &Path) -> Result<(), String> {
    type Text = unsafe extern "system" fn(*mut c_void, *const u16) -> i32;
    type Query = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32;
    type Save = unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32;
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    let failed = || format!("Cannot create the shortcut {}", link.display());
    if let Some(d) = link.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let mut shell: *mut c_void = null_mut();
        if CoCreateInstance(&GUID::from_u128(0x00021401_0000_0000_c000_000000000046), null_mut(), CLSCTX_INPROC_SERVER, &GUID::from_u128(0x000214f9_0000_0000_c000_000000000046), &mut shell) < 0 {
            return Err(failed());
        }
        method::<Text>(shell, 20)(shell, wide(target).as_ptr()); // SetPath
        method::<Text>(shell, 9)(shell, wide(target.parent().unwrap_or(target)).as_ptr()); // SetWorkingDirectory
        let mut file: *mut c_void = null_mut();
        let mut saved = -1;
        if method::<Query>(shell, 0)(shell, &GUID::from_u128(0x0000010b_0000_0000_c000_000000000046), &mut file) >= 0 {
            saved = method::<Save>(file, 6)(file, wide(link).as_ptr(), 1);
            method::<Release>(file, 2)(file);
        }
        method::<Release>(shell, 2)(shell);
        if saved < 0 { Err(failed()) } else { Ok(()) }
    }
}

/// True when that process's program sits inside `folder`.
fn runs_from(process: HANDLE, folder: &Path) -> bool {
    let (mut name, mut len) = ([0u16; 1024], 1024u32);
    let read = unsafe { QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut len) };
    let at = String::from_utf16_lossy(&name[..len as usize]).to_lowercase();
    read != 0 && !folder.as_os_str().is_empty() && Path::new(&at).starts_with(folder.to_string_lossy().to_lowercase())
}

/// Asks a running Dictagram to quit so its file can be replaced, and ends it if it will not.
/// True when one was running. A test only ever touches a copy inside its own folder.
fn close_app() -> bool {
    unsafe {
        let window = FindWindowW(wide("DictagramMain").as_ptr(), null());
        if window.is_null() {
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        let process = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return false;
        }
        let ours = !TEST || runs_from(process, &var("DG_SETUP_ROOT"));
        if ours {
            PostMessageW(window, WM_CLOSE, 0, 0);
            if WaitForSingleObject(process, 4000) != WAIT_OBJECT_0 {
                TerminateProcess(process, 1);
                WaitForSingleObject(process, 4000);
            }
        }
        CloseHandle(process);
        ours
    }
}

// The elevated installer must neither follow a user-supplied path nor edit a stale backup.
fn custom_data() -> bool {
    std::env::var_os("DICTAGRAM_DATA").is_some()
        || places().settings.with_file_name("data_path.txt").try_exists().unwrap_or(true)
}

/// The app keeps this switch in its settings and writes the startup entry from it, so both are set.
fn set_autostart(exe: &Path, on: bool) -> Result<(), String> {
    let file = places().settings;
    let old = std::fs::read_to_string(&file).unwrap_or_default();
    let mut lines: Vec<String> = old.lines().filter(|l| !l.starts_with("autostart=")).map(str::to_string).collect();
    lines.push(format!("autostart={on}"));
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    std::fs::write(&file, lines.join("\n") + "\n").map_err(|e| format!("Cannot save the settings: {e}"))?;
    let k = keys();
    if on {
        // asked for here, so a switch-off in Task Manager is lifted too
        reg_delete(k.approved, "Dictagram");
        return reg_text(HKEY_CURRENT_USER, k.run, "Dictagram", &format!("\"{}\"", exe.display()));
    }
    reg_delete(k.run, "Dictagram");
    Ok(())
}

/// Writes dictagram-cli.exe and SKILL.md beside the app; answers the program's size.
fn install_cli(dir: &Path) -> Result<u64, String> {
    let bytes = miniz_oxide::inflate::decompress_to_vec(CLI).map_err(|_| "The installer is damaged. Download it again.".to_string())?;
    let (cli, old) = (dir.join("dictagram-cli.exe"), dir.join("dictagram-cli.old"));
    let _ = std::fs::remove_file(&old);
    // a script or an agent may be running it: a running program can be renamed, not overwritten
    if std::fs::write(&cli, &bytes).is_err() {
        std::fs::rename(&cli, &old).and_then(|_| std::fs::write(&cli, &bytes))
            .map_err(|e| format!("Cannot write dictagram-cli.exe. Close what is using it and try again. ({e})"))?;
        unsafe { MoveFileExW(wide(&old).as_ptr(), null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
    }
    std::fs::write(dir.join("SKILL.md"), SKILL.replace("{CLI}", &cli.display().to_string())).map_err(|e| format!("Cannot write SKILL.md: {e}"))?;
    Ok(bytes.len() as u64)
}

/// Gone now, or at the next restart when it is running.
fn remove_cli(dir: &Path) {
    for name in ["SKILL.md", "dictagram-cli.old", "dictagram-cli.exe"] {
        let file = dir.join(name);
        if file.exists() && std::fs::remove_file(&file).is_err() {
            unsafe { MoveFileExW(wide(&file).as_ptr(), null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
        }
    }
}

fn install() -> Result<(), String> {
    let p = places();
    let bytes = miniz_oxide::inflate::decompress_to_vec(APP).map_err(|_| "The installer is damaged. Download it again.".to_string())?;
    std::fs::create_dir_all(&p.dir).map_err(|e| format!("Cannot create {}: {e}", p.dir.display()))?;
    if close_app() {
        RELAUNCH.store(true, SeqCst);
    }
    PROGRESS.store(30, SeqCst);
    let (exe, new) = (p.dir.join("Dictagram.exe"), p.dir.join("Dictagram.new"));
    // a virus scanner may hold either file for a moment
    std::fs::write(&new, &bytes).and_then(|_| {
        let mut tries = 0;
        loop {
            match std::fs::rename(&new, &exe) {
                Err(_) if tries < 20 => std::thread::sleep(std::time::Duration::from_millis(250)),
                done => break done,
            }
            tries += 1;
        }
    }).map_err(|e| {
        let _ = std::fs::remove_file(&new);
        format!("Cannot write the program. Close Dictagram and try again. ({e})")
    })?;
    for (name, text) in NOTICES {
        std::fs::write(p.dir.join(name), text).map_err(|e| format!("Cannot write {name}: {e}"))?;
    }
    let cli_size = install_cli(&p.dir)?;
    PROGRESS.store(65, SeqCst);
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let remover = p.dir.join("uninstall.exe");
    if me != remover {
        std::fs::copy(&me, &remover).map_err(|e| format!("Cannot write the uninstaller: {e}"))?;
    }
    shortcut(&p.start.join("Dictagram.lnk"), &exe)?;
    if DESKTOP.load(SeqCst) {
        shortcut(&p.desktop.join("Dictagram.lnk"), &exe)?;
    } else {
        let _ = std::fs::remove_file(p.desktop.join("Dictagram.lnk"));
    }
    PROGRESS.store(85, SeqCst);
    let k = keys();
    let remove = format!("\"{}\" --uninstall", remover.display());
    for (name, value) in [("DisplayName", "Dictagram".to_string()), ("DisplayVersion", VERSION.into()), ("Publisher", "The Evilenor".into()),
        ("InstallLocation", p.dir.display().to_string()), ("DisplayIcon", exe.display().to_string()),
        ("QuietUninstallString", format!("{remove} --quiet")), ("UninstallString", remove)] {
        reg_text(k.hive, k.entry, name, &value)?;
    }
    let kept = std::fs::metadata(&remover).map_or(0, |m| m.len());
    reg_number(k.hive, k.entry, "EstimatedSize", ((bytes.len() as u64 + cli_size + kept) / 1024) as u32);
    reg_number(k.hive, k.entry, "NoModify", 1);
    reg_number(k.hive, k.entry, "NoRepair", 1);
    if !custom_data() {
        set_autostart(&exe, AUTOSTART.load(SeqCst))?;
    }
    PROGRESS.store(100, SeqCst);
    Ok(())
}

/// Removes only what `install` made. Models and settings stay; other programs' folders are never touched.
fn uninstall() -> Result<(), String> {
    let p = places();
    let exe = p.dir.join("Dictagram.exe");
    close_app();
    let _ = std::fs::remove_file(p.dir.join("Dictagram.new"));
    remove_cli(&p.dir);
    for (name, _) in NOTICES {
        let _ = std::fs::remove_file(p.dir.join(name));
    }
    if exe.exists() {
        std::fs::remove_file(&exe).map_err(|e| format!("Close Dictagram and try again. ({e})"))?;
    }
    PROGRESS.store(50, SeqCst);
    for link in [p.start.join("Dictagram.lnk"), p.desktop.join("Dictagram.lnk")] {
        let _ = std::fs::remove_file(link);
    }
    let k = keys();
    reg_delete(k.run, "Dictagram");
    reg_delete(k.approved, "Dictagram");
    unsafe { RegDeleteTreeW(k.hive, wide(k.entry).as_ptr()) };
    // A running program cannot delete itself, but it can be moved: out of the folder now, gone at the next restart.
    let (remover, old) = (p.dir.join("uninstall.exe"), p.dir.join("uninstall.old"));
    let _ = std::fs::remove_file(&old);
    if remover.exists() && std::fs::remove_file(&remover).is_err() {
        let mut aside = std::env::temp_dir().join(format!("dictagram-uninstall-{}.old", std::process::id()));
        if std::fs::rename(&remover, &aside).is_err() {
            // TEMP is on another drive: it waits where it was, under another name
            aside = old.clone();
            let _ = std::fs::rename(&remover, &aside);
        }
        unsafe { MoveFileExW(wide(&aside).as_ptr(), null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
    }
    // only empty folders go
    let parent = p.dir.parent().map(Path::to_path_buf);
    for d in std::iter::once(p.dir.clone()).chain(parent) {
        if std::fs::remove_dir(&d).is_err() && std::fs::read_dir(&d).is_ok_and(|mut r| r.all(|f| f.is_ok_and(|f| f.path() == old))) {
            unsafe { MoveFileExW(wide(&d).as_ptr(), null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
        }
    }
    PROGRESS.store(100, SeqCst);
    Ok(())
}

/// Through Explorer, so the app does not inherit the installer's admin rights.
fn launch() {
    let exe = places().dir.join("Dictagram.exe");
    if TEST {
        let _ = std::fs::write(var("DG_SETUP_ROOT").join("launched.txt"), exe.display().to_string());
    } else {
        let _ = std::process::Command::new("explorer.exe").arg(exe).spawn();
    }
}

fn run(removing: bool) -> bool {
    let done = if removing { uninstall() } else { install() };
    let ok = done.is_ok();
    if let Err(e) = done {
        *ERROR.lock().unwrap() = e;
    }
    // it was running before the update, so it comes back
    if !removing && RELAUNCH.swap(false, SeqCst) && places().dir.join("Dictagram.exe").exists() {
        launch();
    }
    STAGE.store(if ok { 2 } else { 3 }, SeqCst);
    ok
}

// ---- the window ----

const WHITE: Rgba = [255, 255, 255, 255];
const W: f32 = 380.0;
const H: f32 = 372.0;

struct Ui { painter: Painter, s: f32, hits: Vec<(Area, u32)>, shown: f32, removing: bool, update: bool }

thread_local!(static UI: std::cell::RefCell<Option<Ui>> = const { std::cell::RefCell::new(None) });

fn centred(ui: &mut Ui, pix: &mut Pixmap, text: &str, y: f32, size: f32, c: Rgba, bold: bool) {
    let s = ui.s;
    ui.painter.text(pix, text, 30.0 * s, y * s, (W - 60.0) * s, size * s, c, bold, Some(Align::Center));
}

fn draw(ui: &mut Ui) -> Pixmap {
    let s = ui.s;
    let (w, h) = (W * s, H * s);
    let mut pix = Pixmap::new(w as u32, h as u32).expect("window");
    const GREY: Rgba = [145, 150, 166, 255];
    fill(&mut pix, [0.0, 0.0, w, h], 24.0 * s, [23, 24, 30, 255]);
    outline(&mut pix, [0.5, 0.5, w - 1.0, h - 1.0], 24.0 * s, [255, 255, 255, 34], s);
    ui.hits.clear();
    let stage = STAGE.load(SeqCst);
    if stage != 1 {
        let (cx, cy) = (w - 30.0 * s, 30.0 * s);
        disc(&mut pix, cx, cy, 15.0 * s, [255, 255, 255, 16]);
        for k in [1.0, -1.0] {
            line(&mut pix, (cx - 5.0 * s, cy - 5.0 * s * k), (cx + 5.0 * s, cy + 5.0 * s * k), [225, 228, 236, 255], 1.6 * s);
        }
        ui.hits.push(([cx - 15.0 * s, cy - 15.0 * s, 30.0 * s, 30.0 * s], 1));
    }
    let icon = mark::draw((84.0 * s) as u32);
    pix.draw_pixmap(((w - icon.width() as f32) / 2.0) as i32, (34.0 * s) as i32, icon.as_ref(), &Default::default(), tiny_skia::Transform::identity(), None);
    centred(ui, &mut pix, "Dictagram", 128.0, 24.0, WHITE, true);
    centred(ui, &mut pix, &format!("The Evilenor  ·  version {VERSION}"), 162.0, 12.5, GREY, false);
    let button = match stage {
        0 if ui.removing => {
            centred(ui, &mut pix, "Your models and settings are kept.", 232.0, 13.0, GREY, false);
            Some("Uninstall")
        }
        0 => {
            centred(ui, &mut pix, &places().dir.display().to_string(), 188.0, 11.0, GREY, false);
            for (label, on, id, y) in [("Desktop shortcut", DESKTOP.load(SeqCst), 2, 226.0), ("Start with Windows", AUTOSTART.load(SeqCst), 3, 266.0)] {
                if id == 3 && custom_data() {
                    centred(ui, &mut pix, "Manage startup in Dictagram settings.", y, 12.5, GREY, false);
                    continue;
                }
                ui.painter.text(&mut pix, label, 40.0 * s, y * s, 220.0 * s, 14.0 * s, WHITE, false, None);
                fill(&mut pix, [300.0 * s, y * s, 40.0 * s, 22.0 * s], 11.0 * s, if on { [41, 158, 222, 255] } else { [58, 60, 72, 255] });
                disc(&mut pix, if on { 329.0 * s } else { 311.0 * s }, (y + 11.0) * s, 8.5 * s, WHITE);
                ui.hits.push(([32.0 * s, (y - 8.0) * s, 316.0 * s, 38.0 * s], id));
            }
            Some(if ui.update { "Update" } else { "Install" })
        }
        1 => {
            centred(ui, &mut pix, if ui.removing { "Removing…" } else { "Installing…" }, 270.0, 13.0, GREY, false);
            fill(&mut pix, [40.0 * s, 322.0 * s, 300.0 * s, 6.0 * s], 3.0 * s, [50, 52, 64, 255]);
            fill(&mut pix, [40.0 * s, 322.0 * s, (3.0 * ui.shown).max(6.0) * s, 6.0 * s], 3.0 * s, [41, 169, 229, 255]);
            None
        }
        2 => {
            centred(ui, &mut pix, if ui.removing { "Dictagram was removed." } else { "Ready. Hold Right Ctrl and speak." }, 236.0, 14.0, WHITE, false);
            Some(if ui.removing { "Close" } else { "Open Dictagram" })
        }
        _ => {
            let why = ERROR.lock().unwrap().clone();
            centred(ui, &mut pix, &why, 206.0, 12.5, [240, 130, 138, 255], false);
            Some("Try again")
        }
    };
    if let Some(label) = button {
        let a = [40.0 * s, 306.0 * s, 300.0 * s, 44.0 * s];
        face(&mut pix, a, 22.0 * s, s, 1.0);
        centred(ui, &mut pix, label, 318.0, 15.0, WHITE, true);
        ui.hits.push((a, 4));
    }
    pix
}

fn paint(window: HWND) {
    // drawn first and shown after: showing can call back into `proc`
    let Some(pix) = UI.with_borrow_mut(|ui| ui.as_mut().map(draw)) else { return };
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetWindowRect(window, &mut r) };
    present(window, &pix, r.left, r.top, 255);
}

fn hit(x: f32, y: f32) -> Option<u32> {
    UI.with_borrow(|ui| ui.as_ref()?.hits.iter().find(|(a, _)| inside(*a, x, y)).map(|h| h.1))
}

fn press(window: HWND, id: u32) {
    let removing = UI.with_borrow(|ui| ui.as_ref().is_some_and(|u| u.removing));
    match (id, STAGE.load(SeqCst)) {
        (1, s) if s != 1 => unsafe { PostQuitMessage(0) },
        (2, 0) => _ = DESKTOP.fetch_xor(true, SeqCst),
        (3, 0) => _ = AUTOSTART.fetch_xor(true, SeqCst),
        (4, 0) => {
            STAGE.store(1, SeqCst);
            std::thread::spawn(move || run(removing));
        }
        (4, 2) => {
            if !removing {
                launch();
            }
            unsafe { PostQuitMessage(0) };
        }
        (4, 3) => {
            PROGRESS.store(0, SeqCst);
            UI.with_borrow_mut(|u| u.iter_mut().for_each(|u| u.shown = 0.0));
            STAGE.store(0, SeqCst);
        }
        _ => {}
    }
    paint(window);
}

unsafe extern "system" fn proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp & 0xffff) as i16 as f32, ((lp >> 16) & 0xffff) as i16 as f32);
    match msg {
        WM_NCHITTEST => {
            let mut r: RECT = unsafe { std::mem::zeroed() };
            unsafe { GetWindowRect(window, &mut r) };
            // anywhere that is not a control drags the window
            return if hit(x - r.left as f32, y - r.top as f32).is_some() { HTCLIENT as LRESULT } else { HTCAPTION as LRESULT };
        }
        WM_LBUTTONUP => {
            if let Some(id) = hit(x, y) {
                press(window, id);
            }
        }
        WM_KEYDOWN if wp == 0x1B => press(window, 1),
        WM_KEYDOWN if wp == 0x0D => press(window, 4),
        WM_TIMER => {
            let changed = UI.with_borrow_mut(|ui| {
                let Some(ui) = ui else { return false };
                let (target, stage) = (PROGRESS.load(SeqCst) as f32, STAGE.load(SeqCst));
                ui.shown += (target - ui.shown) * 0.25;
                stage == 1 || (stage > 1 && ui.hits.len() < 2)
            });
            if changed {
                paint(window);
            }
        }
        WM_CLOSE if STAGE.load(SeqCst) == 1 => {} // Alt+F4 must not leave half an install
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(window, msg, wp, lp) },
    }
    0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let removing = args.iter().any(|a| a == "--uninstall");
    let p = places();
    let update = p.dir.join("Dictagram.exe").exists();
    if update {
        DESKTOP.store(p.desktop.join("Dictagram.lnk").exists(), SeqCst);
    }
    if !custom_data() && let Some(line) = std::fs::read_to_string(&p.settings).ok().and_then(|s| s.lines().find(|l| l.starts_with("autostart=")).map(str::to_string)) {
        AUTOSTART.store(line == "autostart=true" && !blocked(), SeqCst);
    }
    if args.iter().any(|a| a == "--quiet") {
        std::process::exit(if run(removing) { 0 } else { 1 });
    }
    let s = unsafe { GetDpiForSystem() } as f32 / 96.0;
    let mut ui = Ui { painter: Painter::new(), s, hits: Vec::new(), shown: 0.0, removing, update };
    if let Some(i) = args.iter().position(|a| a == "--render") {
        // `--render file.png 2` shows a later step
        if let Some(stage) = args.get(i + 2).and_then(|a| a.parse().ok()) {
            STAGE.store(stage, SeqCst);
            ui.shown = 60.0;
            *ERROR.lock().unwrap() = "Cannot write the program. Close Dictagram and try again. (Access is denied. os error 5)".into();
        }
        let _ = draw(&mut ui).save_png(args.get(i + 1).map_or("setup.png", String::as_str));
        return;
    }
    UI.with_borrow_mut(|slot| *slot = Some(ui));
    unsafe {
        let (module, class) = (GetModuleHandleW(null()), wide("DictagramSetup"));
        let mut c: WNDCLASSW = std::mem::zeroed();
        (c.hInstance, c.lpszClassName) = (module, class.as_ptr());
        c.lpfnWndProc = Some(proc);
        (c.hIcon, c.hCursor) = (LoadIconW(module, 1 as *const u16), LoadCursorW(null_mut(), IDC_ARROW));
        RegisterClassW(&c);
        let (w, h) = ((W * s) as i32, (H * s) as i32);
        let (x, y) = ((GetSystemMetrics(SM_CXSCREEN) - w) / 2, (GetSystemMetrics(SM_CYSCREEN) - h) / 2);
        let window = CreateWindowExW(WS_EX_LAYERED | WS_EX_APPWINDOW, class.as_ptr(), wide("Dictagram Setup").as_ptr(), WS_POPUP, x, y, w, h, null_mut(), null_mut(), module, null());
        paint(window);
        ShowWindow(window, SW_SHOWNORMAL);
        SetForegroundWindow(window);
        SetTimer(window, 1, 16, None);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&m);
        }
    }
}
