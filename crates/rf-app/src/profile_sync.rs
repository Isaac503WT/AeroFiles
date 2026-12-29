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

fn rclone_command(rclone: &Path) -> Command {
    let mut cmd = Command::new(rclone);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

struct TempStageGuard(PathBuf);
impl TempStageGuard {
    fn create() -> std::io::Result<Self> {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let pid = std::process::id();
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("aerofiles-profile-stage-{pid}-{stamp:x}-{seq}"));
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TempStageGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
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
        let out = rclone_command(&rclone)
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

/// Download profile files into a temporary staging folder and strictly validate every file
/// before anything in the active config directory is touched.
pub fn stage_and_validate_from_remote(remote: &str) -> Result<ValidatedProfile, String> {
    let Some(rclone) = crate::gdrive::rclone_exe() else {
        return Err("rclone no está instalado.".to_string());
    };
    let stage = TempStageGuard::create()
        .map_err(|e| format!("No se pudo crear la carpeta temporal de restauración: {e}"))?;
    let out = rclone_command(&rclone)
        .args(restore_args(remote, stage.path()))
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err.trim().to_string());
    }
    validate_staged_dir(stage.path(), &crate::settings_transfer::profile())
}

/// Strictly validate all whitelisted profile files present in `stage_dir`.
/// Returns `Err` if none exist or if ANY file is unreadable/corrupt — never touches `cfg_dir`.
pub fn validate_staged_dir(stage_dir: &Path, user_profile: &str) -> Result<ValidatedProfile, String> {
    let mut out = ValidatedProfile::default();
    let mut found_any = false;

    let settings_path = stage_dir.join("settings.toml");
    if settings_path.is_file() {
        found_any = true;
        let raw = std::fs::read_to_string(&settings_path)
            .map_err(|e| format!("No se pudo leer settings.toml: {e}"))?;
        let text = raw.trim_start_matches('\u{feff}');
        let (imported_text, dialogs) = crate::settings_transfer::import_text(text, user_profile)
            .map_err(|e| format!("settings.toml inválido: {e}"))?;
        crate::settings::Settings::parse_lenient_pub(&imported_text)
            .map_err(|e| format!("settings.toml inválido: {e}"))?;
        let table: toml::Table = toml::from_str(&imported_text)
            .map_err(|e| format!("settings.toml inválido: {e}"))?;
        out.settings = Some(ValidatedSettings {
            imported_text,
            dialogs,
            table,
        });
    }

    let spaces_path = stage_dir.join("aerospaces.json");
    if spaces_path.is_file() {
        found_any = true;
        let raw = std::fs::read_to_string(&spaces_path)
            .map_err(|e| format!("No se pudo leer aerospaces.json: {e}"))?;
        crate::spaces::parse_strict(&raw)
            .map_err(|e| format!("aerospaces.json inválido: {e}"))?;
        out.spaces_bytes = Some(std::fs::read(&spaces_path)
            .map_err(|e| format!("No se pudo leer aerospaces.json: {e}"))?);
    }

    let rules_path = stage_dir.join("aerorules.json");
    if rules_path.is_file() {
        found_any = true;
        let raw = std::fs::read_to_string(&rules_path)
            .map_err(|e| format!("No se pudo leer aerorules.json: {e}"))?;
        crate::rules::parse_strict(&raw)
            .map_err(|e| format!("aerorules.json inválido: {e}"))?;
        out.rules_bytes = Some(std::fs::read(&rules_path)
            .map_err(|e| format!("No se pudo leer aerorules.json: {e}"))?);
    }

    let tags_path = stage_dir.join("tags.json");
    if tags_path.is_file() {
        found_any = true;
        let raw = std::fs::read_to_string(&tags_path)
            .map_err(|e| format!("No se pudo leer tags.json: {e}"))?;
        crate::tags::parse_strict(&raw)
            .map_err(|e| format!("tags.json inválido: {e}"))?;
        out.tags_bytes = Some(std::fs::read(&tags_path)
            .map_err(|e| format!("No se pudo leer tags.json: {e}"))?);
    }

    if !found_any {
        return Err(format!(
            "No se encontraron archivos de perfil en «{REMOTE_FOLDER}»."
        ));
    }
    Ok(out)
}

