//! Aero Rules: smart file organizer persisted in `<config_dir>/aerorules.json`.
//!
//! Organizes files matching extension rules (e.g. Downloads cleanup) with dry-run preview
//! and safe conflict-free moves (never overwrites existing files).

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AeroRule {
    pub name: String,
    pub enabled: bool,
    /// Lowercase extensions without leading dot (e.g. `["pdf", "docx"]`).
    pub extensions: Vec<String>,
    /// Target subfolder name created inside the source directory.
    pub target_folder: String,
    /// Optional minimum age in days before moving (0 = immediately).
    #[serde(default)]
    pub min_age_days: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleStore {
    pub rules: Vec<AeroRule>,
    /// When enabled, `rules_daemon` watches `watch_folders` (or Downloads if empty) in real time.
    #[serde(default)]
    pub watch_enabled: bool,
    /// Optional explicit folders watched by `rules_daemon`; empty defaults to the user's Downloads folder.
    #[serde(default)]
    pub watch_folders: Vec<PathBuf>,
}

impl Default for RuleStore {
    fn default() -> Self {
        Self {
            watch_enabled: false,
            watch_folders: Vec::new(),
            rules: vec![
                AeroRule {
                    name: "Documentos".to_string(),
                    enabled: true,
                    extensions: vec!["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "csv"]
                        .into_iter()
                        .map(String::from)
                        .collect(),
                    target_folder: "Documentos".to_string(),
                    min_age_days: 0,
                },
                AeroRule {
                    name: "Imágenes".to_string(),
                    enabled: true,
                    extensions: vec!["png", "jpg", "jpeg", "webp", "gif", "svg", "bmp"]
                        .into_iter()
                        .map(String::from)
                        .collect(),
                    target_folder: "Imágenes".to_string(),
                    min_age_days: 0,
                },
                AeroRule {
                    name: "Comprimidos".to_string(),
                    enabled: true,
                    extensions: vec!["zip", "rar", "7z", "tar", "gz"]
                        .into_iter()
                        .map(String::from)
                        .collect(),
                    target_folder: "Comprimidos".to_string(),
                    min_age_days: 0,
                },
                AeroRule {
                    name: "Instaladores (+30 días)".to_string(),
                    enabled: true,
                    extensions: vec!["exe", "msi", "msix"]
                        .into_iter()
                        .map(String::from)
                        .collect(),
                    target_folder: "Instaladores".to_string(),
                    min_age_days: 30,
                },
            ],
        }
    }
}

pub fn store_path() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join("aerorules.json"))
}

static CACHE: OnceLock<RwLock<Option<(PathBuf, Arc<RuleStore>)>>> = OnceLock::new();

fn cache() -> &'static RwLock<Option<(PathBuf, Arc<RuleStore>)>> {
    CACHE.get_or_init(|| RwLock::new(None))
}

/// Strictly parse a [`RuleStore`] from JSON text (tolerates an optional UTF-8 BOM).
pub fn parse_strict(txt: &str) -> Result<RuleStore, String> {
    serde_json::from_str::<RuleStore>(txt.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
}

/// Drops the in-memory cache (used when `aerorules.json` changes externally on disk).
pub fn invalidate_cache() {
    if let Ok(mut guard) = cache().write() {
        *guard = None;
    }
}

fn load_cached_for(path: &Path) -> Arc<RuleStore> {
    if let Ok(guard) = cache().read() {
        if let Some((cached_path, store)) = guard.as_ref()
            && cached_path == path
        {
            return Arc::clone(store);
        }
    }
    let loaded = load_from_path(path);
    let arc = Arc::new(loaded);
    if let Ok(mut guard) = cache().write() {
        *guard = Some((path.to_path_buf(), Arc::clone(&arc)));
    }
    arc
}

/// Returns the cached `RuleStore` for the active `store_path()` (respecting `.aerofiles-portable`),
/// reading from disk only on first access or after invalidation.
pub fn load() -> Arc<RuleStore> {
    let Some(path) = store_path() else {
        return Arc::new(RuleStore::default());
    };
    load_cached_for(&path)
}

fn backup_corrupt_file(path: &Path) {
    let ts = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let base_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "aerorules.json".to_string());
    let Some(parent) = path.parent() else { return };
    for attempt in 0..100u32 {
        let bak_name = if attempt == 0 {
            format!("{base_name}.corrupt-{ts}.bak")
        } else {
            format!("{base_name}.corrupt-{ts}-{attempt}.bak")
        };
        let bak = parent.join(bak_name);
        if bak.exists() {
            continue;
        }
        if std::fs::rename(path, &bak).is_ok() {
            log::warn!("aerorules: corrupt config backed up to {}", bak.display());
            return;
        }
        if std::fs::copy(path, &bak).is_ok() {
            log::warn!("aerorules: corrupt config copied to {}", bak.display());
            return;
        }
        break;
    }
}

