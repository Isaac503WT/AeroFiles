//! AeroCloud: multi-cloud integration via `rclone` + `WinFsp` (Google Drive, Dropbox, MEGA, OneDrive, Nextcloud/WebDAV, SFTP).
//!
//! Provides:
//! - Crisp official-style multi-color Google Drive triangle SVG icon for the sidebar, Cloud page, and menus.
//! - Detection of `rclone.exe` (PATH and WinGet install locations), `WinFsp`, and all configured `rclone` remotes.
//! - Detection of currently mounted `FUSE-rclone` / `FUSE-*` Windows drive letters.
//! - Per-remote silent Windows Startup auto-mount shortcuts (`AeroFiles-GoogleDrive.lnk` / `AeroFiles-Cloud-<name>.lnk`).
//! - Non-blocking launchers for installing `rclone` / `WinFsp` via `winget`, browser OAuth wizards, mounting/unmounting, and web access.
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

/// Real storage quota reported by `rclone about <remote>: --json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CloudQuota {
    pub total: u64,
    pub used: u64,
    pub free: u64,
}

impl CloudQuota {
    /// Fraction of quota used in `[0.0, 1.0]`.
    pub fn used_fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.used as f64 / self.total as f64).clamp(0.0, 1.0) as f32
        }
    }
}

/// Parse `rclone about <remote>: --json` output into a [`CloudQuota`].
pub fn parse_about_json(json: &str) -> Option<CloudQuota> {
    let val: serde_json::Value = serde_json::from_str(json).ok()?;
    let total = val.get("total")?.as_u64()?;
    if total == 0 {
        return None;
    }
    let free = val.get("free").and_then(|v| v.as_u64());
    let used = val.get("used").and_then(|v| v.as_u64());
    let (used, free) = match (used, free) {
        (Some(u), Some(f)) => (u, f),
        (Some(u), None) => (u, total.saturating_sub(u)),
        (None, Some(f)) => (total.saturating_sub(f), f),
        (None, None) => return None,
    };
    Some(CloudQuota { total, used, free })
}

/// Query real storage quota for `remote` (blocking; call off the UI thread).
pub fn fetch_remote_quota(remote: &str) -> Option<CloudQuota> {
    let exe = rclone_exe()?;
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["about", &format!("{remote}:"), "--json"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    parse_about_json(&String::from_utf8_lossy(&out.stdout))
}

static GDRIVE_QUOTA_CACHE: OnceLock<std::sync::Mutex<Option<CloudQuota>>> = OnceLock::new();
static GDRIVE_QUOTA_LOADING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Return the last cached Google Drive quota, if fetched.
pub fn cached_gdrive_quota() -> Option<CloudQuota> {
    *GDRIVE_QUOTA_CACHE
        .get_or_init(|| std::sync::Mutex::new(None))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// Refresh cached Google Drive quota once in the background and redraw windows when ready.
pub fn ensure_gdrive_quota_async(cx: &mut App) {
    use std::sync::atomic::Ordering::SeqCst;
    if cached_gdrive_quota().is_some() || GDRIVE_QUOTA_LOADING.swap(true, SeqCst) {
        return;
    }
    let task = cx.background_executor().spawn(async move {
        let remotes = list_drive_remotes();
        let target = remotes.first().cloned().unwrap_or_else(|| "gdrive".to_string());
        fetch_remote_quota(&target)
    });
    cx.spawn(async move |cx| {
        let q = task.await;
        if let Some(quota) = q {
            *GDRIVE_QUOTA_CACHE
                .get_or_init(|| std::sync::Mutex::new(None))
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(quota);
            let _ = cx.update(|cx| cx.refresh_windows());
        }
        GDRIVE_QUOTA_LOADING.store(false, SeqCst);
    })
    .detach();
}

/// A configured `rclone` remote entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudRemote {
    pub name: String,
    pub kind: String,
}

impl CloudRemote {
    /// Human-readable provider label.
    pub fn provider_label(&self) -> &'static str {
        match self.kind.to_ascii_lowercase().as_str() {
            "drive" => "Google Drive",
            "dropbox" => "Dropbox",
            "mega" => "MEGA",
            "onedrive" => "OneDrive",
            "webdav" => "Nextcloud / WebDAV",
            "s3" => "Amazon S3",
            "sftp" => "SFTP",
            "box" => "Box",
            _ => "Nube (rclone)",
        }
    }

    /// Friendly volume label used when mounting as a Windows drive letter.
    pub fn default_volname(&self) -> String {
        match self.kind.to_ascii_lowercase().as_str() {
            "drive" => {
                if self.name.eq_ignore_ascii_case("gdrive") {
                    "Google Drive".to_string()
                } else {
                    format!("Google Drive ({})", self.name)
                }
            }
            "dropbox" | "mega" | "onedrive" | "box" => {
                if self.name.eq_ignore_ascii_case(&self.kind) {
                    self.provider_label().to_string()
                } else {
                    format!("{} ({})", self.provider_label(), self.name)
                }
            }
            "webdav" => {
                if self.name.eq_ignore_ascii_case("nextcloud") || self.name.eq_ignore_ascii_case("webdav") {
                    "Nextcloud".to_string()
                } else {
                    self.name.clone()
                }
            }
            _ => self.name.clone(),
        }
    }

    /// Lucide icon for non-Google Drive cloud providers.
    pub fn icon(&self) -> L {
        match self.kind.to_ascii_lowercase().as_str() {
            "sftp" => L::Server,
            "s3" => L::Database,
            "webdav" => L::Globe,
            _ => L::Cloud,
        }
    }

    /// True if this remote represents Google Drive.
    pub fn is_google_drive(&self) -> bool {
        self.kind.eq_ignore_ascii_case("drive")
    }
}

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

