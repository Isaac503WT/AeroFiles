//! Google Drive integration via `rclone` (no Google Drive for desktop or Google Cloud project required).
//!
//! Provides:
//! - Crisp official-style multi-color Google Drive triangle SVG icon for the sidebar and menus.
//! - Detection of `rclone.exe` (PATH and WinGet install locations) and configured `type: "drive"` remotes.
//! - Non-blocking launchers for:
//!   - Installing `rclone` via `winget` (`Rclone.Rclone`)
//!   - Browser OAuth login wizard (`rclone config create gdrive drive`)
//!   - Mounting a configured remote onto a free drive letter (`G:`..`Z:`) via `rclone mount`
//!   - Opening Google Drive in the default web browser
//!
//! All process spawns run off the UI thread so the interface never stalls.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use gpui_kit::assets::IconName as L;
use gpui_kit::*;

use crate::fluent_menu::{self, Item, Menu, MenuIcon};

/// Google Drive web URL.
pub const WEB_URL: &str = "https://drive.google.com/drive/my-drive";

/// Clean multi-color Google Drive triangle logo (official palette: green, blue, yellow, red corner).
const GDRIVE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 87.3 78">
  <path d="M6.6 66.85l3.85 6.65c.8 1.4 1.95 2.5 3.3 3.3l13.75-23.8H0c0 1.55.4 3.1 1.2 4.5z" fill="#0066DA"/>
  <path d="M43.65 25L29.9 1.2c-1.35.8-2.5 1.9-3.3 3.3L1.2 48.5C.4 49.9 0 51.45 0 53h27.5z" fill="#00AC47"/>
  <path d="M73.55 76.8c1.35-.8 2.5-1.9 3.3-3.3l1.6-2.75 7.65-13.25c.8-1.4 1.2-2.95 1.2-4.5H59.8l5.85 11.5z" fill="#EA4335"/>
  <path d="M43.65 25L57.4 1.2C56.05.4 54.5 0 52.9 0H34.4c-1.6 0-3.15.45-4.5 1.2z" fill="#00832D"/>
  <path d="M59.8 53H27.5L13.75 76.8c1.35.8 2.9 1.2 4.5 1.2h50.8c1.6 0 3.15-.45 4.5-1.2z" fill="#2684FC"/>
  <path d="M73.4 26.5l-12.7-22c-.8-1.4-1.95-2.5-3.3-3.3L43.65 25 59.8 53h27.45c0-1.55-.4-3.1-1.2-4.5z" fill="#FFBA00"/>
</svg>"##;

/// Cached rendered Google Drive icon for sidebar rows (32 px for sharp HiDPI display).
pub fn logo_image(height_px: u32) -> Option<Arc<RenderImage>> {
    if height_px == 32 {
        static ICON_32: OnceLock<Option<Arc<RenderImage>>> = OnceLock::new();
        ICON_32.get_or_init(|| crate::brand::render_svg_image(GDRIVE_SVG, 32)).clone()
    } else {
        crate::brand::render_svg_image(GDRIVE_SVG, height_px)
    }
}

/// True when a sidebar cloud row represents Google Drive.
pub fn is_gdrive_entry(title: &str, path: &Path) -> bool {
    let t = title.to_ascii_lowercase();
    t.contains("google drive")
        || path.to_string_lossy().to_ascii_lowercase().contains("google drive")
}