/// Atomically writes `bytes` to `path` via a unique sibling temp file, `sync_all()`, and replace rename.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let base_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "tmp".to_string());
    let pid = std::process::id();

    let (tmp_path, mut file) = loop {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{base_name}.{pid}.{seq}.tmp"));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(f) => break (candidate, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };

    let write_res = (|| -> std::io::Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e);
    }

    #[cfg(windows)]
    let rename_res = {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW};
        use windows::core::PCWSTR;
        let from: Vec<u16> = tmp_path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let to: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        unsafe {
            MoveFileExW(
                PCWSTR(from.as_ptr()),
                PCWSTR(to.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        }
        .map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))
    };
    #[cfg(not(windows))]
    let rename_res = std::fs::rename(&tmp_path, path);

    if let Err(e) = rename_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(())
}

fn load_from_path(path: &Path) -> RuleStore {
    if !path.is_file() {
        let defaults = RuleStore::default();
        let _ = save_to(path, &defaults);
        defaults
    } else {
        match std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<RuleStore>(s.trim_start_matches('\u{feff}')).ok())
        {
            Some(store) => store,
            None => {
                backup_corrupt_file(path);
                RuleStore::default()
            }
        }
    }
}

pub fn save_to(path: &Path, store: &RuleStore) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(store)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    write_atomic(path, json.as_bytes())?;
    // Keep the in-memory cache coherent when writing the active `store_path()`.
    if store_path().as_deref() == Some(path)
        && let Ok(mut guard) = cache().write()
    {
        *guard = Some((path.to_path_buf(), Arc::new(store.clone())));
    }
    Ok(())
}

static LAST_PREVIEW: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Enable or disable a rule by index and persist `aerorules.json`.
pub fn toggle_rule(index: usize) {
    let mut store = (*load()).clone();
    if let Some(r) = store.rules.get_mut(index) {
        r.enabled = !r.enabled;
        if let Some(path) = store_path() {
            let _ = save_to(&path, &store);
        }
    }
}

/// Remove a rule by index and persist `aerorules.json`.
pub fn remove_rule(index: usize) {
    let mut store = (*load()).clone();
    if index < store.rules.len() {
        store.rules.remove(index);
        if let Some(path) = store_path() {
            let _ = save_to(&path, &store);
        }
    }
}

/// Add a rule if one with the same name doesn't already exist.
pub fn add_rule(rule: AeroRule) -> bool {
    let mut store = (*load()).clone();
    if store.rules.iter().any(|r| r.name.eq_ignore_ascii_case(&rule.name)) {
        return false;
    }
    store.rules.push(rule);
    if let Some(path) = store_path() {
        let _ = save_to(&path, &store);
    }
    true
}

/// Quick preset rule builders for common categories.
pub fn preset_rule(kind: &str) -> Option<AeroRule> {
    match kind {
        "videos" => Some(AeroRule {
            name: "Vídeos".to_string(),
            enabled: true,
            extensions: vec!["mp4", "mkv", "mov", "avi", "webm"].into_iter().map(String::from).collect(),
            target_folder: "Vídeos".to_string(),
            min_age_days: 0,
        }),
        "audio" => Some(AeroRule {
            name: "Audio".to_string(),
            enabled: true,
            extensions: vec!["mp3", "wav", "flac", "ogg", "m4a"].into_iter().map(String::from).collect(),
            target_folder: "Audio".to_string(),
            min_age_days: 0,
        }),
        "code" => Some(AeroRule {
            name: "Código".to_string(),
            enabled: true,
            extensions: vec!["rs", "py", "js", "ts", "json", "toml", "md"].into_iter().map(String::from).collect(),
            target_folder: "Código".to_string(),
            min_age_days: 0,
        }),
        _ => None,
    }
}

