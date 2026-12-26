//! Aero Drop: temporary staging basket for gathering files across folders.
//!
//! Users can add items from any folder via context menu or Command Palette, review them
//! anytime, and copy, move, or send the entire batch to AeroCloud in one click.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, div, px};

use crate::theme::{self, Palette};

#[derive(Debug, Clone, Default)]
pub struct DropTrayState {
    pub items: Vec<PathBuf>,
    pub open: bool,
}

static TRAY: OnceLock<Mutex<DropTrayState>> = OnceLock::new();

fn with_tray<R>(f: impl FnOnce(&mut DropTrayState) -> R) -> R {
    let cell = TRAY.get_or_init(|| Mutex::new(DropTrayState::default()));
    let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}

/// Add paths to Aero Drop (deduplicating existing entries). Returns the new total count.
pub fn add(paths: impl IntoIterator<Item = PathBuf>) -> usize {
    with_tray(|st| {
        for p in paths {
            if !st.items.contains(&p) {
                st.items.push(p);
            }
        }
        st.open = !st.items.is_empty();
        st.items.len()
    })
}

/// Remove a single path from Aero Drop.
pub fn remove(path: &Path) {
    with_tray(|st| {
        st.items.retain(|p| p != path);
        if st.items.is_empty() {
            st.open = false;
        }
    });
}

/// Clear all staged items.
pub fn clear() {
    with_tray(|st| {
        st.items.clear();
        st.open = false;
    });
}

/// Snapshot of staged items and whether the tray drawer is visible.
pub fn snapshot() -> (bool, Vec<PathBuf>) {
    with_tray(|st| (st.open, st.items.clone()))
}

/// Toggle visibility of the Aero Drop tray.
pub fn toggle_open() -> bool {
    with_tray(|st| {
        st.open = !st.open;
        st.open
    })
}

/// Sum file sizes (top-level files only, fast & safe) for summary display.
pub fn total_bytes(items: &[PathBuf]) -> u64 {
    items
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// Build a concise Spanish summary for notifications / status bar.
pub fn summary(items: &[PathBuf]) -> String {
    let count = items.len();
    if count == 0 {
        return "Aero Drop vacío".to_string();
    }
    let bytes = total_bytes(items);
    let label = if count == 1 { "elemento" } else { "elementos" };
    if bytes > 0 {
        format!("Aero Drop: {count} {label} ({})", rf_core::format::size(bytes))
    } else {
        format!("Aero Drop: {count} {label}")
    }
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

fn copy_file_no_overwrite(src: &Path, dst: &Path) -> std::io::Result<u64> {
    let mut reader = std::fs::File::open(src)?;
    let mut writer = std::fs::OpenOptions::new().write(true).create_new(true).open(dst)?;
    let copied = std::io::copy(&mut reader, &mut writer)?;
    writer.sync_all()?;
    Ok(copied)
}

fn tree_fingerprint(path: &Path) -> std::io::Result<(u64, u64)> {
    let meta = std::fs::symlink_metadata(path)?;
    if is_reparse_meta(&meta) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "refusing symlink/reparse point"));
    }
    if meta.is_file() {
        return Ok((1, meta.len()));
    }
    if !meta.is_dir() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "unsupported entry type"));
    }
    let (mut files, mut bytes) = (0u64, 0u64);
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        let em = std::fs::symlink_metadata(entry.path())?;
        if is_reparse_meta(&em) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "refusing symlink/reparse point inside folder"));
        }
        let (f, b) = tree_fingerprint(&entry.path())?;
        files += f;
        bytes += b;
    }
    Ok((files, bytes))
}

fn remove_tree_no_links(path: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if is_reparse_meta(&meta) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "refusing symlink/reparse point"));
    }
    if meta.is_file() {
        return std::fs::remove_file(path);
    }
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        remove_tree_no_links(&entry.path())?;
    }
    std::fs::remove_dir(path)
}

