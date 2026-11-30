//! Unsaved work kept safe: while there are unsaved changes the page writes the project to a
//! recovery file every minute, and a clean exit (or saving) removes it. Each running editor has
//! its own file and holds a lock file open next to it; a recovery file whose lock nobody holds
//! was left by an editor that crashed or lost power, and is offered back at the next start.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct Recovery {
    dir: PathBuf,
    file: PathBuf,
    _lock: Mutex<Option<File>>,
}

/// Opened so no other process can open it while this one runs (on Windows; elsewhere a plain
/// file, and every recovery file looks left over).
fn hold(path: &Path) -> std::io::Result<File> {
    let mut o = OpenOptions::new();
    o.write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.share_mode(0);
    }
    o.open(path)
}

fn lock_of(file: &Path) -> PathBuf {
    file.with_extension("lock")
}

impl Recovery {
    pub fn new(dir: PathBuf) -> Recovery {
        let _ = std::fs::create_dir_all(&dir);
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let file = dir.join(format!("recovery-{stamp}-{}.3dtools", std::process::id()));
        let lock = hold(&lock_of(&file)).ok();
        Recovery { dir, file, _lock: Mutex::new(lock) }
    }

    /// The project (JSON text), written to a temporary file first so a crash mid-write leaves
    /// the last good copy.
    pub fn write(&self, body: &[u8]) -> Result<(), String> {
        let tmp = self.file.with_extension("saving");
        std::fs::write(&tmp, body).map_err(|e| format!("Could not write the recovery file: {e}"))?;
        std::fs::rename(&tmp, &self.file).map_err(|e| format!("Could not write the recovery file: {e}"))
    }

    /// Nothing unsaved any more (saved, a new project, or closing on purpose).
    pub fn clear(&self) {
        let _ = std::fs::remove_file(&self.file);
    }

    /// At exit: the file and the lock both go.
    pub fn finish(&self) {
        self.clear();
        self._lock.lock().unwrap().take();
        let _ = std::fs::remove_file(lock_of(&self.file));
    }

    /// Recovery files left by editors that are no longer running, newest first, with when
    /// each was last written (ms since 1970).
    pub fn left_over(&self) -> Vec<(String, u64)> {
        let mut out = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return out };
        for e in entries.flatten() {
            let p = e.path();
            if p == self.file || p.extension().is_none_or(|x| x != "3dtools") {
                continue;
            }
            // somebody's lock still held: that editor is running
            let lock = lock_of(&p);
            if lock.exists() && hold(&lock).is_err() {
                continue;
            }
            let when = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
            out.push((p.to_string_lossy().into_owned(), when));
        }
        out.sort_by_key(|x| std::cmp::Reverse(x.1));
        out
    }

    /// Forget a left-over file (restored, or not wanted). Only files in the recovery folder.
    pub fn discard(&self, file: &str) -> Result<(), String> {
        let p = PathBuf::from(file);
        if p.parent() != Some(self.dir.as_path()) || p == self.file {
            return Err("not a left-over recovery file".into());
        }
        let _ = std::fs::remove_file(lock_of(&p));
        std::fs::remove_file(&p).map_err(|e| e.to_string())
    }
}