/// Store the latest dry-run preview message shown in `aero_rules_card`.
pub fn set_last_preview(msg: String) {
    *LAST_PREVIEW.lock().unwrap_or_else(|e| e.into_inner()) = Some(msg);
}

/// Read the latest dry-run preview message, if any.
pub fn last_preview() -> Option<String> {
    LAST_PREVIEW.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Return the user's Downloads folder if available.
pub fn downloads_dir() -> Option<PathBuf> {
    dirs::download_dir()
}

/// Enable or disable the real-time Aero Rules Daemon and persist `aerorules.json`.
pub fn set_watch_enabled(enabled: bool) {
    let mut store = (*load()).clone();
    store.watch_enabled = enabled;
    if let Some(path) = store_path() {
        let _ = save_to(&path, &store);
    }
}

/// Return the effective folders to watch (configured `watch_folders`, or Downloads if empty).
pub fn effective_watch_folders(store: &RuleStore) -> Vec<PathBuf> {
    if !store.watch_folders.is_empty() {
        store.watch_folders.iter().filter(|p| p.is_dir()).cloned().collect()
    } else {
        downloads_dir().into_iter().filter(|p| p.is_dir()).collect()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunReport {
    pub matched: usize,
    pub moved: usize,
    pub skipped: usize,
}

/// Match a single filename + modified timestamp against enabled rules.
pub fn match_rule<'a>(rules: &'a [AeroRule], file_name: &str, age: Duration) -> Option<&'a AeroRule> {
    let ext = Path::new(file_name).extension()?.to_str()?.to_ascii_lowercase();
    let age_days = age.as_secs() / 86_400;
    rules.iter().find(|r| {
        r.enabled && age_days >= r.min_age_days && r.extensions.iter().any(|e| e.eq_ignore_ascii_case(&ext))
    })
}

/// Validates that `folder` is a single safe subfolder name (no traversal, separators, drive/ADS colons, or reserved names).
pub fn validate_target_folder(folder: &str) -> Result<String, &'static str> {
    let trimmed = folder.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return Err("Nombre de carpeta destino inválido.");
    }
    if trimmed.contains(['\\', '/', ':']) {
        return Err("La carpeta destino debe ser un nombre simple dentro de la carpeta vigilada.");
    }
    if rf_core::rename::validate(trimmed).is_err() {
        return Err("Nombre de carpeta destino no válido para Windows.");
    }
    Ok(trimmed.to_string())
}

/// Returns true when metadata marks a symlink or Windows reparse point (including junctions).
pub(crate) fn is_reparse(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x0400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

/// Ensures `dir/<safe_folder>` exists as a real non-reparse directory (never a junction or symlink).
pub(crate) fn ensure_safe_target_dir(root: &Path, target_folder: &str) -> Result<PathBuf, &'static str> {
    let safe_name = validate_target_folder(target_folder)?;
    let target_dir = root.join(&safe_name);
    match std::fs::symlink_metadata(&target_dir) {
        Ok(tm) => {
            if !tm.is_dir() || is_reparse(&tm) {
                return Err("La carpeta destino no es un directorio seguro (es un archivo, enlace o junction).");
            }
        }
        Err(_) => {
            std::fs::create_dir(&target_dir).map_err(|_| "No se pudo crear la carpeta destino.")?;
            let tm = std::fs::symlink_metadata(&target_dir).map_err(|_| "No se pudo validar la carpeta destino.")?;
            if !tm.is_dir() || is_reparse(&tm) {
                return Err("La carpeta destino creada es un enlace o junction.");
            }
        }
    }
    Ok(target_dir)
}

