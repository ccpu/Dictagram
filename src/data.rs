//! The GUI and CLI share a profile. Only the pointer stays in the original location.
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use crate::{default_data_dir, folder_read, folder_written, portable};

const POINTER: &str = "data_path.txt";
static ACTIVE: OnceLock<RwLock<Option<PathBuf>>> = OnceLock::new();

fn resolve(base: &Path, home: Option<&Path>, env: Option<OsString>) -> Result<Option<PathBuf>, String> {
    let Some(value) = env else {
        let pointer = base.join(POINTER);
        let saved = match fs::read_to_string(&pointer) {
            Ok(s) => s,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("Cannot read {}. {e}", pointer.display())),
        };
        let path = folder_read(&saved, home)
            .filter(|p| p.is_absolute() && p.is_dir())
            .ok_or_else(|| format!("Data folder unavailable. Reconnect the drive or check {}.", pointer.display()))?;
        return Ok(Some(path));
    };
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return Err("DICTAGRAM_DATA must be an absolute folder path.".into());
    }
    Ok(Some(path))
}

fn configured() -> Result<Option<PathBuf>, String> {
    resolve(&default_data_dir(), portable(), std::env::var_os("DICTAGRAM_DATA"))
}

/// Validate once, before loading settings. Never fall back to an older profile on a read error.
pub fn prepare() -> Result<(), String> {
    let root = configured()?;
    let path = root.clone().unwrap_or_else(default_data_dir);
    fs::create_dir_all(&path)
        .and_then(|_| {
            let trial = path.join(format!(".dictagram-{}.test", std::process::id()));
            drop(File::create_new(&trial)?);
            fs::remove_file(trial)
        })
        .map_err(|e| format!("Cannot write to the data folder {}. {e}", path.display()))?;
    ACTIVE.get_or_init(|| RwLock::new(root));
    Ok(())
}

pub fn data_dir() -> PathBuf {
    root().unwrap_or_else(default_data_dir)
}

/// None preserves the existing layout until the user chooses a single storage folder.
pub fn root() -> Option<PathBuf> {
    ACTIVE.get()?.read().unwrap().clone()
}

pub fn exports_dir() -> Option<PathBuf> {
    root().map(|p| p.join("exports"))
}

/// A long-running agent must stop accepting requests after another process changes profiles.
pub fn still_current() -> bool {
    configured().is_ok_and(|path| path == root())
}

pub fn relocate(to: &Path) -> Result<(), String> {
    if std::env::var_os("DICTAGRAM_DATA").is_some() {
        return Err("The data folder is set by DICTAGRAM_DATA.".into());
    }
    let models = crate::models_dir();
    let mut active = ACTIVE.get().ok_or("Data folder not initialized.")?.write().unwrap();
    if configured()? != *active {
        return Err("The data folder changed. Restart Dictagram first.".into());
    }
    let base = default_data_dir();
    migrate(active.as_deref().unwrap_or(&base), &models, to, &base, portable())
        .map_err(|e| format!("Could not change data folder. {e}"))?;
    *active = Some(to.to_owned());
    Ok(())
}

fn check_plain(meta: &fs::Metadata) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other("Choose a local folder without links or junctions."));
        }
    }
    if meta.is_symlink() {
        return Err(io::Error::other("Cannot copy a symbolic link."));
    }
    Ok(())
}

fn copy_file(from: &Path, to: &Path, created: &mut Vec<PathBuf>) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    check_plain(&meta)?;
    if !meta.is_file() {
        return Err(io::Error::other("Expected a regular data file."));
    }
    let mut input = File::open(from)?;
    let mut output = File::create_new(to)?;
    created.push(to.to_owned());
    io::copy(&mut input, &mut output)?;
    output.sync_all()
}

