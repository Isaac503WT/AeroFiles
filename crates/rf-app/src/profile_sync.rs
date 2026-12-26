//! Aero Profile: backup & restore AeroFiles settings, AeroSpaces, AeroRules, and tags
//! to/from any connected AeroCloud (`rclone`) remote.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Files synced inside `<remote>:AeroFiles-Profile`.
pub const PROFILE_FILES: &[&str] = &["settings.toml", "aerospaces.json", "aerorules.json", "tags.json"];

/// Remote folder name used by Aero Profile.
pub const REMOTE_FOLDER: &str = "AeroFiles-Profile";

/// Build `rclone copy` args for backing up a single profile file.
pub fn backup_args(local_file: &Path, remote: &str) -> Vec<String> {
    vec![
        "copy".to_string(),
        local_file.to_string_lossy().into_owned(),
        format!("{}:{REMOTE_FOLDER}", remote.trim_end_matches(':')),
        "--no-traverse".to_string(),
    ]
}

/// Build `rclone copy` args for restoring ONLY whitelisted `PROFILE_FILES` from a remote.
pub fn restore_args(remote: &str, local_dir: &Path) -> Vec<String> {
    let mut args = vec![
        "copy".to_string(),
        format!("{}:{REMOTE_FOLDER}", remote.trim_end_matches(':')),
        local_dir.to_string_lossy().into_owned(),
    ];
    for name in PROFILE_FILES {
        args.push("--include".to_string());
        args.push((*name).to_string());
    }
    args.push("--exclude".to_string());
    args.push("*".to_string());
    args
}

/// Copies existing local profile files into a unique `profile-backups/pre-restore-...` directory
/// before overwriting them during a restore. Never overwrites existing backups.
pub fn backup_local_profile(local_dir: &Path) -> std::io::Result<Option<PathBuf>> {
    let existing = existing_profile_files(local_dir);
    if existing.is_empty() {
        return Ok(None);
    }
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let backup_root = local_dir.join("profile-backups");
    let backup_dir = backup_root.join(format!("pre-restore-{stamp}-{}", std::process::id()));
    std::fs::create_dir_all(&backup_dir)?;
    for src in existing {
        if let Some(name) = src.file_name() {
            let dst = backup_dir.join(name);
            let mut reader = std::fs::File::open(&src)?;
            let mut writer = std::fs::OpenOptions::new().write(true).create_new(true).open(&dst)?;
            std::io::copy(&mut reader, &mut writer)?;
            writer.sync_all()?;
        }
    }
    Ok(Some(backup_dir))
}

/// Return the profile files that currently exist in `local_dir`.
pub fn existing_profile_files(local_dir: &Path) -> Vec<PathBuf> {
    PROFILE_FILES
        .iter()
        .map(|name| local_dir.join(name))
        .filter(|p| p.is_file())
        .collect()
}

/// Persist last backup timestamp inside `<config_dir>/aeroprofile.json`.
fn meta_path() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join("aeroprofile.json"))
}

pub fn record_backup_now(remote: &str, count: usize) {
    let Some(path) = meta_path() else { return };
    let when = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    let json = serde_json::json!({
        "last_backup_at": when,
        "remote": remote,
        "files": count,
    });
    let _ = crate::rules::write_atomic(&path, json.to_string().as_bytes());
}

/// Return a human-readable Spanish label for the last backup, if any.
pub fn last_backup_label() -> Option<String> {
    let path = meta_path()?;
    let txt = std::fs::read_to_string(path).ok()?;
    let v: serde_json::Value = serde_json::from_str(txt.trim_start_matches('\u{feff}')).ok()?;
    let when = v.get("last_backup_at")?.as_str()?;
    let remote = v.get("remote").and_then(|r| r.as_str()).unwrap_or("nube");
    Some(format!("Último respaldo: {when} ({remote})"))
}

