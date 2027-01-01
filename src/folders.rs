//! Choosing where the models live, and moving them there.
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree};
use windows_sys::Win32::UI::Shell::{BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW, SHGetPathFromIDListW};

use dictagram::{models_choice, models_dir};

use crate::sys::wide;

// The legacy model mover runs on a background thread. Never race it with a profile copy.
pub static MOVING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The Windows folder picker.
pub fn choose(owner: HWND, title: &str) -> Option<PathBuf> {
    #[cfg(feature = "uitest")]
    return { let _ = (owner, title); crate::sys::picked().into_iter().next() };
    let title = wide(title);
    let mut buf = [0u16; 1024];
    unsafe {
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let mut info: BROWSEINFOW = std::mem::zeroed();
        (info.hwndOwner, info.lpszTitle, info.ulFlags) = (owner, title.as_ptr(), BIF_NEWDIALOGSTYLE | BIF_RETURNONLYFSDIRS);
        let id = SHBrowseForFolderW(&info);
        if id.is_null() {
            return None;
        }
        let ok = SHGetPathFromIDListW(id, buf.as_mut_ptr()) != 0;
        CoTaskMemFree(id.cast());
        let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
        ok.then(|| String::from_utf16_lossy(&buf[..len]).into())
    }
}

fn is_model(name: &str) -> bool {
    name.ends_with(".tzf") || name.ends_with(".gz.part") || ["silero_vad.onnx", "tinylid.bin", "tinypar.tpar"].contains(&name)
}

fn names(dir: &Path) -> Result<Vec<String>, String> {
    let list = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    Ok(list.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
}

/// Byte for byte: a file of the same name and size is not proof that it is the same file.
fn same_bytes(a: &Path, b: &Path) -> std::io::Result<bool> {
    use std::io::{BufRead, BufReader};
    if std::fs::metadata(a)?.len() != std::fs::metadata(b)?.len() {
        return Ok(false);
    }
    let open = |p: &Path| std::fs::File::open(p).map(|f| BufReader::with_capacity(1 << 16, f));
    let (mut a, mut b) = (open(a)?, open(b)?);
    loop {
        let (x, y) = (a.fill_buf()?, b.fill_buf()?);
        let n = x.len().min(y.len());
        if n == 0 {
            return Ok(x.len() == y.len());
        }
        if x[..n] != y[..n] {
            return Ok(false);
        }
        a.consume(n);
        b.consume(n);
    }
}

/// Moves the model files to the chosen folder and remembers it. A folder that holds other
/// things gets a subfolder of its own, so nothing is mixed up.
pub fn relocate(chosen: &Path) -> Result<PathBuf, String> {
    let _moving = MOVING.try_lock().map_err(|_| "A folder change is in progress.")?;
    if dictagram::data::root().is_some() {
        return Err("Change the data folder under About.".into());
    }
    // the variable wins over any choice: moving the files would leave the app looking at nothing
    if std::env::var_os("DICTAGRAM_MODELS").is_some() {
        return Err("The models folder is set by DICTAGRAM_MODELS; remove that variable first".into());
    }
    let from = models_dir();
    let there = names(chosen)?;
    let to = if there.is_empty() || there.iter().any(|n| is_model(n)) { chosen.to_path_buf() } else { chosen.join("Dictagram models") };
    std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    let same = from.canonicalize().ok().zip(to.canonicalize().ok()).is_some_and(|(a, b)| a == b);
    // .use files say which model was chosen for a language: they belong with the models
    let mine: Vec<String> = if same { Vec::new() } else { names(&from).unwrap_or_default().into_iter().filter(|n| is_model(n) || n.ends_with(".use")).collect() };
    for name in &mine {
        // only a file that is really the same is left as it is: the old one is deleted below
        if !same_bytes(&from.join(name), &to.join(name)).unwrap_or(false) {
            std::fs::copy(from.join(name), to.join(name)).map_err(|e| format!("{name}: {e}"))?;
        }
    }
    let file = models_choice();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&file, dictagram::folder_written(&to, dictagram::portable())).map_err(|e| e.to_string())?;
    // the old copies go only once the new place is in use
    for name in &mine {
        let _ = std::fs::remove_file(from.join(name));
    }
    Ok(to)
}

#[cfg(test)]
mod tests {
    #[test]
    fn same_size_is_not_the_same_file() {
        let dir = std::env::temp_dir().join(format!("dictagram-same-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b, c) = (dir.join("a"), dir.join("b"), dir.join("c"));
        let big = vec![7u8; 200_000];
        let mut other = big.clone();
        other[199_999] = 8;
        std::fs::write(&a, &big).unwrap();
        std::fs::write(&b, &big).unwrap();
        std::fs::write(&c, &other).unwrap();
        assert!(super::same_bytes(&a, &b).unwrap() && !super::same_bytes(&a, &c).unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