// Only copy Dictagram's persistent files. Never recurse into arbitrary folders or copy
// temporary files, update packages or a previous pointer.
fn migrate(from: &Path, models: &Path, to: &Path, base: &Path, home: Option<&Path>) -> io::Result<()> {
    use std::io::Write;

    let saved = folder_written(to, home);
    if !to.is_absolute() || folder_read(&saved, home).as_deref() != Some(to) {
        return Err(io::Error::other("Choose a valid absolute path."));
    }
    check_plain(&fs::symlink_metadata(to)?)?;
    let target = to.canonicalize()?;
    if target.starts_with(from.canonicalize()?)
        || (models.try_exists()? && target.starts_with(models.canonicalize()?))
        || fs::read_dir(to)?.next().is_some()
    {
        return Err(io::Error::other("Choose an empty folder outside the data and model folders."));
    }
    let mut created = Vec::new();
    let mut dirs = Vec::new();
    let result = (|| {
        for name in [
            "settings.txt",
            "words.txt",
            "history.tsv",
            "version.txt",
            "news.txt",
            "run.log",
            "paste.log",
        ] {
            let source = from.join(name);
            if source.try_exists()? {
                copy_file(&source, &to.join(name), &mut created)?;
            }
        }
        for name in ["recordings", "drafts", "models", "exports"] {
            let source = if name == "models" { models.to_owned() } else { from.join(name) };
            let dest = to.join(name);
            fs::create_dir(&dest)?;
            dirs.push(dest.clone());
            // Only a previous unified profile owns exports. A legacy output folder
            // may contain the user's unrelated documents.
            if (name == "exports" && from == base) || !source.try_exists()? {
                continue;
            }
            check_plain(&fs::symlink_metadata(&source)?)?;
            for entry in fs::read_dir(source)? {
                let entry = entry?;
                let file = entry.file_name().to_string_lossy().to_ascii_lowercase();
                let ours = match name {
                    "recordings" => file.ends_with(".wav"),
                    "drafts" => file.ends_with(".draft"),
                    "models" => {
                        matches!(file.as_str(), "silero_vad.onnx" | "tinylid.bin" | "tinypar.tpar")
                            || file.ends_with(".tzf")
                            || file.ends_with(".use")
                            || file.ends_with(".gz.part")
                    }
                    "exports" => [".txt", ".wav", ".srt", ".vtt", ".lrc", ".json"]
                        .iter()
                        .any(|ext| file.ends_with(ext)),
                    _ => false,
                };
                if ours {
                    copy_file(&entry.path(), &dest.join(entry.file_name()), &mut created)?;
                }
            }
        }
        let temp = base.join(format!(".data_path-{}.tmp", std::process::id()));
        let mut file = File::create_new(&temp)?;
        created.push(temp.clone());
        file.write_all(saved.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(temp, base.join(POINTER))
    })();
    if result.is_err() {
        for path in created {
            let _ = fs::remove_file(path);
        }
        for dir in dirs {
            let _ = fs::remove_dir(dir);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(test: impl FnOnce(&Path, &Path, &Path)) {
        let home = std::env::temp_dir().join(format!("dictagram-data-{}-{:?}", std::process::id(), std::thread::current().id()));
        fs::create_dir(&home).unwrap();
        let base = home.join("data");
        let to = home.join("new folder");
        fs::create_dir(&base).unwrap();
        fs::create_dir(&to).unwrap();
        test(&home, &base, &to);
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn portable_copy_survives_restart_and_keeps_originals() {
        profile(|home, base, to| {
            assert_eq!(resolve(base, Some(home), None).unwrap(), None);
            fs::create_dir(base.join("recordings")).unwrap();
            fs::create_dir(base.join("drafts")).unwrap();
            fs::create_dir(base.join("models")).unwrap();
            let files = [
                "history.tsv",
                "words.txt",
                "settings.txt",
                "recordings/1.wav",
                "drafts/1.draft",
                "models/en-fa.tzf",
                "models/fa.use",
                "models/tinylid.bin",
            ];
            for file in files {
                fs::write(base.join(file), file).unwrap();
            }
            fs::write(base.join("unrelated.txt"), "private").unwrap();
            fs::write(base.join("drafts/other.txt"), "private").unwrap();
            migrate(base, &base.join("models"), to, base, Some(home)).unwrap();
            assert_eq!(fs::read_to_string(base.join(POINTER)).unwrap(), "new folder");
            assert_eq!(resolve(base, Some(home), None).unwrap().as_deref(), Some(to));
            for file in files {
                for dir in [base, to] {
                    assert_eq!(fs::read_to_string(dir.join(file)).unwrap(), file);
                }
            }
            assert!(!to.join("unrelated.txt").exists());
            assert!(!to.join("drafts/other.txt").exists());
            fs::write(to.join("exports/test.srt"), "line").unwrap();
            let next = home.join("next");
            fs::create_dir(&next).unwrap();
            migrate(to, &to.join("models"), &next, base, Some(home)).unwrap();
            assert_eq!(resolve(base, Some(home), None).unwrap(), Some(next.clone()));
            assert_eq!(fs::read_to_string(next.join("exports/test.srt")).unwrap(), "line");
            assert!(next.join("models/en-fa.tzf").exists());
        });
    }

    #[test]
    fn installed_profile_and_environment_precedence() {
        profile(|_, base, to| {
            migrate(base, &base.join("models"), to, base, None).unwrap();
            assert_eq!(resolve(base, None, None).unwrap().as_deref(), Some(to));
            fs::rename(to, base.join("disconnected")).unwrap();
            assert!(resolve(base, None, None).is_err());
            assert_eq!(resolve(base, None, Some(base.into())).unwrap().as_deref(), Some(base));
            assert!(resolve(base, None, Some("relative".into())).is_err());
            fs::write(base.join(POINTER), "").unwrap();
            assert!(resolve(base, None, None).is_err());
        });
    }

    #[test]
    fn never_merge_or_nest_profiles() {
        profile(|_, base, to| {
            fs::write(to.join("settings.txt"), "unrelated").unwrap();
            assert!(migrate(base, &base.join("models"), to, base, None).is_err());
            assert_eq!(fs::read_to_string(to.join("settings.txt")).unwrap(), "unrelated");
            let inside = base.join("nested");
            fs::create_dir(&inside).unwrap();
            assert!(migrate(base, &base.join("models"), &inside, base, None).is_err());
            assert!(!base.join(POINTER).exists());
        });
    }

    #[test]
    fn failed_switch_preserves_previous_pointer_and_cleans_partial_copy() {
        profile(|home, base, to| {
            let current = home.join("current");
            fs::create_dir(&current).unwrap();
            fs::write(base.join(POINTER), "current").unwrap();
            fs::write(current.join("settings.txt"), "kept").unwrap();
            fs::create_dir(current.join("words.txt")).unwrap();
            assert!(migrate(&current, &current.join("models"), to, base, Some(home)).is_err());
            assert_eq!(resolve(base, Some(home), None).unwrap(), Some(current.clone()));
            assert_eq!(fs::read_to_string(current.join("settings.txt")).unwrap(), "kept");
            assert!(fs::read_dir(to).unwrap().next().is_none());
        });
    }
}
