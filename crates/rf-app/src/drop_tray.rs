//! Aero Drop: temporary staging basket for gathering files across folders.
//!
//! Users can add items from any folder via context menu or Command Palette, review them
//! anytime, and copy, move, or send the entire batch to AeroCloud in one click.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div, px};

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

/// Copy all staged items into `dest_dir` (non-recursive files + skip conflicts safely).
pub fn copy_all_to(items: &[PathBuf], dest_dir: &Path) -> (usize, usize) {
    let (mut ok, mut err) = (0usize, 0usize);
    for src in items {
        let Some(name) = src.file_name() else {
            err += 1;
            continue;
        };
        let target = dest_dir.join(name);
        if src == &target {
            continue;
        }
        let res = if src.is_file() {
            std::fs::copy(src, &target).map(|_| ())
        } else {
            copy_dir_recursive(src, &target)
        };
        match res {
            Ok(()) => ok += 1,
            Err(_) => err += 1,
        }
    }
    (ok, err)
}

/// Move all staged items into `dest_dir`.
pub fn move_all_to(items: &[PathBuf], dest_dir: &Path) -> (usize, usize) {
    let (mut ok, mut err) = (0usize, 0usize);
    for src in items {
        let Some(name) = src.file_name() else {
            err += 1;
            continue;
        };
        let target = dest_dir.join(name);
        if src == &target {
            continue;
        }
        let res = std::fs::rename(src, &target).or_else(|_| {
            let copy = if src.is_file() {
                std::fs::copy(src, &target).map(|_| ())
            } else {
                copy_dir_recursive(src, &target)
            };
            copy.and_then(|_| {
                if src.is_file() {
                    std::fs::remove_file(src)
                } else {
                    std::fs::remove_dir_all(src)
                }
            })
        });
        match res {
            Ok(()) => ok += 1,
            Err(_) => err += 1,
        }
    }
    (ok, err)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Floating bottom-right Aero Drop pill shown whenever at least one item is staged.
pub fn overlay(p: &Palette, dest: Option<PathBuf>, _cx: &mut App) -> Option<AnyElement> {
    let (_, items) = snapshot();
    if items.is_empty() {
        return None;
    }
    let count = items.len();
    let label = if count == 1 { "Aero Drop · 1 elemento".to_string() } else { format!("Aero Drop · {count} elementos") };
    let copy_dest = dest.clone();
    let move_dest = dest;
    let copy_items = items.clone();
    let move_items = items;

    let action_btn = |id: &'static str, text: &'static str, accent: bool| {
        div()
            .id(id)
            .cursor_pointer()
            .px_2p5()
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

    Some(
        div()
            .absolute()
            .bottom(px(36.0))
            .right(px(16.0))
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded(theme::RADIUS)
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(p.accent)
                    .shadow_lg()
                    .child(Icon::new(L::Package).size(px(15.0)).text_color(p.accent).flex_shrink_0())
                    .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(label))
                    .when_some(copy_dest, |d, target| {
                        d.child(action_btn("aero-drop-pill-copy", "Copiar aquí", true).on_click(move |_, _, cx| {
                            let list = copy_items.clone();
                            let dst = target.clone();
                            std::thread::spawn(move || {
                                let (ok, err) = copy_all_to(&list, &dst);
                                log::info!("aero drop pill copy: ok={ok}, err={err}");
                            });
                            clear();
                            cx.refresh_windows();
                        }))
                    })
                    .when_some(move_dest, |d, target| {
                        d.child(action_btn("aero-drop-pill-move", "Mover aquí", false).on_click(move |_, _, cx| {
                            let list = move_items.clone();
                            let dst = target.clone();
                            std::thread::spawn(move || {
                                let (ok, err) = move_all_to(&list, &dst);
                                log::info!("aero drop pill move: ok={ok}, err={err}");
                            });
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
}