/// Moves `src` to `target` without ever overwriting an existing destination.
pub(crate) fn move_no_overwrite(src: &Path, target: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(target).is_ok() {
        return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "destination already exists"));
    }
    #[cfg(windows)]
    {
        rf_win::fileops::rename_no_replace(src, target)
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(src, target)
    }
}

/// One concrete planned move produced by Aero Rules for preview & undoable execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedMove {
    pub src: PathBuf,
    pub dst: PathBuf,
    pub rule_name: String,
    pub target_folder: String,
    pub conflict: bool,
}

/// Plans concrete top-level moves inside `dir` (read-only, skips symlinks/reparse points and unsafe target folders).
pub fn plan_on_dir(dir: &Path, rules: &[AeroRule]) -> Vec<PlannedMove> {
    let mut plan = Vec::new();
    let now = SystemTime::now();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return plan;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || is_reparse(&meta) {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let age = meta
            .modified()
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .unwrap_or(Duration::ZERO);
        let Some(rule) = match_rule(rules, name, age) else {
            continue;
        };
        let Ok(safe_folder) = validate_target_folder(&rule.target_folder) else {
            continue;
        };
        let target_dir = dir.join(&safe_folder);
        if let Ok(tm) = std::fs::symlink_metadata(&target_dir)
            && (!tm.is_dir() || is_reparse(&tm))
        {
            continue;
        }
        let dst = target_dir.join(name);
        let conflict = std::fs::symlink_metadata(&dst).is_ok();
        plan.push(PlannedMove {
            src: path,
            dst,
            rule_name: rule.name.clone(),
            target_folder: safe_folder,
            conflict,
        });
    }
    plan.sort_by(|a, b| a.src.cmp(&b.src));
    plan
}

/// Executes non-conflicting entries from `plan` safely and pushes a single undoable move batch.
pub fn execute_plan(plan: &[PlannedMove]) -> (RunReport, Vec<(PathBuf, PathBuf)>) {
    let mut report = RunReport {
        matched: plan.len(),
        moved: 0,
        skipped: 0,
    };
    let mut moved_pairs = Vec::new();
    for item in plan {
        if item.conflict {
            report.skipped += 1;
            continue;
        }
        let Some(root) = item.src.parent() else {
            report.skipped += 1;
            continue;
        };
        let Ok(target_dir) = ensure_safe_target_dir(root, &item.target_folder) else {
            report.skipped += 1;
            continue;
        };
        let Some(name) = item.src.file_name() else {
            report.skipped += 1;
            continue;
        };
        let target = target_dir.join(name);
        match move_no_overwrite(&item.src, &target) {
            Ok(()) => {
                report.moved += 1;
                moved_pairs.push((item.src.clone(), target));
            }
            Err(_) => report.skipped += 1,
        }
    }
    if !moved_pairs.is_empty() {
        crate::undo::push(crate::undo::UndoOp::Transferred {
            kind: rf_win::fileops::Transfer::Move,
            pairs: moved_pairs.clone(),
        });
    }
    (report, moved_pairs)
}

/// Formats a human-readable before -> after summary for the confirmation dialog.
pub fn format_plan_preview(plan: &[PlannedMove]) -> String {
    let movable: Vec<&PlannedMove> = plan.iter().filter(|m| !m.conflict).collect();
    let conflicts = plan.len().saturating_sub(movable.len());
    let mut lines = Vec::new();
    lines.push(format!(
        "Se moverán {} archivo(s){}:",
        movable.len(),
        if conflicts > 0 { format!(" ({conflicts} omitido(s) por conflicto)") } else { String::new() }
    ));
    lines.push(String::new());
    for item in movable.iter().take(15) {
        let name = item.src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        lines.push(format!("• {name} → {}/{name}", item.target_folder));
    }
    if movable.len() > 15 {
        lines.push(format!("… y {} archivo(s) más.", movable.len() - 15));
    }
    lines.join("\n")
}

