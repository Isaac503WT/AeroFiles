//! Undo (Ctrl+Z) and redo (Ctrl+Y) for operations done in rustyfiles. The shell's own undo
//! stack is not scriptable, so we record what each operation did and run the inverse.

use crate::t;
use std::path::{Path, PathBuf};

use gpui_kit::*;
use parking_lot::Mutex;
use rf_win::fileops::Transfer;

#[derive(Debug, Clone)]
pub enum UndoOp {
    Renamed { from: PathBuf, to: PathBuf },
    /// An entire bulk rename applied in one swap-safe batch (single undo/redo entry).
    BulkRenamed { dir: PathBuf, pairs: Vec<(String, String)> },
    Created { path: PathBuf },
    /// Several items made by one command (the shortcuts of "Paste shortcut" or "Create shortcut"): one Ctrl+Z takes them all away.
    CreatedAll { paths: Vec<PathBuf> },
    /// (source, result) pairs reported by the shell.
    Transferred { kind: Transfer, pairs: Vec<(PathBuf, PathBuf)> },
    /// (original path, path inside the Recycle Bin)
    Recycled { pairs: Vec<(PathBuf, PathBuf)> },
    /// "Flatten folder" on `dir`.
    Flattened { dir: PathBuf, rec: crate::ops::Flattened },
    /// One run of the folder organizer (all its moves, renames and recycled files).
    Organized { rec: crate::organizer::Record },
}

static STACK: Mutex<Vec<UndoOp>> = Mutex::new(Vec::new());
static REDO: Mutex<Vec<UndoOp>> = Mutex::new(Vec::new());
const MAX: usize = 50;

#[cfg(test)]
pub(crate) static UNDO_TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
pub(crate) fn clear_for_test() {
    STACK.lock().clear();
    REDO.lock().clear();
}

#[cfg(test)]
pub(crate) fn stack_len_for_test() -> usize {
    STACK.lock().len()
}

/// Outcome of moving `(from, to)` pairs exactly without ever overwriting occupied destinations.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct MovePairsOutcome {
    pub moved: Vec<(PathBuf, PathBuf)>,
    pub skipped_occupied: Vec<(PathBuf, PathBuf)>,
    pub errors: Vec<String>,
}

fn is_reparse_meta(meta: &std::fs::Metadata) -> bool {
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

fn is_already_exists(err: &std::io::Error) -> bool {
    err.kind() == std::io::ErrorKind::AlreadyExists || matches!(err.raw_os_error(), Some(80 | 183))
}

fn is_cross_volume(err: &std::io::Error) -> bool {
    err.raw_os_error() == Some(17) // ERROR_NOT_SAME_DEVICE
}

fn copy_dir_no_reparse(src: &Path, dst: &Path) -> std::io::Result<(u64, u64)> {
    let mut files = 0u64;
    let mut bytes = 0u64;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let sp = entry.path();
        let meta = std::fs::symlink_metadata(&sp)?;
        if is_reparse_meta(&meta) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("No se siguen enlaces o junctions: {}", sp.display()),
            ));
        }
        let dp = dst.join(entry.file_name());
        if meta.is_dir() {
            std::fs::create_dir(&dp)?;
            let (sub_f, sub_b) = copy_dir_no_reparse(&sp, &dp)?;
            files += sub_f;
            bytes += sub_b;
        } else if meta.is_file() {
            let n = copy_file_exact_sync(&sp, &dp)?;
            files += 1;
            bytes += n;
        } else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                format!("Tipo de entrada no soportado: {}", sp.display()),
            ));
        }
    }
    Ok((files, bytes))
}

fn tree_fingerprint_no_reparse(root: &Path) -> std::io::Result<(u64, u64)> {
    let mut files = 0u64;
    let mut bytes = 0u64;
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let sp = entry.path();
        let meta = std::fs::symlink_metadata(&sp)?;
        if is_reparse_meta(&meta) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("No se siguen enlaces o junctions: {}", sp.display()),
            ));
        }
        if meta.is_dir() {
            let (sub_f, sub_b) = tree_fingerprint_no_reparse(&sp)?;
            files += sub_f;
            bytes += sub_b;
        } else if meta.is_file() {
            files += 1;
            bytes += meta.len();
        }
    }
    Ok((files, bytes))
}

fn copy_file_exact_sync(src: &Path, dst: &Path) -> std::io::Result<u64> {
    use std::io::Write;
    let mut r = std::fs::File::open(src)?;
    let mut w = std::fs::OpenOptions::new().write(true).create_new(true).open(dst)?;
    let copied = std::io::copy(&mut r, &mut w)?;
    w.sync_all()?;
    Ok(copied)
}