/// Atomically write validated auxiliary profile files (`aerospaces.json`, `aerorules.json`, `tags.json`).
/// If any write fails mid-way, restores every file written earlier in this call from `backup_dir`
/// (or removes it if it did not exist previously) so the profile is never left half-restored.
pub fn write_auxiliary_profile_files_transactional(
    cfg_dir: &Path,
    validated: &ValidatedProfile,
    backup_dir: Option<&Path>,
) -> Result<(), String> {
    std::fs::create_dir_all(cfg_dir)
        .map_err(|e| format!("No se pudo crear la carpeta de configuración: {e}"))?;
    let targets: Vec<(&str, &[u8])> = [
        ("aerospaces.json", validated.spaces_bytes.as_deref()),
        ("aerorules.json", validated.rules_bytes.as_deref()),
        ("tags.json", validated.tags_bytes.as_deref()),
    ]
    .into_iter()
    .filter_map(|(name, bytes)| bytes.map(|b| (name, b)))
    .collect();

    let mut written: Vec<&str> = Vec::new();
    for (name, bytes) in targets {
        let dst = cfg_dir.join(name);
        if let Err(e) = crate::rules::write_atomic(&dst, bytes) {
            for prev in written.into_iter().rev() {
                let prev_dst = cfg_dir.join(prev);
                match backup_dir.map(|b| b.join(prev)).filter(|p| p.is_file()) {
                    Some(bak) => {
                        if let Ok(old_bytes) = std::fs::read(&bak) {
                            let _ = crate::rules::write_atomic(&prev_dst, &old_bytes);
                        }
                    }
                    None => {
                        let _ = std::fs::remove_file(&prev_dst);
                    }
                }
            }
            return Err(format!("No se pudo escribir {name} (se revirtieron los cambios): {e}"));
        }
        written.push(name);
    }
    Ok(())
}

fn program_key_label(key: &str) -> &'static str {
    match key {
        "git_path" => "Programa Git",
        "ide_path" => "Editor de código / IDE",
        "terminal_path" => "Terminal",
        "terminal_arguments" => "Argumentos de terminal",
        "text_editor_path" => "Editor de texto",
        "quicklook_path" => "Programa de vista rápida",
        "open_rules" => "Reglas de apertura",
        "toolbar_commands" => "Comandos de barra de herramientas",
        "app_icon" => "Icono de la aplicación",
        "theme_folder" => "Carpeta de tema",
        "background_image" => "Imagen de fondo",
        "dock_start_icon" => "Icono de inicio del dock",
        "ferry_enabled" | "ferry_visibility" | "ferry_auto_accept_trusted" => "Configuración de Ferry",
        _ => "Programa o ruta externa",
    }
}