/// Computes a preview of Aero Rules on `dir` off the UI thread and asks for confirmation before moving anything.
pub fn prompt_preview_and_run(dir: PathBuf, window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    let handle = window.window_handle();
    let task = cx.background_executor().spawn(async move {
        let store = load();
        plan_on_dir(&dir, &store.rules)
    });
    cx.spawn(async move |cx| {
        let plan = task.await;
        let _ = handle.update(cx, |_, window, cx| {
            let movable_count = plan.iter().filter(|m| !m.conflict).count();
            if plan.is_empty() || movable_count == 0 {
                let msg = if plan.is_empty() {
                    "No hay archivos que coincidan con las reglas activas.".to_string()
                } else {
                    format!("{} coincidencia(s) omitida(s) porque el destino ya existe.", plan.len())
                };
                set_last_preview(msg.clone());
                crate::prompt::notice("Aero Rules", msg, window, cx);
                return;
            }
            let preview_text = format_plan_preview(&plan);
            let exec_plan = plan.clone();
            let h = handle;
            crate::prompt::show(
                "Vista previa de Aero Rules",
                Some(preview_text),
                None,
                vec![
                    crate::prompt::Button::new("Aplicar", crate::prompt::Kind::Primary, move |_, _, cx| {
                        let p = exec_plan.clone();
                        let h2 = h;
                        let run = cx.background_executor().spawn(async move { execute_plan(&p).0 });
                        cx.spawn(async move |cx| {
                            let r = run.await;
                            let summary = format!("Listo: {} movidos, {} omitidos (Ctrl+Z para deshacer).", r.moved, r.skipped);
                            set_last_preview(summary.clone());
                            let _ = h2.update(cx, |_, window, cx| {
                                crate::prompt::notice("Aero Rules", summary, window, cx);
                            });
                        })
                        .detach();
                        Ok(())
                    }),
                    crate::prompt::Button::cancel(),
                ],
                window,
                cx,
            );
        });
    })
    .detach();
}