fn unique_sibling_path(target: &Path, tag: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "item".to_string());
    let pid = std::process::id();
    loop {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let cand = parent.join(format!(".{name}.{tag}.{pid}.{n}.rfundo"));
        if std::fs::symlink_metadata(&cand).is_err() {
            return cand;
        }
    }
}

enum SingleMove {
    Moved,
    Occupied,
}

fn move_single_cross_volume(from: &Path, to: &Path, from_meta: &std::fs::Metadata) -> std::io::Result<SingleMove> {
    if is_reparse_meta(from_meta) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!("No se mueven enlaces o junctions: {}", from.display()),
        ));
    }
    if from_meta.is_file() {
        let tmp = unique_sibling_path(to, "file");
        let copied = copy_file_exact_sync(from, &tmp).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })?;
        if copied != from_meta.len() {
            let _ = std::fs::remove_file(&tmp);
            return Err(std::io::Error::other(format!(
                "Tamaño verificado distinto al copiar {}: esperado {}, copiado {}",
                from.display(),
                from_meta.len(),
                copied
            )));
        }
        #[cfg(windows)]
        let commit = rf_win::fileops::rename_no_replace(&tmp, to);
        #[cfg(not(windows))]
        let commit = if std::fs::symlink_metadata(to).is_ok() {
            Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "destination exists"))
        } else {
            std::fs::rename(&tmp, to)
        };
        if let Err(e) = commit {
            let _ = std::fs::remove_file(&tmp);
            if is_already_exists(&e) {
                return Ok(SingleMove::Occupied);
            }
            return Err(e);
        }
        std::fs::remove_file(from)?;
        return Ok(SingleMove::Moved);
    }
    if from_meta.is_dir() {
        let expected = tree_fingerprint_no_reparse(from)?;
        let tmp_dir = unique_sibling_path(to, "dir");
        std::fs::create_dir(&tmp_dir)?;
        let copied = copy_dir_no_reparse(from, &tmp_dir).inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&tmp_dir);
        })?;
        if copied != expected {
            let _ = std::fs::remove_dir_all(&tmp_dir);
            return Err(std::io::Error::other(format!(
                "Verificación de carpeta incompleta para {}",
                from.display()
            )));
        }
        #[cfg(windows)]
        let commit = rf_win::fileops::rename_no_replace(&tmp_dir, to);
        #[cfg(not(windows))]
        let commit = if std::fs::symlink_metadata(to).is_ok() {
            Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "destination exists"))
        } else {
            std::fs::rename(&tmp_dir, to)
        };
        if let Err(e) = commit {
            let _ = std::fs::remove_dir_all(&tmp_dir);
            if is_already_exists(&e) {
                return Ok(SingleMove::Occupied);
            }
            return Err(e);
        }
        std::fs::remove_dir_all(from)?;
        return Ok(SingleMove::Moved);
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        format!("Tipo de elemento no soportado: {}", from.display()),
    ))
}

/// Moves each `(from, to)` pair to its exact destination path without ever overwriting an existing item.
pub(crate) fn move_pairs_exact(pairs: &[(PathBuf, PathBuf)], force_cross_volume: bool) -> MovePairsOutcome {
    let mut out = MovePairsOutcome::default();
    for (from, to) in pairs {
        if from == to {
            continue;
        }
        if std::fs::symlink_metadata(to).is_ok() {
            out.skipped_occupied.push((from.clone(), to.clone()));
            continue;
        }
        let from_meta = match std::fs::symlink_metadata(from) {
            Ok(m) => m,
            Err(e) => {
                out.errors.push(format!("{}: {e}", from.display()));
                continue;
            }
        };
        if let Some(parent) = to.parent()
            && !parent.as_os_str().is_empty()
            && !parent.exists()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            out.errors.push(format!("{}: {e}", parent.display()));
            continue;
        }
        if !force_cross_volume {
            #[cfg(windows)]
            let res = rf_win::fileops::rename_no_replace(from, to);
            #[cfg(not(windows))]
            let res = if std::fs::symlink_metadata(to).is_ok() {
                Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "destination exists"))
            } else {
                std::fs::rename(from, to)
            };
            match res {
                Ok(()) => {
                    out.moved.push((from.clone(), to.clone()));
                    continue;
                }
                Err(e) if is_already_exists(&e) => {
                    out.skipped_occupied.push((from.clone(), to.clone()));
                    continue;
                }
                Err(e) if is_cross_volume(&e) => {
                    // Fall through to verified cross-volume copy + delete.
                }
                Err(e) => {
                    out.errors.push(format!("{} → {}: {e}", from.display(), to.display()));
                    continue;
                }
            }
        }
        match move_single_cross_volume(from, to, &from_meta) {
            Ok(SingleMove::Moved) => out.moved.push((from.clone(), to.clone())),
            Ok(SingleMove::Occupied) => out.skipped_occupied.push((from.clone(), to.clone())),
            Err(e) => out.errors.push(format!("{} → {}: {e}", from.display(), to.display())),
        }
    }
    out
}