/// Locate `rclone.exe` in PATH or standard WinGet/user install folders.
pub fn rclone_exe() -> Option<PathBuf> {
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let cand = dir.join("rclone.exe");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        let link = local.join(r"Microsoft\WinGet\Links\rclone.exe");
        if link.is_file() {
            return Some(link);
        }
        let pkgs = local.join(r"Microsoft\WinGet\Packages");
        if let Ok(rd) = std::fs::read_dir(pkgs) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                if name.starts_with("rclone.rclone_") {
                    if let Ok(inner) = std::fs::read_dir(e.path()) {
                        for sub in inner.flatten() {
                            let exe = sub.path().join("rclone.exe");
                            if exe.is_file() {
                                return Some(exe);
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// Parse `rclone config dump` JSON and return all remote names whose type is `"drive"`.
pub fn find_drive_remotes(config_json: &str) -> Vec<String> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(config_json) else {
        return Vec::new();
    };
    let Some(obj) = val.as_object() else {
        return Vec::new();
    };
    let mut out: Vec<String> = obj
        .iter()
        .filter_map(|(name, cfg)| {
            let ty = cfg.get("type")?.as_str()?;
            ty.eq_ignore_ascii_case("drive").then(|| name.clone())
        })
        .collect();
    out.sort();
    out
}

/// Query configured Google Drive remotes from `rclone` (blocking; call off the UI thread).
pub fn list_drive_remotes() -> Vec<String> {
    let Some(exe) = rclone_exe() else { return Vec::new() };
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["config", "dump"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let Ok(out) = cmd.output() else { return Vec::new() };
    if !out.status.success() {
        return Vec::new();
    }
    find_drive_remotes(&String::from_utf8_lossy(&out.stdout))
}

/// Pick the first free drive letter preferring `G:` (Google Drive's standard letter), then `H:`..`Z:`.
pub fn pick_free_drive_letter(used: &[char]) -> Option<char> {
    let used_upper: Vec<char> = used.iter().map(|c| c.to_ascii_uppercase()).collect();
    ('G'..='Z').find(|l| !used_upper.contains(l))
}

/// Open Google Drive in the user's default browser.
pub fn open_web() {
    std::thread::spawn(|| {
        let _ = rf_win::shell::open(Path::new(WEB_URL));
    });
}

/// Spawn a visible PowerShell window running `script` so the user can follow interactive progress / OAuth.
#[cfg(windows)]
fn run_in_powershell(script: &str) {
    let script = script.to_string();
    std::thread::spawn(move || {
        let _ = std::process::Command::new("powershell.exe")
            .args(["-NoExit", "-ExecutionPolicy", "Bypass", "-Command", &script])
            .spawn();
    });
}

#[cfg(not(windows))]
fn run_in_powershell(_script: &str) {}

/// Launch `winget` installation of `rclone` (and optionally WinFsp hint) in a visible console.
pub fn install_rclone() {
    let script = "Write-Host 'Instalando rclone para AeroFiles Google Drive...' -ForegroundColor Cyan; \
winget install --id Rclone.Rclone -e --accept-source-agreements --accept-package-agreements; \
Write-Host ''; \
Write-Host 'Para montar Google Drive como unidad (ej. G:), tambien se necesita WinFsp:' -ForegroundColor Yellow; \
Write-Host '  winget install --id WinFsp.WinFsp -e' -ForegroundColor Gray; \
Write-Host 'Listo. Puedes cerrar esta ventana y usar Conectar Google Drive desde AeroFiles.' -ForegroundColor Green";
    run_in_powershell(script);
}

/// Start the `rclone` OAuth browser login wizard to create a `gdrive` remote without Google Cloud Console.
pub fn connect_wizard() {
    let Some(exe) = rclone_exe() else {
        install_rclone();
        return;
    };
    let exe_str = exe.display().to_string().replace('\'', "''");
    let script = format!(
        "Write-Host 'Conectando tu cuenta de Google Drive con rclone...' -ForegroundColor Cyan; \
Write-Host 'Se abrira tu navegador para autorizar el acceso.' -ForegroundColor Gray; \
& '{exe_str}' config create gdrive drive; \
Write-Host ''; \
Write-Host 'Si ya autorizaste en el navegador, puedes cerrar esta ventana y volver a AeroFiles.' -ForegroundColor Green"
    );
    run_in_powershell(&script);
}

/// Mount `remote` on a free drive letter (prefers `G:`) in the background using `rclone mount`.
pub fn mount_remote(remote: String) {
    let Some(exe) = rclone_exe() else { return };
    std::thread::spawn(move || {
        let used: Vec<char> = ('A'..='Z').filter(|&l| rf_win::drives::letter_present(l)).collect();
        let Some(letter) = pick_free_drive_letter(&used) else {
            log::warn!("gdrive: no free drive letter available");
            return;
        };
        let mut cmd = std::process::Command::new(exe);
        cmd.args([
            "mount",
            &format!("{remote}:"),
            &format!("{letter}:"),
            "--vfs-cache-mode",
            "writes",
            "--volname",
            "Google Drive",
            "--no-console",
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        if let Err(e) = cmd.spawn() {
            log::warn!("gdrive mount failed: {e:#}");
        }
    });
}

/// Show the Google Drive setup / quick actions menu (used on click when unmounted, or right-click).
pub fn show_menu(pos: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    let task = cx.background_executor().spawn(async move {
        let has_rclone = rclone_exe().is_some();
        let remotes = if has_rclone { list_drive_remotes() } else { Vec::new() };
        (has_rclone, remotes)
    });
    cx.spawn(async move |cx| {
        let (has_rclone, remotes) = task.await;
        let _ = cx.update_window(handle, |_, window, cx| {
            let mut items = Vec::new();
            items.push(Item::action(
                "Abrir Google Drive en la web",
                MenuIcon::Lucide(L::Globe),
                |_, _| open_web(),
            ));
            items.push(Item::Separator);
            if !has_rclone {
                items.push(Item::action(
                    "Instalar rclone (winget)…",
                    MenuIcon::Lucide(L::Download),
                    |_, _| install_rclone(),
                ));
            } else {
                for r in &remotes {
                    let remote = r.clone();
                    items.push(Item::action(
                        format!("Montar \"{remote}\" como unidad…"),
                        MenuIcon::Lucide(L::HardDrive),
                        move |_, _| mount_remote(remote.clone()),
                    ));
                }
                if !remotes.is_empty() {
                    items.push(Item::Separator);
                }
                items.push(Item::action(
                    "Conectar cuenta con rclone (navegador)…",
                    MenuIcon::Lucide(L::Link),
                    |_, _| connect_wizard(),
                ));
            }
            fluent_menu::show(Menu { quick: Vec::new(), items }, pos, window, cx);
        });
    })
    .detach();
}

/// Stop running `rclone mount` processes so the mounted Google Drive letter disconnects cleanly.
pub fn unmount_rclone() {
    #[cfg(windows)]
    std::thread::spawn(|| {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("taskkill.exe")
            .args(["/IM", "rclone.exe", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    });
}

/// Build extra context-menu items for an already-mounted Google Drive entry in `sidebar_menu`.
pub fn context_items() -> Vec<Item> {
    let mut items = vec![
        Item::action(
            "Abrir Google Drive en la web",
            MenuIcon::Lucide(L::Globe),
            |_, _| open_web(),
        ),
        Item::action(
            "Desmontar Google Drive (rclone)",
            MenuIcon::Lucide(L::Unplug),
            |_, _| unmount_rclone(),
        ),
        Item::action(
            "Conectar cuenta con rclone…",
            MenuIcon::Lucide(L::Link),
            |_, _| connect_wizard(),
        ),
    ];
    if rclone_exe().is_none() {
        items.push(Item::action(
            "Instalar rclone (winget)…",
            MenuIcon::Lucide(L::Download),
            |_, _| install_rclone(),
        ));
    }
    items
}

#[cfg(test)]
mod tests {
    use super::{find_drive_remotes, is_gdrive_entry, logo_image, pick_free_drive_letter};
    use std::path::Path;

    #[test]
    fn finds_only_google_drive_remotes_from_rclone_json() {
        let json = r#"{
            "gdrive": { "type": "drive", "scope": "drive" },
            "work_drive": { "type": "DRIVE" },
            "my_dropbox": { "type": "dropbox" },
            "local_nas": { "type": "sftp" }
        }"#;
        assert_eq!(find_drive_remotes(json), vec!["gdrive".to_string(), "work_drive".to_string()]);
        assert!(find_drive_remotes("not json").is_empty());
        assert!(find_drive_remotes("{}").is_empty());
    }

    #[test]
    fn prefers_g_drive_letter_then_next_free() {
        assert_eq!(pick_free_drive_letter(&['C', 'D']), Some('G'));
        assert_eq!(pick_free_drive_letter(&['C', 'D', 'G']), Some('H'));
        assert_eq!(pick_free_drive_letter(&['C', 'g', 'h']), Some('I'));
        let all: Vec<char> = ('A'..='Z').collect();
        assert_eq!(pick_free_drive_letter(&all), None);
    }

    #[test]
    fn identifies_google_drive_entries_and_renders_svg() {
        assert!(is_gdrive_entry("Google Drive", Path::new(r"G:\")));
        assert!(is_gdrive_entry("Mi nube", Path::new(r"C:\Users\u\Google Drive")));
        assert!(!is_gdrive_entry("OneDrive", Path::new(r"C:\Users\u\OneDrive")));
        let img = logo_image(32).expect("Google Drive SVG should render");
        assert_eq!(img.size(0).height.0, 32);
    }
}