/// Back up existing profile files to `<remote>:AeroFiles-Profile` via `rclone`.
pub fn backup_to_remote(remote: &str) -> Result<usize, String> {
    let Some(rclone) = crate::gdrive::rclone_exe() else {
        return Err("rclone no está instalado.".to_string());
    };
    let Some(cfg_dir) = crate::settings::app_dir() else {
        return Err("No se encontró la carpeta de configuración.".to_string());
    };
    let files = existing_profile_files(&cfg_dir);
    if files.is_empty() {
        return Err("No hay archivos de perfil para respaldar.".to_string());
    }
    let mut copied = 0usize;
    for f in files {
        let out = Command::new(&rclone)
            .args(backup_args(&f, remote))
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(err.trim().to_string());
        }
        copied += 1;
    }
    record_backup_now(remote, copied);
    Ok(copied)
}

/// Restore profile files from `<remote>:AeroFiles-Profile` into the active config dir.
/// Creates a local backup first, enforces the `PROFILE_FILES` whitelist, and invalidates caches.
pub fn restore_from_remote(remote: &str) -> Result<Option<PathBuf>, String> {
    let Some(rclone) = crate::gdrive::rclone_exe() else {
        return Err("rclone no está instalado.".to_string());
    };
    let Some(cfg_dir) = crate::settings::app_dir() else {
        return Err("No se encontró la carpeta de configuración.".to_string());
    };
    let _ = std::fs::create_dir_all(&cfg_dir);
    let backup_dir = backup_local_profile(&cfg_dir)
        .map_err(|e| format!("No se pudo respaldar la configuración local antes de restaurar: {e}"))?;
    let out = Command::new(&rclone)
        .args(restore_args(remote, &cfg_dir))
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err.trim().to_string());
    }
    crate::rules::invalidate_cache();
    Ok(backup_dir)
}

/// Resolve the selected remote name from `remotes` using index `idx`.
pub fn resolve_selected_remote(remotes: &[String], idx: usize) -> Option<&str> {
    remotes.get(idx).map(String::as_str)
}

/// Build the Spanish confirmation message for restoring Aero Profile, naming the remote(s) explicitly.
pub fn restore_confirm_message(remotes: &[String]) -> String {
    let files = PROFILE_FILES.join(", ");
    match remotes {
        [] => "Conecta una nube en AeroCloud primero.".to_string(),
        [single] => format!(
            "Se restaurarán únicamente estos archivos desde «{single}:{REMOTE_FOLDER}»:\n\n• {files}\n\nSe guardará primero un respaldo local automático en profile-backups/."
        ),
        many => {
            let list = many.join(", ");
            format!(
                "Elige abajo el remoto desde el cual restaurar ({list}):\n\n• {files}\n\nSe descargará de <remoto>:{REMOTE_FOLDER} y se guardará primero un respaldo local automático en profile-backups/."
            )
        }
    }
}

/// Shows a confirmation dialog before restoring profile files from `remote` and surfaces outcome notices.
pub fn prompt_restore(remote: String, window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    prompt_restore_from_remotes(vec![remote], window, cx);
}