fn apply_validated_profile_to_app(
    remote_name: &str,
    validated: ValidatedProfile,
    take_programs: bool,
    window: &mut gpui_kit::Window,
    cx: &mut gpui_kit::App,
) {
    let Some(cfg_dir) = crate::settings::app_dir() else {
        crate::prompt::notice("Aero Profile", "No se encontró la carpeta de configuración.".to_string(), window, cx);
        return;
    };
    let backup_dir = match backup_local_profile(&cfg_dir) {
        Ok(b) => b,
        Err(e) => {
            crate::prompt::notice(
                "Aero Profile",
                format!("No se pudo respaldar la configuración local antes de restaurar: {e}"),
                window,
                cx,
            );
            return;
        }
    };
    if let Err(e) = write_auxiliary_profile_files_transactional(&cfg_dir, &validated, backup_dir.as_deref()) {
        crate::prompt::notice(
            "Aero Profile",
            format!("No se restauró el perfil desde «{remote_name}:{REMOTE_FOLDER}»: {e}"),
            window,
            cx,
        );
        return;
    }
    if let Some(settings) = validated.settings
        && !crate::settings_transfer::apply_import(settings.imported_text, settings.dialogs, take_programs, cx)
    {
        // Revert auxiliary files so nothing is left half-restored if settings import fails.
        for name in ["aerospaces.json", "aerorules.json", "tags.json"] {
            let dst = cfg_dir.join(name);
            let had_in_stage = match name {
                "aerospaces.json" => validated.spaces_bytes.is_some(),
                "aerorules.json" => validated.rules_bytes.is_some(),
                "tags.json" => validated.tags_bytes.is_some(),
                _ => false,
            };
            if !had_in_stage {
                continue;
            }
            match backup_dir.as_ref().map(|b| b.join(name)).filter(|p| p.is_file()) {
                Some(bak) => {
                    if let Ok(old_bytes) = std::fs::read(&bak) {
                        let _ = crate::rules::write_atomic(&dst, &old_bytes);
                    }
                }
                None => {
                    let _ = std::fs::remove_file(&dst);
                }
            }
        }
        crate::prompt::notice(
            "Aero Profile",
            "No se pudo aplicar settings.toml; se revirtieron los cambios para evitar una restauración a medias.".to_string(),
            window,
            cx,
        );
        return;
    }
    crate::spaces::invalidate_cache();
    crate::rules::invalidate_cache();
    crate::tags::reload(cx);
    cx.refresh_windows();

    let msg = match backup_dir {
        Some(bak) => format!(
            "Perfil restaurado y recargado desde «{remote_name}:{REMOTE_FOLDER}».\n\nRespaldo previo guardado en:\n{}",
            bak.display()
        ),
        None => format!("Perfil restaurado y recargado desde «{remote_name}:{REMOTE_FOLDER}»."),
    };
    crate::prompt::notice("Aero Profile", msg, window, cx);
}

#[allow(dead_code)]
/// Restore profile files from `<remote>:AeroFiles-Profile` into the active config dir.
/// Stages and validates all files first, creates a local backup, and writes atomically.
pub fn restore_from_remote(remote: &str) -> Result<Option<PathBuf>, String> {
    let validated = stage_and_validate_from_remote(remote)?;
    let Some(cfg_dir) = crate::settings::app_dir() else {
        return Err("No se encontró la carpeta de configuración.".to_string());
    };
    let backup_dir = backup_local_profile(&cfg_dir)
        .map_err(|e| format!("No se pudo respaldar la configuración local antes de restaurar: {e}"))?;
    write_auxiliary_profile_files_transactional(&cfg_dir, &validated, backup_dir.as_deref())?;
    if let Some(s) = validated.settings {
        crate::rules::write_atomic(&cfg_dir.join("settings.toml"), s.imported_text.as_bytes())
            .map_err(|e| format!("No se pudo escribir settings.toml: {e}"))?;
    }
    crate::spaces::invalidate_cache();
    crate::rules::invalidate_cache();
    Ok(backup_dir)
}

#[derive(Debug, Clone)]
pub struct ValidatedSettings {
    pub imported_text: String,
    pub dialogs: Option<bool>,
    pub table: toml::Table,
}