/// Check whether `WinFsp` (required by `rclone mount` on Windows) is installed.
pub fn winfsp_installed() -> bool {
    #[cfg(windows)]
    {
        for p in [
            r"C:\Program Files (x86)\WinFsp\bin\winfsp-x64.dll",
            r"C:\Program Files\WinFsp\bin\winfsp-x64.dll",
            r"C:\Program Files (x86)\WinFsp\bin\winfsp-x86.dll",
        ] {
            if Path::new(p).is_file() {
                return true;
            }
        }
        false
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Parse `rclone config dump` JSON and return all configured remotes sorted by name.
pub fn parse_all_remotes(config_json: &str) -> Vec<CloudRemote> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(config_json) else {
        return Vec::new();
    };
    let Some(obj) = val.as_object() else {
        return Vec::new();
    };
    let mut out: Vec<CloudRemote> = obj
        .iter()
        .filter_map(|(name, cfg)| {
            let kind = cfg.get("type")?.as_str()?.trim().to_ascii_lowercase();
            if kind.is_empty() {
                return None;
            }
            Some(CloudRemote { name: name.clone(), kind })
        })
        .collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// Parse `rclone config dump` JSON and return all remote names whose type is `"drive"`.
pub fn find_drive_remotes(config_json: &str) -> Vec<String> {
    parse_all_remotes(config_json)
        .into_iter()
        .filter(|r| r.is_google_drive())
        .map(|r| r.name)
        .collect()
}

/// Query all configured `rclone` remotes (blocking; call off the UI thread).
pub fn list_all_remotes() -> Vec<CloudRemote> {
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
    parse_all_remotes(&String::from_utf8_lossy(&out.stdout))
}

/// Query configured Google Drive remotes from `rclone` (blocking; call off the UI thread).
pub fn list_drive_remotes() -> Vec<String> {
    list_all_remotes()
        .into_iter()
        .filter(|r| r.is_google_drive())
        .map(|r| r.name)
        .collect()
}

/// Return currently mounted `rclone` / FUSE virtual drives as `(letter, volume_label)`.
pub fn mounted_rclone_drives() -> Vec<(char, String)> {
    #[cfg(windows)]
    {
        rf_win::drives::list_drives()
            .into_iter()
            .filter(|d| {
                let fs = d.fs.to_ascii_uppercase();
                fs.starts_with("FUSE-RCLONE") || fs.starts_with("FUSE-")
            })
            .map(|d| (d.letter, d.label))
            .collect()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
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

/// Sanitize a remote name into a safe filename token for Startup `.lnk` files.
fn safe_remote_token(remote: &str) -> String {
    let s: String = remote
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    if s.is_empty() { "remote".to_string() } else { s }
}

/// Path to the Windows Startup shortcut for auto-mounting `remote`.
pub fn startup_shortcut_path(remote: &str) -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    let dir = PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\Startup");
    if remote.eq_ignore_ascii_case("gdrive") {
        let legacy = dir.join("AeroFiles-GoogleDrive.lnk");
        if legacy.exists() {
            return Some(legacy);
        }
        return Some(legacy);
    }
    Some(dir.join(format!("AeroFiles-Cloud-{}.lnk", safe_remote_token(remote))))
}

/// True if Windows Startup auto-mount is enabled for `remote`.
pub fn is_autostart_enabled(remote: &str) -> bool {
    startup_shortcut_path(remote).is_some_and(|p| p.is_file())
}

/// Build `rclone copy` arguments for uploading a local file or folder to AeroCloud (never overwrites existing remote files).
pub fn upload_args(source: &Path, remote: &str) -> Vec<String> {
    let dest = if source.is_dir() {
        let name = source.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
        format!("{remote}:AeroFiles-Uploads/{name}")
    } else {
        format!("{remote}:AeroFiles-Uploads")
    };
    vec![
        "copy".to_string(),
        source.to_string_lossy().into_owned(),
        dest,
        "--ignore-existing".to_string(),
    ]
}

/// Build `rclone` arguments for uploading `source` under a new conflict-free name inside `<remote>:AeroFiles-Uploads`.
pub fn upload_renamed_args(source: &Path, remote: &str, new_name: &str) -> Vec<String> {
    let subcmd = if source.is_dir() { "copy" } else { "copyto" };
    vec![
        subcmd.to_string(),
        source.to_string_lossy().into_owned(),
        format!("{remote}:AeroFiles-Uploads/{new_name}"),
        "--ignore-existing".to_string(),
    ]
}

/// Pick a conflict-free destination name comparing case-insensitively against `existing` (stripping trailing `/`).
pub fn pick_unique_remote_dest_name(original: &str, existing: &[String], is_dir: bool) -> String {
    let exists = |candidate: &str| {
        existing
            .iter()
            .any(|e| e.trim_end_matches('/').eq_ignore_ascii_case(candidate))
    };
    if !exists(original) {
        return original.to_string();
    }
    let (stem, ext) = if !is_dir {
        match original.rfind('.') {
            Some(idx) if idx > 0 => (&original[..idx], &original[idx..]),
            _ => (original, ""),
        }
    } else {
        (original, "")
    };
    for n in 2..=9999u32 {
        let candidate = format!("{stem} ({n}){ext}");
        if !exists(&candidate) {
            return candidate;
        }
    }
    format!("{stem} (copy){ext}")
}

/// Pre-flight upload plan computed after listing `<remote>:AeroFiles-Uploads`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadPlan {
    Direct {
        item_name: String,
        args: Vec<String>,
    },
    Conflict {
        item_name: String,
        suggested_name: String,
        rename_args: Vec<String>,
    },
    Abort {
        reason: String,
    },
}

/// Decide whether to upload directly, prompt on conflict, or fail closed on listing errors.
pub fn plan_remote_upload(source: &Path, remote: &str, remote_listing: Result<&[String], &str>) -> UploadPlan {
    let existing = match remote_listing {
        Ok(list) => list,
        Err(err) => {
            return UploadPlan::Abort {
                reason: format!("No se pudo comprobar «{remote}:AeroFiles-Uploads» ({err}). No se subió ningún archivo."),
            };
        }
    };
    let Some(item_name) = source.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|s| !s.is_empty()) else {
        return UploadPlan::Abort {
            reason: format!("No se pudo determinar el nombre de «{}». No se subió ningún archivo.", source.display()),
        };
    };
    let has_conflict = existing
        .iter()
        .any(|e| e.trim_end_matches('/').eq_ignore_ascii_case(&item_name));
    if has_conflict {
        let suggested_name = pick_unique_remote_dest_name(&item_name, existing, source.is_dir());
        let rename_args = upload_renamed_args(source, remote, &suggested_name);
        UploadPlan::Conflict {
            item_name,
            suggested_name,
            rename_args,
        }
    } else {
        UploadPlan::Direct {
            item_name,
            args: upload_args(source, remote),
        }
    }
}

/// List top-level names inside `<remote>:AeroFiles-Uploads`.
/// Fails closed on network, auth, permission, or unknown errors; only treats clean folder-not-found as empty.
pub fn list_remote_uploads(exe: &Path, remote: &str) -> Result<Vec<String>, String> {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["lsf", &format!("{remote}:AeroFiles-Uploads")]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().map_err(|e| format!("no se pudo ejecutar rclone: {e}"))?;
    if out.status.success() {
        let names = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        return Ok(names);
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let lower = stderr.to_ascii_lowercase();
    if lower.contains("directory not found") || lower.contains("object not found") {
        return Ok(Vec::new());
    }
    if stderr.is_empty() {
        Err(format!("rclone lsf devolvió el código {}", out.status.code().unwrap_or(-1)))
    } else {
        Err(stderr)
    }
}

fn run_rclone_upload(exe: &Path, args: &[String]) -> Result<(), String> {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match cmd.output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(if err.is_empty() {
                format!("rclone falló con código {}", out.status.code().unwrap_or(-1))
            } else {
                err
            })
        }
        Err(e) => Err(format!("No se pudo ejecutar rclone: {e}")),
    }
}