/// Formats a Spanish warning dialog message when any exact move undo/redo pair is skipped or fails.
pub(crate) fn format_move_pairs_warning(outcome: &MovePairsOutcome, is_redo: bool) -> Option<String> {
    if outcome.skipped_occupied.is_empty() && outcome.errors.is_empty() {
        return None;
    }
    let verb = if is_redo { "rehacer" } else { "deshacer" };
    let mut lines = Vec::new();
    if !outcome.skipped_occupied.is_empty() {
        lines.push(format!(
            "No se sobrescribió ningún archivo. {} elemento(s) ya tenían el nombre ocupado al {verb} el movimiento:",
            outcome.skipped_occupied.len()
        ));
        for (from, to) in outcome.skipped_occupied.iter().take(10) {
            let from_name = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let to_name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            lines.push(format!("• «{to_name}» ya está ocupado (se conservó «{from_name}» sin cambios)."));
        }
        if outcome.skipped_occupied.len() > 10 {
            lines.push(format!("… y {} elemento(s) más.", outcome.skipped_occupied.len() - 10));
        }
    }
    if !outcome.errors.is_empty() {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push("Errores:".to_string());
        for err in outcome.errors.iter().take(5) {
            lines.push(format!("• {err}"));
        }
    }
    Some(lines.join("\n"))
}

fn dispatch_exact_move_pairs(pairs: Vec<(PathBuf, PathBuf)>, is_redo: bool, cx: &mut App) {
    let froms: Vec<PathBuf> = pairs.iter().map(|(from, _)| from.clone()).collect();
    let mut touch_dirs: Vec<PathBuf> = Vec::new();
    for (from, to) in &pairs {
        if let Some(p) = from.parent() {
            touch_dirs.push(p.to_path_buf());
        }
        if let Some(p) = to.parent() {
            touch_dirs.push(p.to_path_buf());
        }
    }
    let title = if is_redo {
        format!("{} ({})", t!("Yineleniyor: taşıma →"), pairs.len())
    } else {
        format!("{} ({})", t!("Geri alınıyor: taşıma →"), pairs.len())
    };
    let warning_slot = std::sync::Arc::new(std::sync::Mutex::new(None::<String>));
    let warning_out = warning_slot.clone();
    let moved_slot = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(PathBuf, PathBuf)>::new()));
    let moved_out = moved_slot.clone();

    cx.defer(move |cx| {
        crate::workspace::release_paths(&froms, cx);
        crate::status_center::start_with(
            cx,
            title,
            move |_| {
                let outcome = move_pairs_exact(&pairs, false);
                let warning = format_move_pairs_warning(&outcome, is_redo);
                *moved_out.lock().unwrap_or_else(|e| e.into_inner()) = outcome.moved;
                if let Some(msg) = warning {
                    *warning_out.lock().unwrap_or_else(|e| e.into_inner()) = Some(msg.clone());
                    anyhow::bail!("{msg}");
                }
                Ok(true)
            },
            Some(Box::new(move |_, cx| {
                let moved = std::mem::take(&mut *moved_slot.lock().unwrap_or_else(|e| e.into_inner()));
                if !moved.is_empty() {
                    if is_redo {
                        // Forward move succeeded: push original (src, dst) pairs back onto STACK for Undo.
                        STACK.lock().push(UndoOp::Transferred { kind: Transfer::Move, pairs: moved });
                    } else {
                        // Undo succeeded: moved holds (dst, src), flip back to (src, dst) for Redo.
                        let redo_pairs: Vec<(PathBuf, PathBuf)> = moved.into_iter().map(|(dst, src)| (src, dst)).collect();
                        REDO.lock().push(UndoOp::Transferred { kind: Transfer::Move, pairs: redo_pairs });
                    }
                }
                let touched = rf_core::touched::Touched::within(
                    &touch_dirs,
                    rf_core::touched::Mapped::default(),
                    rf_win::drives::is_network_path,
                );
                crate::workspace::reread_touched(&touched, cx);
                if let Some(msg) = warning_slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    let heading = if is_redo { "Rehacer movimiento" } else { "Deshacer movimiento" };
                    if let Some(win) = cx.active_window().or_else(|| cx.windows().first().copied()) {
                        let _ = win.update(cx, |_, window, cx| {
                            crate::prompt::notice(heading, msg, window, cx);
                        });
                    }
                }
            })),
        );
    });
}

