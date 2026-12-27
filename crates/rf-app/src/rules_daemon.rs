//! Aero Rules Daemon: real-time background folder watcher backed by `notify` (already in workspace).
//! Watches configured folders (Downloads by default) with debouncing and strictly skips active
//! browser/downloader temporary files (`.crdownload`, `.part`, `.tmp`, etc.) and locked files.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

const DEBOUNCE: Duration = Duration::from_millis(1500);
const POLL_TICK: Duration = Duration::from_millis(350);
const MAX_LOG: usize = 30;

/// Active download / temporary extensions that must NEVER be touched while writing.
const IGNORED_EXTS: &[&str] = &[
    "crdownload", "part", "partial", "tmp", "temp", "opdownload", "download", "!ut", "aria2", "bc!", "filepart",
];

const IGNORED_NAMES: &[&str] = &["desktop.ini", "thumbs.db", ".ds_store"];

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct DaemonEvent {
    pub file_name: String,
    pub target_folder: String,
}

struct DaemonHandle {
    stop: Arc<AtomicBool>,
    _watcher: Option<RecommendedWatcher>,
    _thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for DaemonHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Drop watcher first so `recv_timeout` exits promptly.
        self._watcher.take();
        if let Some(h) = self._thread.take() {
            let _ = h.join();
        }
    }
}

static DAEMON: Mutex<Option<DaemonHandle>> = Mutex::new(None);
static RECENT: Mutex<VecDeque<DaemonEvent>> = Mutex::new(VecDeque::new());

pub fn is_ignored_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return true;
    };
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("~$") || IGNORED_NAMES.contains(&lower.as_str()) {
        return true;
    }
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        let e = ext.to_ascii_lowercase();
        if IGNORED_EXTS.contains(&e.as_str()) {
            return true;
        }
    }
    false
}

/// Checks that a file exists, is not a symlink/reparse point, is not empty-locked, and has a stable byte length across a short pause.
fn is_file_ready(path: &Path) -> bool {
    let Ok(m1) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if !m1.is_file() || crate::rules::is_reparse(&m1) {
        return false;
    }
    let len1 = m1.len();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Require non-exclusive open capability (fails if another app holds an exclusive write lock).
        if std::fs::OpenOptions::new().read(true).share_mode(0x0000_0007).open(path).is_err() {
            return false;
        }
    }
    std::thread::sleep(Duration::from_millis(120));
    let Ok(m2) = std::fs::symlink_metadata(path) else {
        return false;
    };
    m2.is_file() && !crate::rules::is_reparse(&m2) && m2.len() == len1
}

/// Returns whether `path` is a direct child of one of the watched roots (avoids infinite loops inside target subfolders).
fn watched_root_of(path: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    let parent = path.parent()?;
    roots.iter().find(|r| r.as_path() == parent).cloned()
}