/// Check `<remote>:AeroFiles-Uploads` off the UI thread, prompt Skip/Rename on conflict,
/// abort cleanly if the destination check fails, and surface upload errors on screen.
pub fn copy_to_remote_in_window(source: PathBuf, remote: String, window: &mut Window, cx: &mut App) {
    let Some(exe) = rclone_exe() else {
        install_rclone();
        crate::prompt::notice(
            "AeroCloud",
            "rclone no está instalado. Iniciando la instalación en segundo plano…".to_string(),
            window,
            cx,
        );
        return;
    };
    let handle = window.window_handle();
    let check_exe = exe.clone();
    let check_remote = remote.clone();
    let check_task = cx.background_executor().spawn(async move {
        list_remote_uploads(&check_exe, &check_remote)
    });
    cx.spawn(async move |cx| {
        let listing = check_task.await;
        let plan = plan_remote_upload(&source, &remote, listing.as_deref().map_err(String::as_str));
        let _ = handle.update(cx, |_, window, cx| match plan {
            UploadPlan::Abort { reason } => {
                crate::prompt::notice("AeroCloud — Subida cancelada", reason, window, cx);
            }
            UploadPlan::Conflict { item_name, suggested_name, rename_args } => {
                let run_exe = exe.clone();
                let run_remote = remote.clone();
                let run_handle = handle;
                let msg = format!(
                    "«{item_name}» ya existe en «{remote}:AeroFiles-Uploads».\n\nElige omitir la subida o subirlo con otro nombre."
                );
                let rename_label = format!("Subir como «{suggested_name}»");
                let saved_name = suggested_name.clone();
                crate::prompt::show(
                    "Conflicto en AeroCloud",
                    Some(msg),
                    None,
                    vec![
                        crate::prompt::Button::new(rename_label, crate::prompt::Kind::Primary, move |_, _, cx| {
                            let e = run_exe.clone();
                            let a = rename_args.clone();
                            let r = run_remote.clone();
                            let n = saved_name.clone();
                            let h = run_handle;
                            let upload = cx.background_executor().spawn(async move { run_rclone_upload(&e, &a) });
                            cx.spawn(async move |cx| match upload.await {
                                Ok(()) => log::info!("aerocloud: uploaded {n} to {r}:AeroFiles-Uploads"),
                                Err(err) => {
                                    let _ = h.update(cx, |_, window, cx| {
                                        crate::prompt::notice("Error al subir a AeroCloud", err, window, cx);
                                    });
                                }
                            })
                            .detach();
                            Ok(())
                        }),
                        crate::prompt::Button::new("Omitir", crate::prompt::Kind::Normal, |_, _, _| Ok(())),
                    ],
                    window,
                    cx,
                );
            }
            UploadPlan::Direct { item_name, args } => {
                let run_exe = exe.clone();
                let run_remote = remote.clone();
                let run_handle = handle;
                let upload = cx.background_executor().spawn(async move { run_rclone_upload(&run_exe, &args) });
                cx.spawn(async move |cx| match upload.await {
                    Ok(()) => log::info!("aerocloud: uploaded {item_name} to {run_remote}:AeroFiles-Uploads"),
                    Err(err) => {
                        let _ = run_handle.update(cx, |_, window, cx| {
                            crate::prompt::notice("Error al subir a AeroCloud", err, window, cx);
                        });
                    }
                })
                .detach();
            }
        });
    })
    .detach();
}

