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

/// Build `rclone copy` args for restoring the full profile folder from a remote.
pub fn restore_args(remote: &str, local_dir: &Path) -> Vec<String> {
    vec![
        "copy".to_string(),
        format!("{}:{REMOTE_FOLDER}", remote.trim_end_matches(':')),
        local_dir.to_string_lossy().into_owned(),
    ]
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
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, json.to_string());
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
pub fn restore_from_remote(remote: &str) -> Result<(), String> {
    let Some(rclone) = crate::gdrive::rclone_exe() else {
        return Err("rclone no está instalado.".to_string());
    };
    let Some(cfg_dir) = crate::settings::app_dir() else {
        return Err("No se encontró la carpeta de configuración.".to_string());
    };
    let _ = std::fs::create_dir_all(&cfg_dir);
    let out = Command::new(&rclone)
        .args(restore_args(remote, &cfg_dir))
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err.trim().to_string());
    }
    Ok(())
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
    #[ignore = "BUG A-1: confirmado en Fase 2; se corrige en Fase 3"]
    fn a1_restore_args_must_whitelist_only_profile_files() {
        let args = restore_args("gdrive", Path::new(r"C:\cfg"));
        let has_include = args.iter().any(|a| a == "--include");
        let has_exclude_all = args.windows(2).any(|w| w[0] == "--exclude" && w[1] == "*");
        assert!(
            has_include && has_exclude_all,
            "restore_args debe restringir la descarga a PROFILE_FILES (args actuales: {args:?})"
        );
    }
}