/// Shows a confirmation dialog naming the remote (or letting the user pick one when multiple exist).
pub fn prompt_restore_from_remotes(remotes: Vec<String>, window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    use gpui_kit::SharedString;
    if remotes.is_empty() {
        crate::prompt::notice("Aero Profile", "Conecta una nube en AeroCloud primero.".to_string(), window, cx);
        return;
    }
    let msg = restore_confirm_message(&remotes);
    let selected = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let choices = if remotes.len() > 1 {
        vec![crate::prompt::Choice {
            label: format!("Remoto de AeroCloud (:{REMOTE_FOLDER})").into(),
            options: remotes.iter().map(|r| SharedString::from(r.clone())).collect(),
            selected: selected.clone(),
        }]
    } else {
        Vec::new()
    };
    let handle = window.window_handle();
    let pick_list = remotes;
    let pick_cell = selected;
    crate::prompt::show_with(
        "¿Restaurar perfil desde la nube?",
        Some(msg),
        None,
        choices,
        vec![
            crate::prompt::Button::new("Restaurar", crate::prompt::Kind::Danger, move |_, _, cx| {
                let Some(chosen) = resolve_selected_remote(&pick_list, pick_cell.get()).map(ToOwned::to_owned) else {
                    return Err("Selecciona un remoto válido.".to_string());
                };
                let h = handle;
                let task = cx.background_executor().spawn(async move {
                    let res = restore_from_remote(&chosen);
                    (chosen, res)
                });
                cx.spawn(async move |cx| {
                    let (remote_name, res) = task.await;
                    let _ = h.update(cx, |_, window, cx| match res {
                        Ok(Some(bak)) => crate::prompt::notice(
                            "Aero Profile",
                            format!(
                                "Perfil restaurado correctamente desde «{remote_name}:{REMOTE_FOLDER}».\n\nRespaldo previo guardado en:\n{}",
                                bak.display()
                            ),
                            window,
                            cx,
                        ),
                        Ok(None) => crate::prompt::notice(
                            "Aero Profile",
                            format!("Perfil restaurado correctamente desde «{remote_name}:{REMOTE_FOLDER}»."),
                            window,
                            cx,
                        ),
                        Err(e) => crate::prompt::notice(
                            "Aero Profile",
                            format!("No se pudo restaurar el perfil desde «{remote_name}:{REMOTE_FOLDER}»: {e}"),
                            window,
                            cx,
                        ),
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
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{REMOTE_FOLDER, backup_args, existing_profile_files, restore_args};

    #[test]
    fn builds_rclone_profile_args() {
        let b = backup_args(Path::new(r"C:\cfg\settings.toml"), "gdrive:");
        assert_eq!(b[0], "copy");
        assert_eq!(b[2], format!("gdrive:{REMOTE_FOLDER}"));

        let r = restore_args("gdrive", Path::new(r"C:\cfg"));
        assert_eq!(r[1], format!("gdrive:{REMOTE_FOLDER}"));
        assert_eq!(r[2], r"C:\cfg");
    }

    #[test]
    fn detects_only_existing_profile_files() {
        let dir = std::env::temp_dir().join(format!("aerofiles-profile-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("settings.toml"), b"").unwrap();
        std::fs::write(dir.join("aerospaces.json"), b"{}").unwrap();
        let found = existing_profile_files(&dir);
        assert_eq!(found.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a1_restore_args_must_whitelist_only_profile_files() {
        let args = restore_args("gdrive", Path::new(r"C:\cfg"));
        for name in super::PROFILE_FILES {
            assert!(
                args.windows(2).any(|w| w[0] == "--include" && w[1] == *name),
                "falta --include {name} en {args:?}"
            );
        }
        let has_exclude_all = args.windows(2).any(|w| w[0] == "--exclude" && w[1] == "*");
        assert!(
            has_exclude_all,
            "restore_args debe incluir --exclude * al final de la lista blanca (args: {args:?})"
        );
    }

    #[test]
    fn a1_backup_local_profile_preserves_existing_files_before_restore() {
        let dir = std::env::temp_dir().join(format!("aerofiles-a1-bak-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("settings.toml"), b"theme = 'aero'").unwrap();
        std::fs::write(dir.join("aerorules.json"), b"{\"rules\":[]}").unwrap();

        let backup = super::backup_local_profile(&dir).unwrap().expect("backup dir created");
        assert_eq!(std::fs::read(backup.join("settings.toml")).unwrap(), b"theme = 'aero'");
        assert_eq!(std::fs::read(backup.join("aerorules.json")).unwrap(), b"{\"rules\":[]}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_confirm_mentions_remote_and_supports_multi_remote_selection() {
        let single = vec!["gdrive".to_string()];
        let msg_single = super::restore_confirm_message(&single);
        assert!(msg_single.contains("gdrive:AeroFiles-Profile"), "msg: {msg_single}");
        assert!(msg_single.contains("profile-backups/"), "msg: {msg_single}");
        assert_eq!(super::resolve_selected_remote(&single, 0), Some("gdrive"));
        assert_eq!(super::resolve_selected_remote(&single, 1), None);

        let multi = vec!["fakefail".to_string(), "fakelocal".to_string()];
        let msg_multi = super::restore_confirm_message(&multi);
        assert!(msg_multi.contains("fakefail"), "msg: {msg_multi}");
        assert!(msg_multi.contains("fakelocal"), "msg: {msg_multi}");
        assert!(msg_multi.contains("AeroFiles-Profile"), "msg: {msg_multi}");
        assert!(msg_multi.contains("abajo"), "msg: {msg_multi}");
        assert!(!msg_multi.contains("arriba"), "msg: {msg_multi}");
        assert_eq!(super::resolve_selected_remote(&multi, 1), Some("fakelocal"));
    }
}