/// Non-window fallback upload: fails closed if destination cannot be listed and skips on conflict.
pub fn copy_to_remote(source: PathBuf, remote: String) {
    let Some(exe) = rclone_exe() else {
        install_rclone();
        return;
    };
    std::thread::spawn(move || {
        let listing = list_remote_uploads(&exe, &remote);
        match plan_remote_upload(&source, &remote, listing.as_deref().map_err(String::as_str)) {
            UploadPlan::Direct { item_name, args } => match run_rclone_upload(&exe, &args) {
                Ok(()) => log::info!("aerocloud: uploaded {item_name} to {remote}:AeroFiles-Uploads"),
                Err(err) => log::warn!("aerocloud upload failed ({remote}): {err}"),
            },
            UploadPlan::Conflict { item_name, .. } => {
                log::warn!("aerocloud upload skipped due to conflict ({remote}): {item_name}");
            }
            UploadPlan::Abort { reason } => {
                log::warn!("aerocloud upload aborted ({remote}): {reason}");
            }
        }
    });
}

/// Cached list of configured remote names for fast context menu rendering without blocking UI.
static REMOTES_MENU_CACHE: OnceLock<std::sync::Mutex<Option<Vec<CloudRemote>>>> = OnceLock::new();
static REMOTES_MENU_LOADING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn ensure_remotes_cache_async() {
    use std::sync::atomic::Ordering::SeqCst;
    if REMOTES_MENU_LOADING.swap(true, SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let list = list_all_remotes();
        let cache = REMOTES_MENU_CACHE.get_or_init(|| std::sync::Mutex::new(None));
        *cache.lock().unwrap_or_else(|e| e.into_inner()) = Some(list);
        REMOTES_MENU_LOADING.store(false, SeqCst);
    });
}

/// Returns the first cached remote name without blocking the UI thread.
/// Triggers at most one background refresh when the cache has not been populated yet.
pub fn cached_first_remote() -> Option<String> {
    let cache = REMOTES_MENU_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    let snapshot = cache.lock().unwrap_or_else(|e| e.into_inner()).clone();
    match snapshot {
        Some(list) => list.into_iter().next().map(|r| r.name),
        None => {
            ensure_remotes_cache_async();
            None
        }
    }
}

/// Build "Enviar a AeroCloud…" submenu items when local files/folders are right-clicked.
pub fn send_to_cloud_items(sources: Vec<PathBuf>) -> Vec<Item> {
    let cache = REMOTES_MENU_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    let snapshot = cache.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if snapshot.is_none() {
        ensure_remotes_cache_async();
    }
    let remotes = snapshot.unwrap_or_default();
    if remotes.is_empty() {
        return vec![Item::action(
            "Configurar AeroCloud…",
            MenuIcon::Lucide(L::Cloud),
            |w, cx| w.dispatch_action(Box::new(crate::actions::OpenCloudSettings), cx),
        )];
    }
    remotes
        .into_iter()
        .map(|r| {
            let label = format!("{} ({})", r.provider_label(), r.name);
            let r_name = r.name.clone();
            let srcs = sources.clone();
            Item::action(label, MenuIcon::Lucide(r.icon()), move |window, cx| {
                for src in &srcs {
                    copy_to_remote_in_window(src.clone(), r_name.clone(), window, cx);
                }
            })
        })
        .collect()
}