/// Copy all staged items into `dest_dir` without ever overwriting existing targets,
/// following symlinks/junctions, or copying a folder into itself.
pub fn copy_all_to(items: &[PathBuf], dest_dir: &Path) -> (usize, usize) {
    let (mut ok, mut err) = (0usize, 0usize);
    for src in items {
        let Some(name) = src.file_name() else {
            err += 1;
            continue;
        };
        let Ok(meta) = std::fs::symlink_metadata(src) else {
            err += 1;
            continue;
        };
        if is_reparse_meta(&meta) {
            err += 1;
            continue;
        }
        #[cfg(windows)]
        if rf_win::fileops::refuse_into_own_folder(std::slice::from_ref(src), dest_dir).is_err() {
            err += 1;
            continue;
        }
        let target = dest_dir.join(name);
        if src == &target || std::fs::symlink_metadata(&target).is_ok() {
            err += 1;
            continue;
        }
        let res = if meta.is_file() {
            copy_file_no_overwrite(src, &target).map(|_| ())
        } else if meta.is_dir() {
            copy_dir_recursive(src, &target)
        } else {
            Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "unsupported entry type"))
        };
        match res {
            Ok(()) => ok += 1,
            Err(_) => err += 1,
        }
    }
    (ok, err)
}

/// Move all staged items into `dest_dir` without ever overwriting existing targets,
/// following symlinks/junctions, or deleting a source before verifying its copy.
pub fn move_all_to(items: &[PathBuf], dest_dir: &Path) -> (usize, usize) {
    let (mut ok, mut err) = (0usize, 0usize);
    for src in items {
        let Some(name) = src.file_name() else {
            err += 1;
            continue;
        };
        let Ok(meta) = std::fs::symlink_metadata(src) else {
            err += 1;
            continue;
        };
        if is_reparse_meta(&meta) {
            err += 1;
            continue;
        }
        #[cfg(windows)]
        if rf_win::fileops::refuse_into_own_folder(std::slice::from_ref(src), dest_dir).is_err() {
            err += 1;
            continue;
        }
        let target = dest_dir.join(name);
        if src == &target || std::fs::symlink_metadata(&target).is_ok() {
            err += 1;
            continue;
        }
        #[cfg(windows)]
        let rename_res = rf_win::fileops::rename_no_replace(src, &target);
        #[cfg(not(windows))]
        let rename_res = std::fs::rename(src, &target);
        let res = rename_res.or_else(|e| {
            // Do not fall back to copy+delete when target already exists or permission denied.
            if std::fs::symlink_metadata(&target).is_ok() || e.kind() == std::io::ErrorKind::AlreadyExists {
                return Err(e);
            }
            let src_fp = tree_fingerprint(src)?;
            if meta.is_file() {
                copy_file_no_overwrite(src, &target)?;
            } else if meta.is_dir() {
                copy_dir_recursive(src, &target)?;
            } else {
                return Err(e);
            }
            let dst_fp = tree_fingerprint(&target)?;
            if src_fp != dst_fp {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "copy verification mismatch; source preserved",
                ));
            }
            remove_tree_no_links(src)
        });
        match res {
            Ok(()) => ok += 1,
            Err(_) => err += 1,
        }
    }
    (ok, err)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(dst).is_ok() {
        return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "destination already exists"));
    }
    let src_meta = std::fs::symlink_metadata(src)?;
    if is_reparse_meta(&src_meta) || !src_meta.is_dir() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "refusing non-directory or reparse point"));
    }
    std::fs::create_dir(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ep = entry.path();
        let meta = std::fs::symlink_metadata(&ep)?;
        if is_reparse_meta(&meta) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "refusing symlink/reparse point"));
        }
        let target = dst.join(entry.file_name());
        if meta.is_dir() {
            copy_dir_recursive(&ep, &target)?;
        } else if meta.is_file() {
            copy_file_no_overwrite(&ep, &target)?;
        }
    }
    Ok(())
}