/// Records a new user operation (a new operation drops whatever could be redone).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordMode {
    None,
    New,
    FromRedo,
}

fn should_push_before_redo(op: &UndoOp) -> bool {
    !matches!(
        op,
        UndoOp::Transferred { kind: Transfer::Move | Transfer::Copy, .. } | UndoOp::Recycled { .. }
    )
}

pub fn push_from_redo(op: UndoOp) {
    let mut s = STACK.lock();
    s.push(op);
    if s.len() > MAX {
        s.remove(0);
    }
}

pub fn record(mode: RecordMode, op: UndoOp) {
    match mode {
        RecordMode::None => {}
        RecordMode::New => push(op),
        RecordMode::FromRedo => push_from_redo(op),
    }
}

pub fn push(op: UndoOp) {
    REDO.lock().clear();
    let mut s = STACK.lock();
    s.push(op);
    if s.len() > MAX {
        s.remove(0);
    }
}

/// A short name for what an operation did, for a menu entry that says what it would undo ("Geri al: Silme").
fn label(op: &UndoOp) -> &'static str {
    match op {
        UndoOp::Renamed { .. } | UndoOp::BulkRenamed { .. } => t!("Yeniden adlandırma"),
        UndoOp::Created { .. } | UndoOp::CreatedAll { .. } => t!("Oluşturma"),
        UndoOp::Transferred { kind: Transfer::Copy, .. } => t!("Kopyalama"),
        UndoOp::Transferred { kind: Transfer::Move, .. } => t!("Taşıma"),
        UndoOp::Recycled { .. } => t!("Silme"),
        UndoOp::Flattened { .. } => t!("Klasörü düzleştirme"),
        UndoOp::Organized { .. } => t!("Düzenleme"),
    }
}

/// What Ctrl+Z would undo now and what Ctrl+Y would redo (`None`: nothing).
pub fn next_labels() -> (Option<&'static str>, Option<&'static str>) {
    (STACK.lock().last().map(label), REDO.lock().last().map(label))
}

/// Reverses the most recent operation (in the background, through the Status Center).
pub fn undo(cx: &mut App) {
    let Some(op) = STACK.lock().pop() else { return };
    undo_op(op, cx);
}

/// Whether the most recent operation is a copy, move or recycle that made `path` (a copy or
/// move's new item, or the item's place in the Recycle Bin). The cards that offer "Geri al" ask
/// this: the button undoes the top of the stack, so it must be their own operation's record.
pub fn last_made(path: &std::path::Path) -> bool {
    top_made(&STACK.lock(), path)
}