/// Build `rclone mount` arguments (without `--no-console`, which was removed in newer rclone releases).
pub fn mount_args(remote: &str, letter: char, volname: &str) -> Vec<String> {
    vec![
        "mount".to_string(),
        format!("{remote}:"),
        format!("{letter}:"),
        "--vfs-cache-mode".to_string(),
        "writes".to_string(),
        "--volname".to_string(),
        volname.to_string(),
    ]
}

/// Strict allowlist for `rclone` remote names (prevents argument/shell injection).
fn is_valid_remote_name(remote: &str) -> bool {
    !remote.is_empty()
        && remote.len() <= 64
        && remote != "."
        && remote != ".."
        && !remote.starts_with('-')
        && remote.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Strips shell metacharacters, quotes, and control characters from volume labels.
fn sanitize_volname(volname: &str) -> String {
    let cleaned: String = volname
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '"' | '\'' | '`' | '$' | ';' | '&' | '|' | '<' | '>' | '(' | ')'))
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "AeroCloud".to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

/// Builds direct `rclone.exe` arguments for a Windows Startup `.lnk` shortcut without PowerShell.
/// Returns `None` if `remote` or `letter` fails strict validation.
fn autostart_rclone_args(remote: &str, letter: char, volname: &str) -> Option<String> {
    if !is_valid_remote_name(remote) || !letter.is_ascii_alphabetic() {
        return None;
    }
    let clean_vol = sanitize_volname(volname);
    let drive = letter.to_ascii_uppercase();
    Some(format!("mount {remote}: {drive}: --vfs-cache-mode writes --volname \"{clean_vol}\""))
}

/// Legacy test helper kept only to verify C-2 invariants without invoking PowerShell.
#[cfg(test)]
fn autostart_ps_script(_lnk_path: &Path, _exe: &Path, remote: &str, letter: char, volname: &str) -> String {
    autostart_rclone_args(remote, letter, volname).unwrap_or_default()
}