/// Create a `.zip` archive in `dest_dir` containing all staged items (via Windows built-in `tar.exe -a`).
pub fn zip_all_to(items: &[PathBuf], dest_dir: &Path) -> Result<PathBuf, String> {
    if items.is_empty() {
        return Err("Aero Drop está vacío.".to_string());
    }
    let mut target = dest_dir.join("AeroDrop.zip");
    if target.exists() {
        for n in 2..=999 {
            let cand = dest_dir.join(format!("AeroDrop-{n}.zip"));
            if !cand.exists() {
                target = cand;
                break;
            }
        }
    }
    let mut cmd = std::process::Command::new("tar.exe");
    cmd.arg("-a").arg("-c").arg("-f").arg(&target);
    for p in items {
        if let (Some(parent), Some(name)) = (p.parent(), p.file_name()) {
            cmd.arg("-C").arg(parent).arg(name);
        }
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err.trim().to_string());
    }
    Ok(target)
}

/// Validates that Aero Drop items can be copied/moved into `dest` before starting a transfer or showing a progress notice.
pub fn validate_transfer_target(items: &[PathBuf], dest: &Path) -> Result<(), String> {
    if items.is_empty() {
        return Err("La bandeja está vacía.".to_string());
    }
    if !dest.is_dir() {
        return Err("Abre una carpeta local válida.".to_string());
    }
    #[cfg(windows)]
    rf_win::fileops::refuse_into_own_folder(items, dest).map_err(|e| e.to_string())?;
    Ok(())
}