fn top_made(stack: &[UndoOp], path: &std::path::Path) -> bool {
    match stack.last() {
        Some(UndoOp::Transferred { pairs, .. } | UndoOp::Recycled { pairs }) => pairs.iter().any(|(_, made)| made == path),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    // (not `use super::*`: the toolkit's glob brings an attribute named `test` that shadows the real one)
    use super::{PathBuf, Transfer, UndoOp, top_made};

    #[test]
    fn the_undo_button_of_a_card_needs_its_own_record_on_top_of_the_stack() {
        let made = PathBuf::from(r"C:\rf-test-card\made.bin");
        let copy = UndoOp::Transferred { kind: Transfer::Copy, pairs: vec![(PathBuf::from(r"C:\rf-test-card\src.bin"), made.clone())] };
        let bin = UndoOp::Recycled { pairs: vec![(PathBuf::from(r"C:\rf-test-card\gone.bin"), PathBuf::from(r"C:\$Recycle.Bin\S-1\$R123.bin"))] };
        assert!(!top_made(&[], &made), "an empty stack");
        assert!(top_made(&[copy.clone()], &made));
        assert!(!top_made(&[copy.clone()], std::path::Path::new(r"C:\rf-test-card\src.bin")), "the source is not what the copy made");
        assert!(top_made(std::slice::from_ref(&bin), std::path::Path::new(r"C:\$Recycle.Bin\S-1\$R123.bin")));
        // a newer operation on top: the button would undo that one instead
        assert!(!top_made(&[copy.clone(), UndoOp::Created { path: PathBuf::from(r"C:\rf-test-card\other") }], &made));
        assert!(top_made(&[bin, copy], &made));
    }

    #[test]
    fn undo_move_keep_both_restores_original_name_and_redo_works() {
        let dir = std::env::temp_dir().join(format!("aerofiles-undo-1b-exact-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src_dir = dir.join("src");
        let dst_dir = dir.join("dst");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(&dst_dir).unwrap();
        std::fs::write(dst_dir.join("dup_move.txt"), b"DST-KEEP").unwrap();
        std::fs::write(dst_dir.join("dup_move (2).txt"), b"SRC-MOVE").unwrap();

        let original_pairs = vec![(src_dir.join("dup_move.txt"), dst_dir.join("dup_move (2).txt"))];
        let reversed: Vec<_> = original_pairs.iter().map(|(s, d)| (d.clone(), s.clone())).collect();
        let undo_out = super::move_pairs_exact(&reversed, false);
        assert!(undo_out.errors.is_empty(), "{undo_out:?}");
        assert!(undo_out.skipped_occupied.is_empty(), "{undo_out:?}");
        assert_eq!(undo_out.moved.len(), 1);
        assert!(src_dir.join("dup_move.txt").is_file());
        assert!(!src_dir.join("dup_move (2).txt").exists());
        assert_eq!(std::fs::read(src_dir.join("dup_move.txt")).unwrap(), b"SRC-MOVE");
        assert_eq!(std::fs::read(dst_dir.join("dup_move.txt")).unwrap(), b"DST-KEEP");

        // Redo restores the exact moved pair back to dup_move (2).txt.
        let redo_out = super::move_pairs_exact(&original_pairs, false);
        assert!(redo_out.errors.is_empty(), "{redo_out:?}");
        assert!(redo_out.skipped_occupied.is_empty(), "{redo_out:?}");
        assert!(!src_dir.join("dup_move.txt").exists());
        assert_eq!(std::fs::read(dst_dir.join("dup_move (2).txt")).unwrap(), b"SRC-MOVE");
        assert_eq!(std::fs::read(dst_dir.join("dup_move.txt")).unwrap(), b"DST-KEEP");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn undo_move_does_not_overwrite_when_original_name_is_occupied() {
        let dir = std::env::temp_dir().join(format!("aerofiles-undo-1b-occ-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src_dir = dir.join("src");
        let dst_dir = dir.join("dst");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(&dst_dir).unwrap();
        std::fs::write(src_dir.join("dup_move.txt"), b"NEW-OCCUPANT").unwrap();
        std::fs::write(dst_dir.join("dup_move (2).txt"), b"SRC-MOVE").unwrap();

        let reversed = vec![(dst_dir.join("dup_move (2).txt"), src_dir.join("dup_move.txt"))];
        let out = super::move_pairs_exact(&reversed, false);
        assert!(out.moved.is_empty());
        assert_eq!(out.skipped_occupied.len(), 1);
        assert!(out.errors.is_empty());
        let warn = super::format_move_pairs_warning(&out, false).expect("warning expected");
        assert!(warn.contains("dup_move.txt"), "warning: {warn}");
        assert!(warn.contains("No se sobrescribió"), "warning: {warn}");
        assert_eq!(std::fs::read(src_dir.join("dup_move.txt")).unwrap(), b"NEW-OCCUPANT");
        assert_eq!(std::fs::read(dst_dir.join("dup_move (2).txt")).unwrap(), b"SRC-MOVE");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn undo_move_restores_renamed_folder_and_redo_works() {
        let dir = std::env::temp_dir().join(format!("aerofiles-undo-1b-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src_dir = dir.join("src");
        let dst_dir = dir.join("dst");
        std::fs::create_dir_all(dst_dir.join("Docs (2)")).unwrap();
        std::fs::create_dir_all(dst_dir.join("Docs")).unwrap();
        std::fs::write(dst_dir.join("Docs").join("keep.txt"), b"DST-DIR").unwrap();
        std::fs::write(dst_dir.join("Docs (2)").join("moved.txt"), b"SRC-DIR").unwrap();
        std::fs::create_dir_all(&src_dir).unwrap();

        let original_pairs = vec![(src_dir.join("Docs"), dst_dir.join("Docs (2)"))];
        let reversed: Vec<_> = original_pairs.iter().map(|(s, d)| (d.clone(), s.clone())).collect();
        let undo_out = super::move_pairs_exact(&reversed, false);
        assert!(undo_out.errors.is_empty() && undo_out.skipped_occupied.is_empty());
        assert_eq!(std::fs::read(src_dir.join("Docs").join("moved.txt")).unwrap(), b"SRC-DIR");
        assert!(!src_dir.join("Docs (2)").exists());
        assert_eq!(std::fs::read(dst_dir.join("Docs").join("keep.txt")).unwrap(), b"DST-DIR");

        let redo_out = super::move_pairs_exact(&original_pairs, false);
        assert!(redo_out.errors.is_empty() && redo_out.skipped_occupied.is_empty());
        assert_eq!(std::fs::read(dst_dir.join("Docs (2)").join("moved.txt")).unwrap(), b"SRC-DIR");
        assert!(!src_dir.join("Docs").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn undo_move_multiple_files_mixed_renamed_and_occupied() {
        let dir = std::env::temp_dir().join(format!("aerofiles-undo-1b-multi-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src_dir = dir.join("src");
        let dst_dir = dir.join("dst");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(&dst_dir).unwrap();
        std::fs::write(dst_dir.join("a (2).txt"), b"A-SRC").unwrap();
        std::fs::write(dst_dir.join("b.txt"), b"B-SRC").unwrap();
        std::fs::write(dst_dir.join("c (2).txt"), b"C-SRC").unwrap();
        std::fs::write(src_dir.join("c.txt"), b"C-OCC").unwrap();

        let reversed = vec![
            (dst_dir.join("a (2).txt"), src_dir.join("a.txt")),
            (dst_dir.join("b.txt"), src_dir.join("b.txt")),
            (dst_dir.join("c (2).txt"), src_dir.join("c.txt")),
        ];
        let out = super::move_pairs_exact(&reversed, false);
        assert_eq!(out.moved.len(), 2);
        assert_eq!(out.skipped_occupied.len(), 1);
        assert!(out.errors.is_empty());
        assert_eq!(std::fs::read(src_dir.join("a.txt")).unwrap(), b"A-SRC");
        assert_eq!(std::fs::read(src_dir.join("b.txt")).unwrap(), b"B-SRC");
        assert_eq!(std::fs::read(src_dir.join("c.txt")).unwrap(), b"C-OCC");
        assert_eq!(std::fs::read(dst_dir.join("c (2).txt")).unwrap(), b"C-SRC");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn undo_move_simulated_cross_volume_files_and_folders_and_redo() {
        let dir = std::env::temp_dir().join(format!("aerofiles-undo-1b-xvol-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src_dir = dir.join("src");
        let dst_dir = dir.join("dst");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(dst_dir.join("Folder (2)").join("nested")).unwrap();
        std::fs::write(dst_dir.join("file (2).txt"), b"XVOL-FILE").unwrap();
        std::fs::write(dst_dir.join("Folder (2)").join("nested").join("deep.bin"), b"XVOL-DIR").unwrap();

        let original_pairs = vec![
            (src_dir.join("file.txt"), dst_dir.join("file (2).txt")),
            (src_dir.join("Folder"), dst_dir.join("Folder (2)")),
        ];
        let reversed: Vec<_> = original_pairs.iter().map(|(s, d)| (d.clone(), s.clone())).collect();
        let undo_out = super::move_pairs_exact(&reversed, true);
        assert!(undo_out.errors.is_empty(), "{undo_out:?}");
        assert!(undo_out.skipped_occupied.is_empty(), "{undo_out:?}");
        assert!(!dst_dir.join("file (2).txt").exists());
        assert!(!dst_dir.join("Folder (2)").exists());
        assert_eq!(std::fs::read(src_dir.join("file.txt")).unwrap(), b"XVOL-FILE");
        assert_eq!(std::fs::read(src_dir.join("Folder").join("nested").join("deep.bin")).unwrap(), b"XVOL-DIR");

        let redo_out = super::move_pairs_exact(&original_pairs, true);
        assert!(redo_out.errors.is_empty(), "{redo_out:?}");
        assert!(redo_out.skipped_occupied.is_empty(), "{redo_out:?}");
        assert!(!src_dir.join("file.txt").exists());
        assert!(!src_dir.join("Folder").exists());
        assert_eq!(std::fs::read(dst_dir.join("file (2).txt")).unwrap(), b"XVOL-FILE");
        assert_eq!(std::fs::read(dst_dir.join("Folder (2)").join("nested").join("deep.bin")).unwrap(), b"XVOL-DIR");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bug10_redo_recycle_and_copy_do_not_push_stale_paths_and_preserve_redo_stack() {
        let _guard = super::UNDO_TEST_LOCK.lock();
        super::clear_for_test();

        let orig = PathBuf::from(r"C:\tmp\doc.txt");
        let old_bin = PathBuf::from(r"C:\$Recycle.Bin\S-1-5-21\$ROLD.txt");
        let new_bin = PathBuf::from(r"C:\$Recycle.Bin\S-1-5-21\$RNEW.txt");
        let src = PathBuf::from(r"C:\src\a.txt");
        let old_dst = PathBuf::from(r"C:\dst\a.txt");
        let actual_dst = PathBuf::from(r"C:\dst\a (2).txt");

        let recycled_op = super::UndoOp::Recycled { pairs: vec![(orig.clone(), old_bin.clone())] };
        let copy_op = super::UndoOp::Transferred { kind: Transfer::Copy, pairs: vec![(src.clone(), old_dst.clone())] };
        let move_op = super::UndoOp::Transferred { kind: Transfer::Move, pairs: vec![(src.clone(), old_dst.clone())] };

        assert!(!super::should_push_before_redo(&recycled_op), "Recycled must not push stale $R paths before redo");
        assert!(!super::should_push_before_redo(&copy_op), "Copy must not push stale destination paths before redo");
        assert!(!super::should_push_before_redo(&move_op), "Move must not push stale pairs before redo");

        // Seed REDO with an earlier entry that MUST survive recording from redo.
        let earlier = super::UndoOp::Renamed {
            from: PathBuf::from(r"C:\tmp\before.txt"),
            to: PathBuf::from(r"C:\tmp\after.txt"),
        };
        super::REDO.lock().push(earlier);

        // Record fresh Recycle Bin path from redo: STACK gets new_bin, REDO keeps earlier.
        super::record(
            super::RecordMode::FromRedo,
            super::UndoOp::Recycled { pairs: vec![(orig.clone(), new_bin.clone())] },
        );
        assert_eq!(super::REDO.lock().len(), 1, "recording Recycled from redo must preserve REDO stack");
        assert!(
            matches!(super::STACK.lock().last(), Some(super::UndoOp::Recycled { pairs }) if pairs == &vec![(orig.clone(), new_bin.clone())]),
            "STACK must hold fresh Recycle Bin path"
        );

        // Record fresh Copy path from redo: STACK gets actual_dst, REDO keeps earlier.
        super::record(
            super::RecordMode::FromRedo,
            super::UndoOp::Transferred { kind: Transfer::Copy, pairs: vec![(src.clone(), actual_dst.clone())] },
        );
        assert_eq!(super::REDO.lock().len(), 1, "recording Copy from redo must preserve REDO stack");
        assert!(
            matches!(super::STACK.lock().last(), Some(super::UndoOp::Transferred { kind: Transfer::Copy, pairs }) if pairs == &vec![(src.clone(), actual_dst.clone())]),
            "STACK must hold actual copied destination path"
        );

        super::clear_for_test();
    }
}

/// Takes one folder organizer run off the undo stack (the "Geri al" button of its Status Center row
/// undoes it itself) and keeps it for Ctrl+Y. False when it is not on the stack: it ran by itself, or
/// 50 newer operations have pushed it off, or it was undone already.
pub fn forget_organized(token: u64) -> bool {
    // (one lock for the search and the removal: a push from another thread cannot slip in between)
    let op = {
        let mut s = STACK.lock();
        let at = s.iter().rposition(|op| matches!(op, UndoOp::Organized { rec } if rec.token == token));
        at.map(|i| s.remove(i))
    };
    match op {
        Some(op) => {
            REDO.lock().push(op);
            true
        }
        None => false,
    }
}

fn undo_op(op: UndoOp, cx: &mut App) {
    // Move undo pushes only actually-moved pairs onto REDO inside `dispatch_exact_move_pairs`.
    // Creating an item can't be replayed (its contents may have changed); everything else can.
    if !matches!(
        op,
        UndoOp::Created { .. } | UndoOp::CreatedAll { .. } | UndoOp::Transferred { kind: Transfer::Move, .. }
    ) {
        REDO.lock().push(op.clone());
    }
    match op {
        UndoOp::Renamed { from, to } => {
            let name = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            crate::status_center::start(cx, format!("{} {name}", t!("Geri alınıyor: yeniden adlandırma →")), move |_| {
                rf_win::fileops::rename(&to, &name)
            });
        }
        UndoOp::BulkRenamed { dir, pairs } => {
            let reversed: Vec<(String, String)> = pairs.into_iter().map(|(a, b)| (b, a)).collect();
            let count = reversed.len();
            crate::status_center::start(cx, format!("{} ({count})", t!("Geri alınıyor: yeniden adlandırma →")), move |_| {
                let errs = crate::bulk_rename::run_plan_no_undo(&dir, &reversed);
                anyhow::ensure!(errs.is_empty(), "{}", errs.join("\n"));
                Ok(true)
            });
        }
        UndoOp::Created { path } => crate::status_center::delete_ex(cx, vec![path], false, false),
        UndoOp::CreatedAll { paths } => crate::status_center::delete_ex(cx, paths, false, false),
        UndoOp::Transferred { kind: Transfer::Copy, pairs } => {
            crate::status_center::delete_ex(cx, pairs.into_iter().map(|(_, dst)| dst).collect(), false, false)
        }
        UndoOp::Transferred { kind: Transfer::Move, pairs } => {
            let reversed: Vec<(PathBuf, PathBuf)> = pairs.into_iter().map(|(src, dst)| (dst, src)).collect();
            dispatch_exact_move_pairs(reversed, false, cx);
        }
        UndoOp::Recycled { pairs } => {
            let n = pairs.len();
            crate::status_center::start(cx, format!("{} {}", t!("Geri dönüşüm kutusundan geri yükleniyor:"), crate::i18n::items(n)), move |t| {
                // each item moved back by us, one at a time and cancellable (issue 571: the shell's verb could wait for ever)
                let cancel = t.cancel.clone();
                let r = rf_win::recycle::restore_moved(&pairs, &|| cancel.load(std::sync::atomic::Ordering::Relaxed));
                // an item whose old place is taken goes to the shell's restore, which asks what to do
                if !r.taken.is_empty() {
                    let wanted: Vec<String> = r.taken.iter().map(|(_, bin)| bin.to_string_lossy().into_owned()).collect();
                    // (the items are found from the paths themselves; listing the whole bin asked the file system for every item, issue 2113)
                    let items = rf_win::recycle::items_by_keys(&wanted)?;
                    anyhow::ensure!(items.len() == wanted.len(), t!("öğeler geri dönüşüm kutusunda bulunamadı"));
                    rf_win::recycle::restore(&items)?;
                }
                anyhow::ensure!(r.done > 0 || !r.taken.is_empty() || r.gone == 0, t!("öğeler geri dönüşüm kutusunda bulunamadı"));
                Ok(true)
            });
        }
        UndoOp::Flattened { dir, rec } => {
            let name = rf_core::history::display_name(&dir);
            crate::status_center::start(cx, format!("{} {name}", t!("Geri alınıyor: düzleştirme →")), move |_| crate::ops::unflatten(&rec));
        }
        UndoOp::Organized { rec } => crate::organizer::undo_run(rec, None, cx),
    }
}

/// Repeats the last undone operation.
pub fn redo(cx: &mut App) {
    let Some(op) = REDO.lock().pop() else { return };
    // Move, Copy, and Recycle redo push only the freshly produced pairs back onto STACK once each
    // operation finishes, without wiping the rest of REDO or storing stale paths.
    if should_push_before_redo(&op) {
        STACK.lock().push(op.clone());
    }
    match op {
        UndoOp::Renamed { from, to } => {
            let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            crate::status_center::start(cx, format!("{} {name}", t!("Yineleniyor: yeniden adlandırma →")), move |_| {
                rf_win::fileops::rename(&from, &name)
            });
        }
        UndoOp::BulkRenamed { dir, pairs } => {
            let count = pairs.len();
            crate::status_center::start(cx, format!("{} ({count})", t!("Yineleniyor: yeniden adlandırma →")), move |_| {
                let errs = crate::bulk_rename::run_plan_no_undo(&dir, &pairs);
                anyhow::ensure!(errs.is_empty(), "{}", errs.join("\n"));
                Ok(true)
            });
        }
        UndoOp::Created { .. } | UndoOp::CreatedAll { .. } => {}
        UndoOp::Transferred { kind: Transfer::Move, pairs } => {
            dispatch_exact_move_pairs(pairs, true, cx);
        }
        UndoOp::Transferred { kind: Transfer::Copy, pairs } => {
            let mut groups: std::collections::BTreeMap<PathBuf, Vec<PathBuf>> = Default::default();
            for (src, dst) in pairs {
                if let Some(parent) = dst.parent() {
                    groups.entry(parent.to_path_buf()).or_default().push(src);
                }
            }
            if groups.len() <= 1 {
                for (dir, items) in groups {
                    crate::status_center::transfer_with_record(cx, Transfer::Copy, items, dir, RecordMode::FromRedo);
                }
            } else {
                let collector = std::sync::Arc::new((
                    Mutex::new(Vec::<(PathBuf, PathBuf)>::new()),
                    std::sync::atomic::AtomicUsize::new(groups.len()),
                ));
                for (dir, items) in groups {
                    crate::status_center::transfer_copy_redo_group(cx, items, dir, collector.clone());
                }
            }
        }
        UndoOp::Recycled { pairs } => {
            crate::status_center::delete_with_record(cx, pairs.into_iter().map(|(orig, _)| orig).collect(), false, RecordMode::FromRedo)
        }
        UndoOp::Flattened { dir, rec } => {
            let name = rf_core::history::display_name(&dir);
            crate::status_center::start(cx, format!("{} {name}", t!("Yineleniyor: düzleştirme →")), move |_| crate::ops::reflatten(&rec));
        }
        UndoOp::Organized { rec } => crate::organizer::redo_run(rec, cx),
    }
}