/// Enable or disable silent Windows Startup auto-mount for `remote` using native COM `.lnk`.
pub fn set_autostart(remote: String, volname: String, enabled: bool) {
    let Some(lnk_path) = startup_shortcut_path(&remote) else { return };
    if !enabled {
        let _ = std::fs::remove_file(lnk_path);
        return;
    }
    let Some(exe) = rclone_exe() else { return };
    std::thread::spawn(move || {
        #[cfg(windows)]
        {
            let used: Vec<char> = ('A'..='Z').filter(|&l| rf_win::drives::letter_present(l)).collect();
            let letter = mounted_rclone_drives()
                .into_iter()
                .find(|(_, lbl)| lbl.eq_ignore_ascii_case(&volname))
                .map(|(l, _)| l)
                .or_else(|| pick_free_drive_letter(&used))
                .unwrap_or('G');
            let Some(args) = autostart_rclone_args(&remote, letter, &volname) else {
                log::warn!("aerocloud: refused unsafe autostart remote name '{remote}'");
                return;
            };
            if let Err(e) = rf_win::shortcut::create_with_args(&lnk_path, &exe, &args, exe.parent(), 7) {
                log::warn!("aerocloud: failed to create startup shortcut for {remote}: {e:#}");
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (lnk_path, exe, remote, volname);
        }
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

/// Launch `winget` installation of `rclone` in a visible console.
pub fn install_rclone() {
    let script = "Write-Host 'Instalando rclone para AeroCloud...' -ForegroundColor Cyan; \
winget install --id Rclone.Rclone -e --accept-source-agreements --accept-package-agreements; \
Write-Host ''; \
Write-Host 'Para montar nubes como unidades (ej. G:), tambien se necesita WinFsp:' -ForegroundColor Yellow; \
Write-Host '  winget install --id WinFsp.WinFsp -e' -ForegroundColor Gray; \
Write-Host 'Listo. Puedes cerrar esta ventana y volver a AeroFiles.' -ForegroundColor Green";
    run_in_powershell(script);
}

/// Launch `winget` installation of `WinFsp` in a visible console.
pub fn install_winfsp() {
    let script = "Write-Host 'Instalando WinFsp para AeroCloud...' -ForegroundColor Cyan; \
winget install --id WinFsp.WinFsp -e --accept-source-agreements --accept-package-agreements; \
Write-Host ''; \
Write-Host 'Listo. Puedes cerrar esta ventana, pulsar Actualizar en AeroFiles y montar tus nubes.' -ForegroundColor Green";
    run_in_powershell(script);
}

/// Pick a remote name that does not collide with an existing `rclone` remote (case-insensitive).
pub fn pick_unique_remote_name(base: &str, existing: &[String]) -> String {
    let base = safe_remote_token(base);
    let exists = |cand: &str| existing.iter().any(|e| e.eq_ignore_ascii_case(cand));
    if !exists(&base) {
        return base;
    }
    for n in 2..=999 {
        let cand = format!("{base}-{n}");
        if !exists(&cand) {
            return cand;
        }
    }
    format!("{base}-new")
}

/// Start an interactive `rclone config create` wizard for any supported cloud provider.
/// Never overwrites an existing remote with the same name.
pub fn connect_provider_wizard(provider_type: &str, default_name: &str, display_name: &str) {
    let Some(exe) = rclone_exe() else {
        install_rclone();
        return;
    };
    let safe_base = safe_remote_token(default_name);
    let safe_type = safe_remote_token(provider_type);
    let display_esc = display_name.replace('\'', "''");
    std::thread::spawn(move || {
        let existing: Vec<String> = list_all_remotes().into_iter().map(|r| r.name).collect();
        let unique_name = pick_unique_remote_name(&safe_base, &existing);
        let exe_str = exe.display().to_string().replace('\'', "''");
        let script = format!(
            "Write-Host 'Conectando {display_esc} como \"{unique_name}\" con rclone...' -ForegroundColor Cyan; \
Write-Host 'Sigue los pasos en esta ventana (y en tu navegador si se abre).' -ForegroundColor Gray; \
& '{exe_str}' config create {unique_name} {safe_type}; \
Write-Host ''; \
Write-Host 'Listo. Cierra esta ventana y pulsa Actualizar estado en AeroFiles -> Nube.' -ForegroundColor Green"
        );
        run_in_powershell(&script);
    });
}

/// Start the `rclone` OAuth browser login wizard to create a `gdrive` remote.
pub fn connect_wizard() {
    connect_provider_wizard("drive", "gdrive", "Google Drive");
}

static MOUNTED_PIDS: OnceLock<std::sync::Mutex<Vec<u32>>> = OnceLock::new();

fn mounted_pids_store() -> &'static std::sync::Mutex<Vec<u32>> {
    MOUNTED_PIDS.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

fn register_mounted_pid(pid: u32) {
    let mut guard = mounted_pids_store().lock().unwrap_or_else(|e| e.into_inner());
    if !guard.contains(&pid) {
        guard.push(pid);
    }
}

fn take_mounted_pids() -> Vec<u32> {
    let mut guard = mounted_pids_store().lock().unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *guard)
}

/// Builds `taskkill.exe` argument lists targeting ONLY explicit tracked PIDs (never `/IM rclone.exe` or `/F`).
fn unmount_command_args(pids: &[u32]) -> Vec<Vec<String>> {
    pids.iter()
        .map(|pid| vec!["/PID".to_string(), pid.to_string()])
        .collect()
}

/// Mount `remote` on a free drive letter (prefers `G:`) with a custom volume label.
pub fn mount_remote_with_label(remote: String, volname: String) {
    let Some(exe) = rclone_exe() else { return };
    std::thread::spawn(move || {
        let used: Vec<char> = ('A'..='Z').filter(|&l| rf_win::drives::letter_present(l)).collect();
        let Some(letter) = pick_free_drive_letter(&used) else {
            log::warn!("aerocloud: no free drive letter available");
            return;
        };
        let mut cmd = std::process::Command::new(exe);
        cmd.args(mount_args(&remote, letter, &volname));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        match cmd.spawn() {
            Ok(child) => register_mounted_pid(child.id()),
            Err(e) => log::warn!("aerocloud mount failed for {remote}: {e:#}"),
        }
    });
}

/// Mount `remote` using `"Google Drive"` as the default volume label (keeps sidebar compatibility).
pub fn mount_remote(remote: String) {
    mount_remote_with_label(remote, "Google Drive".to_string());
}

/// Silently mount every configured `rclone` remote that is not already mounted.
pub fn mount_all_configured() {
    std::thread::spawn(|| {
        let Some(_) = rclone_exe() else { return };
        let mounted = mounted_rclone_drives();
        let remotes = list_all_remotes();
        for r in remotes {
            let label = r.default_volname();
            let already = mounted.iter().any(|(_, m)| m.eq_ignore_ascii_case(&label));
            if !already {
                mount_remote_with_label(r.name, label);
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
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
            items.push(Item::action(
                "Abrir gestor AeroCloud…",
                MenuIcon::Lucide(L::Cloud),
                |w, cx| w.dispatch_action(Box::new(crate::actions::OpenCloudSettings), cx),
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

/// Stop only `rclone mount` processes spawned by AeroFiles (never kills unrelated `rclone.exe` processes).
pub fn unmount_rclone() {
    #[cfg(windows)]
    std::thread::spawn(|| {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let pids = take_mounted_pids();
        if pids.is_empty() {
            log::info!("aerocloud: no tracked rclone mount PIDs to stop");
            return;
        }
        for args in unmount_command_args(&pids) {
            let _ = std::process::Command::new("taskkill.exe")
                .args(&args)
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        }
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
            "Abrir gestor AeroCloud…",
            MenuIcon::Lucide(L::Cloud),
            |w, cx| w.dispatch_action(Box::new(crate::actions::OpenCloudSettings), cx),
        ),
        Item::action(
            "Desmontar nubes (rclone)",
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
    use super::{
        find_drive_remotes, is_gdrive_entry, logo_image, mount_args, parse_about_json, parse_all_remotes,
        pick_free_drive_letter, pick_unique_remote_name, safe_remote_token, startup_shortcut_path, upload_args,
    };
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
    fn parses_all_remotes_with_provider_labels() {
        let json = r#"{
            "gdrive": { "type": "drive" },
            "dbx": { "type": "dropbox" },
            "mega_backup": { "type": "mega" },
            "nc": { "type": "webdav" },
            "nas": { "type": "sftp" }
        }"#;
        let all = parse_all_remotes(json);
        assert_eq!(all.len(), 5);
        assert_eq!(all[0].name, "dbx");
        assert_eq!(all[0].provider_label(), "Dropbox");
        assert_eq!(all[1].default_volname(), "Google Drive");
        assert_eq!(all[2].provider_label(), "MEGA");
        assert_eq!(all[3].provider_label(), "SFTP");
        assert_eq!(all[4].provider_label(), "Nextcloud / WebDAV");
    }

    #[test]
    fn sanitizes_remote_names_for_startup_shortcuts() {
        assert_eq!(safe_remote_token("my drive/1:test"), "my_drive_1_test");
        assert_eq!(safe_remote_token(""), "remote");
        if let Some(p) = startup_shortcut_path("gdrive") {
            assert!(p.ends_with("AeroFiles-GoogleDrive.lnk"));
        }
        if let Some(p) = startup_shortcut_path("work-box") {
            assert!(p.ends_with("AeroFiles-Cloud-work-box.lnk"));
        }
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
    fn mount_args_omit_removed_no_console_flag() {
        let args = mount_args("gdrive", 'G', "Google Drive");
        assert!(args.iter().all(|a| a != "--no-console"));
        assert_eq!(args, vec!["mount", "gdrive:", "G:", "--vfs-cache-mode", "writes", "--volname", "Google Drive"]);
    }

    #[test]
    fn picks_unique_remote_name_without_overwriting() {
        let existing = vec!["gdrive".to_string(), "GDrive-2".to_string()];
        assert_eq!(pick_unique_remote_name("dropbox", &existing), "dropbox");
        assert_eq!(pick_unique_remote_name("gdrive", &existing), "gdrive-3");
        assert_eq!(pick_unique_remote_name("GDRIVE", &[]), "GDRIVE");
    }

    #[test]
    fn parses_rclone_about_quota_json() {
        let full = r#"{"total": 5497558138880, "used": 1311774766, "trashed": 191243431, "other": 67409966287, "free": 5428836397827}"#;
        let q = parse_about_json(full).expect("valid about json");
        assert_eq!(q.total, 5497558138880);
        assert_eq!(q.used, 1311774766);
        assert_eq!(q.free, 5428836397827);
        assert!(q.used_fraction() >= 0.0 && q.used_fraction() < 0.01);

        let partial = r#"{"total": 1000, "free": 250}"#;
        let qp = parse_about_json(partial).expect("partial about json");
        assert_eq!(qp.used, 750);
        assert!((qp.used_fraction() - 0.75).abs() < 0.001);

        assert!(parse_about_json(r#"{"total": 0}"#).is_none());
        assert!(parse_about_json("not json").is_none());
    }

    #[test]
    fn builds_rclone_upload_args() {
        let args = upload_args(Path::new(r"C:\Temp\my file.pdf"), "gdrive");
        assert_eq!(
            args,
            vec!["copy", r"C:\Temp\my file.pdf", "gdrive:AeroFiles-Uploads", "--ignore-existing"]
        );
    }

    #[test]
    fn m4_upload_aborts_when_destination_check_fails() {
        let plan = super::plan_remote_upload(
            Path::new(r"C:\Temp\report.pdf"),
            "gdrive",
            Err("token expired"),
        );
        match plan {
            super::UploadPlan::Abort { reason } => {
                assert!(reason.contains("token expired"), "reason: {reason}");
                assert!(reason.contains("No se subió ningún archivo"), "reason: {reason}");
            }
            other => panic!("expected Abort when remote check fails, got {other:?}"),
        }
    }

    #[test]
    fn m4_upload_detects_conflict_and_supports_skip_or_rename() {
        // File conflict (case-insensitive)
        let existing = vec!["DOC.PDF".to_string(), "doc (2).pdf".to_string()];
        let plan = super::plan_remote_upload(
            Path::new(r"C:\Temp\doc.pdf"),
            "gdrive",
            Ok(&existing),
        );
        match plan {
            super::UploadPlan::Conflict { item_name, suggested_name, rename_args } => {
                assert_eq!(item_name, "doc.pdf");
                assert_eq!(suggested_name, "doc (3).pdf");
                assert_eq!(
                    rename_args,
                    vec!["copyto", r"C:\Temp\doc.pdf", "gdrive:AeroFiles-Uploads/doc (3).pdf", "--ignore-existing"]
                );
            }
            other => panic!("expected Conflict for duplicate file, got {other:?}"),
        }

        // Directory conflict (trailing slash in rclone lsf output + dot in dir name)
        let dir = std::env::temp_dir().join(format!("aerofiles-m4-dir-{}", std::process::id())).join("my.backup");
        let _ = std::fs::create_dir_all(&dir);
        let dir_existing = vec!["MY.BACKUP/".to_string()];
        let dir_plan = super::plan_remote_upload(&dir, "gdrive", Ok(&dir_existing));
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
        match dir_plan {
            super::UploadPlan::Conflict { item_name, suggested_name, rename_args } => {
                assert_eq!(item_name, "my.backup");
                assert_eq!(suggested_name, "my.backup (2)");
                assert_eq!(rename_args[0], "copy");
                assert_eq!(rename_args[2], "gdrive:AeroFiles-Uploads/my.backup (2)");
                assert_eq!(rename_args[3], "--ignore-existing");
            }
            other => panic!("expected Conflict for duplicate dir, got {other:?}"),
        }
    }

    #[test]
    fn m4_upload_proceeds_when_no_conflict() {
        let existing = vec!["other.txt".to_string()];
        let plan = super::plan_remote_upload(
            Path::new(r"C:\Temp\report.pdf"),
            "gdrive",
            Ok(&existing),
        );
        match plan {
            super::UploadPlan::Direct { item_name, args } => {
                assert_eq!(item_name, "report.pdf");
                assert_eq!(
                    args,
                    vec!["copy", r"C:\Temp\report.pdf", "gdrive:AeroFiles-Uploads", "--ignore-existing"]
                );
            }
            other => panic!("expected Direct when no conflict, got {other:?}"),
        }
    }

    #[test]
    fn identifies_google_drive_entries_and_renders_svg() {
        assert!(is_gdrive_entry("Google Drive", Path::new(r"G:\")));
        assert!(is_gdrive_entry("Mi nube", Path::new(r"C:\Users\u\Google Drive")));
        assert!(!is_gdrive_entry("OneDrive", Path::new(r"C:\Users\u\OneDrive")));
        let img = logo_image(32).expect("Google Drive SVG should render");
        assert_eq!(img.size(0).height.0, 32);
    }

    #[test]
    fn c2_autostart_must_not_allow_powershell_injection() {
        let script = super::autostart_ps_script(
            Path::new(r"C:\Temp\test.lnk"),
            Path::new(r"C:\Tools\rclone.exe"),
            "gdrive; calc.exe",
            'G',
            "$(whoami)",
        );
        assert!(
            !script.contains("mount gdrive; calc.exe:"),
            "remote no debe interpolarse sin sanitizacion en -Command: {script}"
        );
        assert!(
            !script.contains("$(whoami)"),
            "volname no debe permitir expansion de subexpresion PowerShell $(...) en -Command: {script}"
        );
    }

    #[test]
    fn c2_autostart_rclone_args_validates_remote_and_sanitizes_volname() {
        assert!(super::autostart_rclone_args("gdrive; calc.exe", 'G', "Drive").is_none());
        assert!(super::autostart_rclone_args("-bad", 'G', "Drive").is_none());
        assert!(super::autostart_rclone_args("..", 'G', "Drive").is_none());
        assert!(super::autostart_rclone_args("gdrive", '1', "Drive").is_none());
        let args = super::autostart_rclone_args("my_drive-1", 'g', "Google Drive $(whoami)").unwrap();
        assert_eq!(args, "mount my_drive-1: G: --vfs-cache-mode writes --volname \"Google Drive whoami\"");
        assert!(!args.to_ascii_lowercase().contains("powershell"));
    }

    #[test]
    fn a2_unmount_targets_only_tracked_pids_never_image_name() {
        let cmds = super::unmount_command_args(&[4242, 7777]);
        assert_eq!(cmds.len(), 2);
        assert_eq!(cmds[0], vec!["/PID", "4242"]);
        assert_eq!(cmds[1], vec!["/PID", "7777"]);
        for args in &cmds {
            assert!(!args.iter().any(|a| a.eq_ignore_ascii_case("/IM")));
            assert!(!args.iter().any(|a| a.eq_ignore_ascii_case("/F")));
            assert!(!args.iter().any(|a| a.to_ascii_lowercase().contains("rclone")));
        }
        assert!(super::unmount_command_args(&[]).is_empty());
    }

    #[test]
    fn m5_cached_first_remote_never_blocks_when_cache_populated() {
        let cache = super::REMOTES_MENU_CACHE.get_or_init(|| std::sync::Mutex::new(None));
        let prev = cache.lock().unwrap().clone();
        *cache.lock().unwrap() = Some(vec![super::CloudRemote {
            name: "cached-drive".to_string(),
            kind: "drive".to_string(),
        }]);
        let got = super::cached_first_remote();
        *cache.lock().unwrap() = prev;
        assert_eq!(got.as_deref(), Some("cached-drive"));
    }
}
