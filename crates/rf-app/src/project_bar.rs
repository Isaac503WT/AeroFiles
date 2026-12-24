//! Smart project bar rendered at the top of `FolderView` when browsing a code repository.
//!
//! Detects Rust (`Cargo.toml`), Node (`package.json`), Python (`pyproject.toml` / `requirements.txt`),
//! Go (`go.mod`), or plain Git repositories, and displays quick 1-click actions: Editor, Terminal,
//! Sync Git, and GitHub.

use std::path::Path;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{self, Palette};

/// Detected project ecosystem inside a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectKind {
    Rust,
    Node,
    Python,
    Go,
    Git,
}

impl ProjectKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::Node => "Node",
            Self::Python => "Python",
            Self::Go => "Go",
            Self::Git => "Git",
        }
    }
}

/// Detect the primary project kind from file names present in a folder (pure).
pub fn detect_from_names<'a>(names: impl IntoIterator<Item = &'a str>, has_git: bool) -> Option<ProjectKind> {
    let mut is_node = false;
    let mut is_py = false;
    let mut is_go = false;
    for n in names {
        if n.eq_ignore_ascii_case("Cargo.toml") {
            return Some(ProjectKind::Rust);
        }
        if n.eq_ignore_ascii_case("package.json") {
            is_node = true;
        } else if n.eq_ignore_ascii_case("pyproject.toml") || n.eq_ignore_ascii_case("requirements.txt") {
            is_py = true;
        } else if n.eq_ignore_ascii_case("go.mod") {
            is_go = true;
        }
    }
    if is_node {
        Some(ProjectKind::Node)
    } else if is_py {
        Some(ProjectKind::Python)
    } else if is_go {
        Some(ProjectKind::Go)
    } else if has_git {
        Some(ProjectKind::Git)
    } else {
        None
    }
}

/// Convert a Git remote URL (HTTPS or SSH) pointing to GitHub into a clean browser URL.
pub fn remote_to_github_url(remote: &str) -> Option<String> {
    let r = remote.trim();
    if let Some(rest) = r.strip_prefix("git@github.com:") {
        let slug = rest.trim_end_matches(".git").trim_matches('/');
        if !slug.is_empty() {
            return Some(format!("https://github.com/{slug}"));
        }
    }
    if r.starts_with("https://github.com/") || r.starts_with("http://github.com/") {
        let clean = r.trim_end_matches(".git").trim_end_matches('/');
        return Some(clean.to_string());
    }
    None
}

/// Read `.git/config` under `repo_root` and extract `origin`'s GitHub browser URL if present.
pub fn github_url_for_repo(repo_root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(repo_root.join(".git").join("config")).ok()?;
    let mut in_origin = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_origin = trimmed.eq_ignore_ascii_case("[remote \"origin\"]");
            continue;
        }
        if in_origin {
            if let Some(url) = trimmed.strip_prefix("url").and_then(|s| s.trim_start().strip_prefix('=')) {
                return remote_to_github_url(url);
            }
        }
    }
    None
}

fn bar_btn(id: &'static str, p: &Palette, icon: L, label: &'static str, on_click: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    h_flex()
        .id(id)
        .px(px(8.))
        .py(px(3.))
        .gap(px(5.))
        .items_center()
        .rounded(theme::RADIUS_SM)
        .bg(p.tile_bg)
        .border_1()
        .border_color(p.divider)
        .text_xs()
        .text_color(p.text)
        .cursor_pointer()
        .hover(|s| s.bg(p.tile_hover).border_color(p.accent.opacity(0.45)))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            on_click(window, cx);
        })
        .child(Icon::new(icon).size(px(12.)).text_color(p.accent))
        .child(label)
        .into_any_element()
}

/// Render the smart project bar for a directory if it is a recognized project/repository.
pub fn render(
    p: &Palette,
    dir: &Path,
    kind: ProjectKind,
    branch: Option<&str>,
    changes: usize,
    git_root: Option<&Path>,
) -> AnyElement {
    let dir_ide = dir.to_path_buf();
    let dir_term = dir.to_path_buf();
    let gh_url = git_root.and_then(github_url_for_repo);

    h_flex()
        .w_full()
        .flex_shrink_0()
        .px_3()
        .py(px(6.))
        .gap_2()
        .items_center()
        .justify_between()
        .bg(p.card_bg.opacity(0.85))
        .border_b_1()
        .border_color(p.divider)
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .min_w_0()
                .child(
                    div()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded_full()
                        .bg(p.accent.opacity(0.16))
                        .border_1()
                        .border_color(p.accent.opacity(0.40))
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.accent)
                        .child(kind.label()),
                )
                .when_some(branch, |d, br| {
                    d.child(
                        h_flex()
                            .gap(px(4.))
                            .items_center()
                            .text_xs()
                            .text_color(p.text)
                            .child(Icon::new(L::GitBranch).size(px(12.)).text_color(p.text_secondary))
                            .child(br.to_string()),
                    )
                })
                .when(changes > 0, |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(p.text_secondary)
                            .child(format!("· {changes} cambio{}", if changes == 1 { "" } else { "s" })),
                    )
                }),
        )
        .child(
            h_flex()
                .gap_1p5()
                .items_center()
                .flex_shrink_0()
                .child(bar_btn("pb-editor", p, L::Code, "Editor", move |_, cx| {
                    let ide = cx.global::<crate::settings::Settings>().ide_path.clone();
                    crate::workspace::open_in_ide(dir_ide.clone(), ide);
                }))
                .child(bar_btn("pb-term", p, L::SquareTerminal, "Terminal", move |window, cx| {
                    let _ = &dir_term;
                    window.dispatch_action(Box::new(crate::actions::ToggleTerminal), cx);
                }))
                .when(git_root.is_some(), |d| {
                    d.child(bar_btn("pb-sync", p, L::RefreshCw, "Sync", |window, cx| {
                        window.dispatch_action(Box::new(crate::actions::GitSync), cx);
                    }))
                })
                .when_some(gh_url, |d, url| {
                    d.child(bar_btn("pb-gh", p, L::Globe, "GitHub", move |_, _| {
                        let u = url.clone();
                        std::thread::spawn(move || {
                            let _ = rf_win::shell::open(Path::new(&u));
                        });
                    }))
                }),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{ProjectKind, detect_from_names, remote_to_github_url};

    #[test]
    fn detects_project_ecosystems() {
        assert_eq!(detect_from_names(["Cargo.toml", "src"], false), Some(ProjectKind::Rust));
        assert_eq!(detect_from_names(["package.json", "README.md"], false), Some(ProjectKind::Node));
        assert_eq!(detect_from_names(["pyproject.toml"], false), Some(ProjectKind::Python));
        assert_eq!(detect_from_names(["go.mod"], false), Some(ProjectKind::Go));
        assert_eq!(detect_from_names(["notes.txt"], true), Some(ProjectKind::Git));
        assert_eq!(detect_from_names(["notes.txt"], false), None);
    }

    #[test]
    fn converts_github_remotes_to_browser_urls() {
        assert_eq!(
            remote_to_github_url("git@github.com:Isaac503WT/AeroFiles.git").as_deref(),
            Some("https://github.com/Isaac503WT/AeroFiles")
        );
        assert_eq!(
            remote_to_github_url("https://github.com/Isaac503WT/AeroFiles.git").as_deref(),
            Some("https://github.com/Isaac503WT/AeroFiles")
        );
        assert_eq!(remote_to_github_url("https://gitlab.com/user/repo.git"), None);
    }
}