#[allow(dead_code)]
pub fn is_running() -> bool {
    DAEMON.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

#[allow(dead_code)]
pub fn recent_events() -> Vec<DaemonEvent> {
    RECENT.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
}

fn push_event(file_name: String, target_folder: String) {
    let msg = format!("Aero Rules movió '{file_name}' → {target_folder}/");
    crate::rules::set_last_preview(msg);
    let mut q = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    q.push_front(DaemonEvent { file_name, target_folder });
    while q.len() > MAX_LOG {
        q.pop_back();
    }
}

/// Syncs the background watcher with `aerorules.json` (`watch_enabled` + `watch_folders`).
pub fn sync_from_config() {
    let store = crate::rules::load();
    if store.watch_enabled {
        let folders = crate::rules::effective_watch_folders(&store);
        if folders.is_empty() {
            stop();
            return;
        }
        start(folders);
    } else {
        stop();
    }
}

pub fn stop() {
    let handle = DAEMON.lock().unwrap_or_else(|e| e.into_inner()).take();
    drop(handle);
}

pub fn start(roots: Vec<PathBuf>) {
    stop();
    let stop_flag = Arc::new(AtomicBool::new(false));
    let (tx, rx) = std::sync::mpsc::channel::<notify::Result<notify::Event>>();
    let mut watcher = match notify::recommended_watcher(move |res| {
        let _ = tx.send(res);
    }) {
        Ok(w) => w,
        Err(e) => {
            log::warn!("aero rules daemon: watcher init failed: {e}");
            return;
        }
    };
    let mut active_roots = Vec::new();
    for dir in roots {
        if let Err(e) = watcher.watch(&dir, RecursiveMode::NonRecursive) {
            log::warn!("aero rules daemon: cannot watch {}: {e}", dir.display());
        } else {
            active_roots.push(dir);
        }
    }
    if active_roots.is_empty() {
        return;
    }
    // Watch `aerorules.json`'s directory so manual edits on disk invalidate the in-memory cache.
    let config_path = crate::rules::store_path();
    if let Some(cfg_parent) = config_path.as_deref().and_then(Path::parent)
        && !active_roots.iter().any(|r| r.as_path() == cfg_parent)
    {
        let _ = watcher.watch(cfg_parent, RecursiveMode::NonRecursive);
    }
    let stop_worker = stop_flag.clone();
    let thread = std::thread::Builder::new()
        .name("aero-rules-daemon".into())
        .spawn(move || {
            let mut pending: HashMap<PathBuf, Instant> = HashMap::new();
            while !stop_worker.load(Ordering::Acquire) {
                match rx.recv_timeout(POLL_TICK) {
                    Ok(Ok(ev)) => {
                        if matches!(ev.kind, EventKind::Access(_) | EventKind::Remove(_)) {
                            continue;
                        }
                        for path in ev.paths {
                            if config_path.as_deref() == Some(path.as_path()) {
                                crate::rules::invalidate_cache();
                                continue;
                            }
                            if watched_root_of(&path, &active_roots).is_some() && !is_ignored_file(&path) {
                                pending.insert(path, Instant::now());
                            }
                        }
                    }
                    Ok(Err(e)) => {
                        log::debug!("aero rules daemon event error: {e}");
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                }
                let now = Instant::now();
                let ready: Vec<PathBuf> = pending
                    .iter()
                    .filter_map(|(p, t)| (now.duration_since(*t) >= DEBOUNCE).then(|| p.clone()))
                    .collect();
                if ready.is_empty() {
                    continue;
                }
                let store = crate::rules::load();
                let wall_now = SystemTime::now();
                for path in ready {
                    pending.remove(&path);
                    if !store.watch_enabled || is_ignored_file(&path) || !is_file_ready(&path) {
                        continue;
                    }
                    let Some(root) = watched_root_of(&path, &active_roots) else {
                        continue;
                    };
                    let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
                        continue;
                    };
                    let age = std::fs::symlink_metadata(&path)
                        .ok()
                        .filter(|m| m.is_file() && !crate::rules::is_reparse(m))
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| wall_now.duration_since(t).ok())
                        .unwrap_or(Duration::ZERO);
                    let Some(rule) = crate::rules::match_rule(&store.rules, &name, age) else {
                        continue;
                    };
                    let Ok(target_dir) = crate::rules::ensure_safe_target_dir(&root, &rule.target_folder) else {
                        continue;
                    };
                    let target = target_dir.join(&name);
                    if crate::rules::move_no_overwrite(&path, &target).is_ok() {
                        log::info!("aero rules daemon: moved {} -> {}", path.display(), target.display());
                        push_event(name, rule.target_folder.clone());
                    }
                }
            }
        })
        .ok();
    *DAEMON.lock().unwrap_or_else(|e| e.into_inner()) = Some(DaemonHandle {
        stop: stop_flag,
        _watcher: Some(watcher),
        _thread: thread,
    });
    log::info!("aero rules daemon started");
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::is_ignored_file;

    #[test]
    fn skips_active_downloads_and_temp_files() {
        assert!(is_ignored_file(Path::new("video.mp4.crdownload")));
        assert!(is_ignored_file(Path::new("archive.zip.part")));
        assert!(is_ignored_file(Path::new("setup.exe.tmp")));
        assert!(is_ignored_file(Path::new("doc.aria2")));
        assert!(is_ignored_file(Path::new("~$report.docx")));
        assert!(is_ignored_file(Path::new("desktop.ini")));
        assert!(!is_ignored_file(Path::new("reporte.pdf")));
        assert!(!is_ignored_file(Path::new("foto.png")));
    }
}