/// Floating bottom-right Aero Drop 2.0 pill + expandable item drawer.
pub fn overlay(p: &Palette, dest: Option<PathBuf>, _cx: &mut App) -> Option<AnyElement> {
    let (open, items) = snapshot();
    if items.is_empty() {
        return None;
    }
    let count = items.len();
    let bytes = total_bytes(&items);
    let size_part = if bytes > 0 { format!(" · {}", rf_core::format::size(bytes)) } else { String::new() };
    let chevron = if open { "▾" } else { "▸" };
    let label = if count == 1 {
        format!("Aero Drop · 1{size_part} {chevron}")
    } else {
        format!("Aero Drop · {count}{size_part} {chevron}")
    };

    let copy_dest = dest.clone();
    let move_dest = dest.clone();
    let zip_dest = dest;
    let copy_items = items.clone();
    let move_items = items.clone();
    let zip_items = items.clone();
    let cloud_items = items.clone();
    let first_remote = crate::gdrive::cached_first_remote();

    let action_btn = |id: &'static str, text: &'static str, accent: bool| {
        div()
            .id(id)
            .cursor_pointer()
            .px_2()
            .py_1()
            .rounded(px(7.0))
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .bg(if accent { p.accent } else { p.tile_bg })
            .text_color(if accent { p.accent_text } else { p.text })
            .border_1()
            .border_color(if accent { p.accent } else { p.border })
            .hover(|s| s.opacity(0.9))
            .child(text)
    };

    let drawer = open.then(|| {
        let mut list = v_flex()
            .w_full()
            .max_w(px(360.0))
            .gap_1()
            .p_2()
            .rounded(theme::RADIUS)
            .bg(p.card_bg)
            .border_1()
            .border_color(p.border)
            .shadow_lg();
        for (i, path) in items.iter().take(8).enumerate() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            let rm_path = path.clone();
            list = list.child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded(px(6.0))
                    .bg(p.tile_bg)
                    .child(
                        Icon::new(if path.is_dir() { L::Folder } else { L::File })
                            .size(px(13.0))
                            .text_color(p.text_secondary)
                            .flex_shrink_0(),
                    )
                    .child(div().flex_1().min_w_0().truncate().text_xs().text_color(p.text).child(name))
                    .child(
                        div()
                            .id(SharedString::from(format!("aero-drop-rm-{i}")))
                            .cursor_pointer()
                            .px_1()
                            .text_xs()
                            .text_color(p.text_tertiary)
                            .hover(|s| s.text_color(p.danger))
                            .on_click(move |_, _, cx| {
                                remove(&rm_path);
                                cx.refresh_windows();
                            })
                            .child("✕"),
                    ),
            );
        }
        if count > 8 {
            list = list.child(
                div()
                    .px_2()
                    .text_xs()
                    .text_color(p.text_tertiary)
                    .child(format!("+{} elementos más…", count - 8)),
            );
        }
        list
    });

    Some(
        div()
            .absolute()
            .bottom(px(36.0))
            .right(px(16.0))
            .child(
                v_flex()
                    .items_end()
                    .gap_1p5()
                    .when_some(drawer, |d, el| d.child(el))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .px_3()
                            .py_2()
                            .rounded(theme::RADIUS)
                            .bg(p.card_bg)
                            .border_1()
                            .border_color(p.accent)
                            .shadow_lg()
                            .child(
                                h_flex()
                                    .id("aero-drop-pill-toggle")
                                    .cursor_pointer()
                                    .items_center()
                                    .gap_1p5()
                                    .pr_1()
                                    .on_click(|_, _, cx| {
                                        toggle_open();
                                        cx.refresh_windows();
                                    })
                                    .child(Icon::new(L::Package).size(px(15.0)).text_color(p.accent).flex_shrink_0())
                                    .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(label)),
                            )
                            .when_some(copy_dest, |d, target| {
                                d.child(action_btn("aero-drop-pill-copy", "Copiar", true).on_click(move |_, window, cx| {
                                    let list = copy_items.clone();
                                    let dst = target.clone();
                                    if let Err(msg) = validate_transfer_target(&list, &dst) {
                                        crate::prompt::notice("Aero Drop", msg, window, cx);
                                        return;
                                    }
                                    #[cfg(windows)]
                                    crate::status_center::transfer_then(cx, rf_win::fileops::Transfer::Copy, list, dst, |_, cx| {
                                        clear();
                                        cx.refresh_windows();
                                    });
                                    #[cfg(not(windows))]
                                    {
                                        let _ = (list, dst);
                                    }
                                }))
                            })
                            .when_some(move_dest, |d, target| {
                                d.child(action_btn("aero-drop-pill-move", "Mover", false).on_click(move |_, window, cx| {
                                    let list = move_items.clone();
                                    let dst = target.clone();
                                    if let Err(msg) = validate_transfer_target(&list, &dst) {
                                        crate::prompt::notice("Aero Drop", msg, window, cx);
                                        return;
                                    }
                                    #[cfg(windows)]
                                    crate::status_center::transfer_then(cx, rf_win::fileops::Transfer::Move, list, dst, |_, cx| {
                                        clear();
                                        cx.refresh_windows();
                                    });
                                    #[cfg(not(windows))]
                                    {
                                        let _ = (list, dst);
                                    }
                                }))
                            })
                            .when_some(zip_dest, |d, target| {
                                d.child(action_btn("aero-drop-pill-zip", "ZIP", false).on_click(move |_, _, cx| {
                                    let list = zip_items.clone();
                                    let dst = target.clone();
                                    std::thread::spawn(move || match zip_all_to(&list, &dst) {
                                        Ok(p) => log::info!("aero drop zip created: {}", p.display()),
                                        Err(e) => log::warn!("aero drop zip failed: {e}"),
                                    });
                                    clear();
                                    cx.refresh_windows();
                                }))
                            })
                            .when_some(first_remote, |d, remote| {
                                d.child(action_btn("aero-drop-pill-cloud", "Nube", false).on_click(move |_, window, cx| {
                                    let list = cloud_items.clone();
                                    let r = remote.clone();
                                    for src in list {
                                        crate::gdrive::copy_to_remote_in_window(src, r.clone(), window, cx);
                                    }
                                    clear();
                                    cx.refresh_windows();
                                }))
                            })
                            .child(
                                div()
                                    .id("aero-drop-pill-clear")
                                    .cursor_pointer()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(6.0))
                                    .text_xs()
                                    .text_color(p.text_secondary)
                                    .hover(|s| s.bg(p.hover).text_color(p.text))
                                    .on_click(|_, _, cx| {
                                        clear();
                                        cx.refresh_windows();
                                    })
                                    .child("✕"),
                            ),
                    ),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{add, clear, copy_all_to, move_all_to, remove, snapshot};

    #[test]
    fn tray_deduplicates_and_copies_files() {
        clear();
        let dir = std::env::temp_dir().join(format!("aerofiles-drop-test-{}", std::process::id()));
        let src_dir = dir.join("src");
        let dst_dir = dir.join("dst");
        let _ = std::fs::create_dir_all(&src_dir);
        let _ = std::fs::create_dir_all(&dst_dir);
        let f1 = src_dir.join("uno.txt");
        let f2 = src_dir.join("dos.txt");
        std::fs::write(&f1, b"hola").unwrap();
        std::fs::write(&f2, b"mundo").unwrap();

        assert_eq!(add([f1.clone(), f1.clone(), f2.clone()]), 2);
        let (open, items) = snapshot();
        assert!(open);
        assert_eq!(items.len(), 2);

        let (ok, err) = copy_all_to(&items, &dst_dir);
        assert_eq!((ok, err), (2, 0));
        assert!(dst_dir.join("uno.txt").is_file());
        assert!(dst_dir.join("dos.txt").is_file());

        remove(&f1);
        assert_eq!(snapshot().1, vec![f2.clone()]);

        let dst2 = dir.join("dst2");
        let _ = std::fs::create_dir_all(&dst2);
        let (mok, merr) = move_all_to(&[f2], &dst2);
        assert_eq!((mok, merr), (1, 0));
        assert!(dst2.join("dos.txt").is_file());

        clear();
        assert_eq!(snapshot(), (false, Vec::<PathBuf>::new()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!("aerofiles-drop-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn c3_copy_all_to_must_not_overwrite_existing_file() {
        let tmp = TempDir::new("c3-copy");
        let src = tmp.0.join("src");
        let dst = tmp.0.join("dst");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        let src_file = src.join("doc.txt");
        let dst_file = dst.join("doc.txt");
        std::fs::write(&src_file, b"nuevo").unwrap();
        std::fs::write(&dst_file, b"importante").unwrap();

        let _ = copy_all_to(&[src_file], &dst);
        assert_eq!(
            std::fs::read(&dst_file).unwrap(),
            b"importante",
            "copy_all_to no debe sobrescribir un archivo existente sin confirmar"
        );
    }

    #[test]
    fn c3_move_all_to_must_not_overwrite_existing_file() {
        let tmp = TempDir::new("c3-move");
        let src = tmp.0.join("src");
        let dst = tmp.0.join("dst");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        let src_file = src.join("doc.txt");
        let dst_file = dst.join("doc.txt");
        std::fs::write(&src_file, b"nuevo").unwrap();
        std::fs::write(&dst_file, b"importante").unwrap();

        let _ = move_all_to(&[src_file.clone()], &dst);
        assert_eq!(
            std::fs::read(&dst_file).unwrap(),
            b"importante",
            "move_all_to no debe sobrescribir un archivo existente sin confirmar"
        );
        assert!(src_file.exists(), "move_all_to debe preservar el archivo origen ante colision");
    }

    #[test]
    fn c3_copy_all_to_refuses_folder_into_itself() {
        let tmp = TempDir::new("c3-self");
        let src = tmp.0.join("folder");
        let sub = src.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(src.join("a.txt"), b"hello").unwrap();

        let (ok, err) = copy_all_to(std::slice::from_ref(&src), &sub);
        assert_eq!((ok, err), (0, 1));
        assert!(!sub.join("folder").exists());
    }

    #[test]
    fn validate_transfer_target_rejects_folder_into_itself() {
        let tmp = TempDir::new("1c-validate");
        let src = tmp.0.join("folder");
        let sub = src.join("sub");
        let other = tmp.0.join("other");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(&other).unwrap();

        assert!(super::validate_transfer_target(std::slice::from_ref(&src), &src).is_err());
        assert!(super::validate_transfer_target(std::slice::from_ref(&src), &sub).is_err());
        assert!(super::validate_transfer_target(&[], &other).is_err());
        assert!(super::validate_transfer_target(std::slice::from_ref(&src), &other).is_ok());
    }
}