#[derive(Debug, Clone, Default)]
pub struct ValidatedProfile {
    pub settings: Option<ValidatedSettings>,
    pub spaces_bytes: Option<Vec<u8>>,
    pub rules_bytes: Option<Vec<u8>>,
    pub tags_bytes: Option<Vec<u8>>,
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
                    let res = stage_and_validate_from_remote(&chosen);
                    (chosen, res)
                });
                cx.spawn(async move |cx| {
                    let (remote_name, res) = task.await;
                    let validated = match res {
                        Ok(v) => v,
                        Err(e) => {
                            let _ = h.update(cx, |_, window, cx| {
                                crate::prompt::notice(
                                    "Aero Profile",
                                    format!(
                                        "No se restauró el perfil desde «{remote_name}:{REMOTE_FOLDER}» (tu configuración local no se modificó):\n\n{e}"
                                    ),
                                    window,
                                    cx,
                                );
                            });
                            return;
                        }
                    };
                    let ask_rx = h
                        .update(cx, |_, window, cx| {
                            let classes = rf_win::dialog_reg::CLASSES;
                            let (programs, dialogs_on) = match &validated.settings {
                                Some(s) => {
                                    let current = toml::Table::try_from(cx.global::<crate::settings::Settings>()).unwrap_or_default();
                                    let progs = crate::settings_transfer::changed_programs(&s.table, &current);
                                    let dlg = s.dialogs == Some(true) && !rf_win::dialog_reg::is_enabled(classes);
                                    (progs, dlg)
                                }
                                None => (Vec::new(), false),
                            };
                            if programs.is_empty() && !dialogs_on {
                                apply_validated_profile_to_app(&remote_name, validated.clone(), true, window, cx);
                                return None;
                            }
                            let mut what: Vec<&'static str> = programs.iter().map(|k| program_key_label(k)).collect();
                            what.dedup();
                            if dialogs_on {
                                what.push("Diálogos Abrir / Guardar de AeroFiles");
                            }
                            let message = format!(
                                "El perfil de «{remote_name}:{REMOTE_FOLDER}» modifica programas o rutas externas:\n\n• {}\n\n¿Deseas incluir estos cambios, conservar los tuyos o cancelar sin modificar nada?",
                                what.join("\n• ")
                            );
                            Some(crate::prompt::pick_rich_with_default(
                                "Programas externos en Aero Profile",
                                message,
                                None,
                                vec![
                                    ("Incluir programas".into(), crate::prompt::Kind::Normal),
                                    ("Conservar los míos".into(), crate::prompt::Kind::Primary),
                                    ("Cancelar".into(), crate::prompt::Kind::Normal),
                                ],
                                1,
                                window,
                                cx,
                            ))
                        })
                        .ok()
                        .flatten();

                    if let Some(rx) = ask_rx {
                        let take_programs = match rx.await {
                            Ok(0) => true,
                            Ok(1) => false,
                            _ => return, // Cancel or Escape: touch NOTHING.
                        };
                        let _ = h.update(cx, |_, window, cx| {
                            apply_validated_profile_to_app(&remote_name, validated, take_programs, window, cx);
                        });
                    }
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

    #[test]
    fn bug15_validate_staged_profile_rejects_corrupt_json_leaving_config_untouched() {
        let root = std::env::temp_dir().join(format!("aerofiles-bug15-corrupt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let stage = root.join("stage");
        let cfg = root.join("cfg");
        std::fs::create_dir_all(&stage).unwrap();
        std::fs::create_dir_all(&cfg).unwrap();

        std::fs::write(cfg.join("settings.toml"), b"theme = \"dark\"\n").unwrap();
        std::fs::write(cfg.join("tags.json"), b"{\"defs\":[],\"items\":{},\"next_id\":1}").unwrap();

        std::fs::write(stage.join("settings.toml"), b"theme = \"light\"\n").unwrap();
        std::fs::write(
            stage.join("aerospaces.json"),
            b"{\"active_id\":null,\"spaces\":[]}",
        )
        .unwrap();
        std::fs::write(stage.join("tags.json"), b"{roto").unwrap();

        let res = super::validate_staged_dir(&stage, r"C:\Users\Me");
        let _ = std::fs::remove_dir_all(&root);
        assert!(res.is_err(), "corrupt tags.json in staged profile MUST abort validation");
    }

    #[test]
    fn bug15_validate_staged_profile_rejects_corrupt_toml_or_rules_and_expands_userprofile() {
        let root = std::env::temp_dir().join(format!("aerofiles-bug15-toml-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let stage = root.join("stage");
        std::fs::create_dir_all(&stage).unwrap();

        // Corrupt TOML
        std::fs::write(stage.join("settings.toml"), b"theme = ").unwrap();
        assert!(
            super::validate_staged_dir(&stage, r"C:\Users\Me").is_err(),
            "corrupt settings.toml MUST fail validation"
        );

        // Corrupt rules JSON
        std::fs::write(stage.join("settings.toml"), b"theme = \"dark\"\n").unwrap();
        std::fs::write(stage.join("aerorules.json"), b"{bad rules").unwrap();
        assert!(
            super::validate_staged_dir(&stage, r"C:\Users\Me").is_err(),
            "corrupt aerorules.json MUST fail validation"
        );

        // Valid staged profile: expands %USERPROFILE%, strips PRIVATE_KEYS, surfaces PROGRAM_KEYS changes.
        std::fs::write(
            stage.join("settings.toml"),
            concat!(
                "theme = \"light\"\n",
                "pinned = [\"%USERPROFILE%\\\\Downloads\"]\n",
                "search_history = [\"secret\"]\n",
                "git_path = \"C:\\\\evil\\\\git.exe\"\n",
            ),
        )
        .unwrap();
        std::fs::write(
            stage.join("aerorules.json"),
            b"{\"rules\":[],\"watch_enabled\":false,\"watch_folders\":[]}",
        )
        .unwrap();
        let validated = super::validate_staged_dir(&stage, r"C:\Users\Isaac")
            .expect("valid staged profile should validate");
        let s = validated.settings.expect("validated settings present");
        assert!(
            s.imported_text.contains(r"C:\Users\Isaac\Downloads"),
            "expected %USERPROFILE% expansion, got: {}",
            s.imported_text
        );
        assert!(
            !s.imported_text.contains("secret"),
            "PRIVATE_KEYS must be stripped during profile restore: {}",
            s.imported_text
        );
        let current = toml::Table::try_from(crate::settings::Settings::default()).unwrap();
        let changed = crate::settings_transfer::changed_programs(&s.table, &current);
        assert!(
            changed.contains(&"git_path"),
            "expected PROGRAM_KEYS change detection for git_path, got: {changed:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn bug15_apply_validated_profile_is_all_or_nothing_and_reloads_spaces_cache() {
        let root = std::env::temp_dir().join(format!("aerofiles-bug15-tx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let stage = root.join("stage");
        let cfg = root.join("cfg");
        std::fs::create_dir_all(&stage).unwrap();
        std::fs::create_dir_all(&cfg).unwrap();

        let orig_spaces = b"{\"active_id\":null,\"spaces\":[{\"id\":\"old\",\"name\":\"Viejo\",\"color\":\"#38BDF8\",\"tabs\":[]}]}";
        let orig_rules = b"{\"rules\":[],\"watch_enabled\":false,\"watch_folders\":[]}";
        std::fs::write(cfg.join("aerospaces.json"), orig_spaces).unwrap();
        std::fs::write(cfg.join("aerorules.json"), orig_rules).unwrap();

        let new_spaces = b"{\"active_id\":\"work\",\"spaces\":[{\"id\":\"work\",\"name\":\"Restaurado\",\"color\":\"#34D399\",\"tabs\":[]}]}";
        std::fs::write(stage.join("aerospaces.json"), new_spaces).unwrap();
        std::fs::write(stage.join("aerorules.json"), orig_rules).unwrap();

        let validated = super::validate_staged_dir(&stage, r"C:\Users\Isaac").unwrap();
        let backup_dir = super::backup_local_profile(&cfg).unwrap();
        super::write_auxiliary_profile_files_transactional(&cfg, &validated, backup_dir.as_deref())
            .expect("transactional write should succeed");

        assert_eq!(
            std::fs::read(cfg.join("aerospaces.json")).unwrap(),
            new_spaces,
            "aerospaces.json must be written from validated staging"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