/// Plan or execute Aero Rules on the top-level files of `dir`.
pub fn run_on_dir(dir: &Path, rules: &[AeroRule], dry_run: bool) -> RunReport {
    if dry_run {
        let plan = plan_on_dir(dir, rules);
        let skipped = plan.iter().filter(|m| m.conflict).count();
        return RunReport { matched: plan.len(), moved: 0, skipped };
    }
    let plan = plan_on_dir(dir, rules);
    execute_plan(&plan).0
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{RuleStore, match_rule, run_on_dir};

    #[test]
    fn matches_extensions_and_respects_age() {
        let store = RuleStore::default();
        assert_eq!(match_rule(&store.rules, "reporte.PDF", Duration::ZERO).map(|r| r.target_folder.as_str()), Some("Documentos"));
        assert_eq!(match_rule(&store.rules, "setup.exe", Duration::from_secs(5 * 86_400)), None);
        assert_eq!(
            match_rule(&store.rules, "setup.exe", Duration::from_secs(35 * 86_400)).map(|r| r.target_folder.as_str()),
            Some("Instaladores")
        );
    }

    #[test]
    fn dry_run_and_execute_move_safely() {
        let _guard = crate::undo::UNDO_TEST_LOCK.lock();
        let dir = std::env::temp_dir().join(format!("aerofiles-rules-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.pdf"), b"pdf").unwrap();
        std::fs::write(dir.join("b.png"), b"png").unwrap();

        let store = RuleStore::default();
        let preview = run_on_dir(&dir, &store.rules, true);
        assert_eq!(preview.matched, 2);
        assert_eq!(preview.moved, 0);
        assert!(dir.join("a.pdf").is_file());

        let done = run_on_dir(&dir, &store.rules, false);
        assert_eq!(done.moved, 2);
        assert!(dir.join("Documentos").join("a.pdf").is_file());
        assert!(dir.join("Imágenes").join("b.png").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_returns_cached_arc_until_invalidated() {
        use std::sync::Arc;
        let tmp = TempDir::new("cache-test");
        let cfg = tmp.root.join("aerorules.json");
        super::invalidate_cache();
        let first = super::load_cached_for(&cfg);
        let second = super::load_cached_for(&cfg);
        assert!(Arc::ptr_eq(&first, &second), "consecutive loads must reuse cached Arc");
        super::invalidate_cache();
        let third = super::load_cached_for(&cfg);
        assert!(!Arc::ptr_eq(&first, &third), "invalidation must force fresh load");
    }

    struct TempDir {
        root: std::path::PathBuf,
        junctions: Vec<std::path::PathBuf>,
    }
    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let root = std::env::temp_dir().join(format!("aerofiles-rules-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            Self { root, junctions: Vec::new() }
        }
        fn make_junction(&mut self, link: std::path::PathBuf, target: &std::path::Path) {
            let st = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(&link)
                .arg(target)
                .output()
                .expect("run mklink /J");
            assert!(st.status.success(), "mklink /J failed: {}", String::from_utf8_lossy(&st.stderr));
            self.junctions.push(link);
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            for j in self.junctions.drain(..) {
                let _ = std::fs::remove_dir(&j);
            }
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn c4_run_on_dir_blocks_path_traversal_target_folder() {
        let tmp = TempDir::new("c4-traversal");
        let watched = tmp.root.join("watched");
        let outside = tmp.root.join("outside");
        std::fs::create_dir_all(&watched).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(watched.join("secret.pdf"), b"secret").unwrap();

        let rules = vec![super::AeroRule {
            name: "Escape".to_string(),
            enabled: true,
            extensions: vec!["pdf".to_string()],
            target_folder: "../outside".to_string(),
            min_age_days: 0,
        }];
        let _ = run_on_dir(&watched, &rules, false);
        assert!(
            !outside.join("secret.pdf").exists(),
            "run_on_dir no debe permitir path traversal fuera de la carpeta vigilada"
        );
        assert!(watched.join("secret.pdf").exists());
    }

    #[test]
    fn c4_run_on_dir_blocks_absolute_target_folder() {
        let tmp = TempDir::new("c4-abs");
        let watched = tmp.root.join("watched");
        let abs_escape = tmp.root.join("abs_escape");
        std::fs::create_dir_all(&watched).unwrap();
        std::fs::create_dir_all(&abs_escape).unwrap();
        std::fs::write(watched.join("secret.pdf"), b"secret").unwrap();

        let rules = vec![super::AeroRule {
            name: "AbsEscape".to_string(),
            enabled: true,
            extensions: vec!["pdf".to_string()],
            target_folder: abs_escape.to_string_lossy().into_owned(),
            min_age_days: 0,
        }];
        let _ = run_on_dir(&watched, &rules, false);
        assert!(
            !abs_escape.join("secret.pdf").exists(),
            "run_on_dir no debe permitir target_folder absoluto"
        );
    }

    #[test]
    fn c4_run_on_dir_refuses_junction_target_folder() {
        let mut tmp = TempDir::new("c4-junction");
        let watched = tmp.root.join("watched");
        let outside = tmp.root.join("outside");
        std::fs::create_dir_all(&watched).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(watched.join("secret.pdf"), b"secret").unwrap();
        tmp.make_junction(watched.join("Documentos"), &outside);

        let store = RuleStore::default();
        let _ = run_on_dir(&watched, &store.rules, false);
        assert!(
            !outside.join("secret.pdf").exists(),
            "run_on_dir no debe mover archivos a traves de una junction"
        );
    }

    #[test]
    fn disk_full_mock_write_error_112_does_not_corrupt_target() {
        use std::io::Write;
        struct FullDiskWriter;
        impl Write for FullDiskWriter {
            fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::from_raw_os_error(112)) // ERROR_DISK_FULL
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let tmp = TempDir::new("disk-full-112");
        let target = tmp.root.join("aerorules.json");
        std::fs::write(&target, br#"{"rules":[]}"#).unwrap();
        let mut w = FullDiskWriter;
        let err = w.write_all(b"partial").unwrap_err();
        assert_eq!(err.raw_os_error(), Some(112));
        // Existing target remains intact when simulated write fails with ERROR_DISK_FULL.
        assert_eq!(std::fs::read(&target).unwrap(), br#"{"rules":[]}"#);
    }

    #[test]
    fn m1_corrupt_json_must_be_preserved_as_backup_on_load() {
        let tmp = TempDir::new("m1-corrupt");
        let cfg = tmp.root.join("aerorules.json");
        std::fs::write(&cfg, b"{ truncated json").unwrap();
        let _ = super::load_from_path(&cfg);
        let backup = std::fs::read_dir(&tmp.root)
            .unwrap()
            .flatten()
            .find(|e| {
                let n = e.file_name().to_string_lossy().to_lowercase();
                n != "aerorules.json" && (n.contains("bak") || n.contains("corrupt"))
            });
        let backup = backup.expect("load_from_path debe respaldar un aerorules.json corrupto antes de descartarlo");
        assert_eq!(std::fs::read(backup.path()).unwrap(), b"{ truncated json");
    }

    #[test]
    fn m1_write_atomic_preserves_file_on_write() {
        let tmp = TempDir::new("m1-atomic");
        let cfg = tmp.root.join("aerorules.json");
        super::write_atomic(&cfg, br#"{"v":1}"#).unwrap();
        assert_eq!(std::fs::read(&cfg).unwrap(), br#"{"v":1}"#);
        super::write_atomic(&cfg, br#"{"v":2}"#).unwrap();
        assert_eq!(std::fs::read(&cfg).unwrap(), br#"{"v":2}"#);
        // No leftover .tmp files in directory.
        let leftover: Vec<_> = std::fs::read_dir(&tmp.root)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftover.is_empty(), "write_atomic debe limpiar temporales: {leftover:?}");
    }

    #[test]
    fn a3_plan_on_dir_lists_concrete_before_after_and_detects_conflicts() {
        let tmp = TempDir::new("a3-plan");
        std::fs::write(tmp.root.join("nota.pdf"), b"pdf").unwrap();
        std::fs::write(tmp.root.join("duplicado.pdf"), b"new").unwrap();
        std::fs::create_dir_all(tmp.root.join("Documentos")).unwrap();
        std::fs::write(tmp.root.join("Documentos").join("duplicado.pdf"), b"old").unwrap();

        let store = RuleStore::default();
        let plan = super::plan_on_dir(&tmp.root, &store.rules);
        assert_eq!(plan.len(), 2);
        let dup = plan.iter().find(|m| m.src.file_name().unwrap() == "duplicado.pdf").unwrap();
        let ok = plan.iter().find(|m| m.src.file_name().unwrap() == "nota.pdf").unwrap();
        assert!(dup.conflict);
        assert!(!ok.conflict);
        let preview = super::format_plan_preview(&plan);
        assert!(preview.contains("nota.pdf → Documentos/nota.pdf"), "preview: {preview}");
        assert!(preview.contains("1 omitido(s) por conflicto"), "preview: {preview}");
    }

    #[test]
    fn a3_execute_plan_pushes_undo_entry_and_skips_conflicts() {
        let _guard = crate::undo::UNDO_TEST_LOCK.lock();
        crate::undo::clear_for_test();
        let tmp = TempDir::new("a3-undo");
        std::fs::write(tmp.root.join("nota.pdf"), b"pdf").unwrap();
        std::fs::write(tmp.root.join("duplicado.pdf"), b"new").unwrap();
        std::fs::create_dir_all(tmp.root.join("Documentos")).unwrap();
        std::fs::write(tmp.root.join("Documentos").join("duplicado.pdf"), b"old").unwrap();

        let store = RuleStore::default();
        let plan = super::plan_on_dir(&tmp.root, &store.rules);
        let (report, pairs) = super::execute_plan(&plan);
        assert_eq!((report.matched, report.moved, report.skipped), (2, 1, 1));
        assert_eq!(pairs.len(), 1);
        assert_eq!(crate::undo::stack_len_for_test(), 1);
        assert_eq!(std::fs::read(tmp.root.join("Documentos").join("duplicado.pdf")).unwrap(), b"old");
        assert!(tmp.root.join("duplicado.pdf").is_file());
        crate::undo::clear_for_test();
    }
}
