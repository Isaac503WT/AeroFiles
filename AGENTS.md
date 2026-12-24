# AeroFiles — Guide for AI Coding Agents (OpenCode, Claude Code, Antigravity, Codex)

This file is automatically loaded by `CLAUDE.md` (`@AGENTS.md`) and compatible coding agents. Follow these rules whenever working on **AeroFiles**.

## 1. Project & Workspace Layout

- **Source code & Git repo:** `D:\Explorador Rust\AeroFiles-src` (branch: **`custom-files-ux`**)
- **Portable app (daily use):** `D:\Explorador Rust\AeroFiles`
  - `AeroFiles.exe` (main GUI app, built from `rf-app --bin rustyfiles`)
  - `directlook.exe` (Spacebar Quick Look stub, built from `rf-launcher --bin directlook`)
  - `rustyfiles-elevated.exe` (on-demand admin helper, built from `rf-elevate --bin rustyfiles-elevated`)
  - `rustyfiles_dialog.dll` (COM Open/Save dialog server, built from `rf-dialog`)
  - `.aerofiles-portable` (enables single-folder portable mode: stores all config/logs/index in `./data`)
- **One-step rebuild & deploy script:** `D:\Explorador Rust\actualizar-portable.ps1` (supports `-Release` for LTO and `-NoLaunch`)
- **Design/UX reference (READ-ONLY):** `D:\Explorador Rust\Files` (`files-community/Files`, C#/WinUI 3 — `LICENSE-MIT` / `LICENSE-MPL`). **Never copy code from `Files`;** use it only for UX/layout inspiration and implement cleanly in Rust.

> **`origin`** points to `https://github.com/Isaac503WT/AeroFiles.git` (`custom-files-ux` → `main`). **`upstream`** points to `https://github.com/gelenmedya/rustyfiles.git`. Do NOT fetch/rebase from `upstream` unless the user explicitly asks.

## 2. What AeroFiles Already Changed (Do Not Undo)

Keep these invariants intact when making changes:

1. **Identity & MIT compliance:**
   - Window titles (`... - AeroFiles`), executable version info (`rustyfiles.rc`), tray labels (`background.rs`), About page header + MIT credits card (`settings_view.rs`), and custom `AppUserModelID` (`AeroFiles.App` / `AeroFiles.Portable` in `installer.rs`).
   - `auto_update` defaults to `false` so upstream builds never overwrite AeroFiles.
   - Custom vector/multi-size ICO suite (`rustyfiles.svg`, `rustyfiles-small.svg`, `rustyfiles.ico`, `rustyfiles.png`, `directlook*.svg`, `directlook.ico`).
   - `rf-elevate` visible `FileDescription` / `ProductName` / `CompanyName` and UAC dialog titles are branded **AeroFiles** (keep internal executable filename `rustyfiles-elevated.exe`, pipe, task name, and `Program Files\rustyfiles-helper` intact for IPC/security checks).
2. **Portable single-folder mode (`crates/rf-win/src/portable.rs`):**
   - Presence of `.aerofiles-portable` next to `AeroFiles.exe` stores all user data in `./data`.
   - Default profile dirs in `settings.rs` use `AeroFiles` (not `rustyfiles`).
3. **All 49 locales fixed (`crates/rf-i18n/build.rs`):**
   - Uses `std::env::var("CARGO_MANIFEST_DIR")` at runtime (NOT `env!`), so moving/renaming the project folder never drops locales.
   - User-visible brand mentions in `es-ES.json`, `es-419.json`, and `i18n_en.rs` are rebranded to **AeroFiles** (keep technical names like `rustyfiles.log`, `rustyfiles_dialog.dll`, `rustyfiles-shellguard.exe`, and `RUSTYFILES_*` env vars untouched).
4. **Clean Files-style Settings (`settings.rs`, `settings_nav.rs`, `settings_view.rs`):**
   - `show_experimental_settings: bool` defaults to `false`.
   - Hides experimental/extra pages by default (`GeneralSeasonal`, `HyperMouse`, `Dock*`, `Desktop`, `Addons`, `Ferry`, `Organizer`, `Speed`), while keeping core explorer pages and `Sub::Integration` visible.
   - Subtle bottom toggle **"Ver experimentales" / "Ocultar experimentales"** reveals them on demand.
   - `run_mode_card` hides `Mode::WithDock` / `Mode::Shell` while clean mode is active.
5. **Clean collapsible Home (`folder_view.rs`, `suggest.rs`, `workspace.rs`):**
   - `home_folded: Vec<String>` persists collapsed Home widget sections (`quick`, `drives`, `devices`, `network`, `tags`, `recent`) with chevron + item counts.
   - Hides the *Quick setup* banner and promo strips (*GitHub Star*, *Buy me a coffee*) unless experimental mode is enabled.
6. **Git actions in Command Palette (`actions.rs`, `command_palette.rs`, `git_ui.rs`, `workspace.rs`):**
   - 8 Git actions (`GitClone`, `GitInit`, `GitCommit`, `GitNewBranch`, `GitPull`, `GitPush`, `GitSync`, `GitFetch`) wired to Command Palette and shortcut editor.
   - `clone_dialog` expands `owner/repo` shorthand to `https://github.com/owner/repo.git` and automatically navigates into the cloned folder.
7. **Default File Manager recognition (`default_fm_undo.rs`, `default_fm.rs`, `neighbours.rs`, `app_icon.rs`):**
   - `is_our_command()` matches both `aerofiles` and `rustyfiles` (case-insensitive).
8. **AeroCloud Multi-Cloud via `rclone` + `WinFsp` (`crates/rf-app/src/gdrive.rs`, `cloud_page.rs`, `places.rs`, `brand.rs`, `workspace.rs`):**
   - Sidebar **Cloud** section shows **Google Drive** with its official 4-color SVG logo (reusing `brand::render_svg_image`) plus any mounted `FUSE-*` (`rclone mount`) virtual volume (`places::matches_rclone_mount`).
   - Dedicated Settings category **`Cat::Cloud`** / **`Sub::Cloud`** / **`Page::Cloud`** (`--settings=cloud`, visible in clean mode) shows live `rclone` & `WinFsp` status badges, connected remotes with real storage quota (`rclone about --json` cached in `gdrive::cached_gdrive_quota` and rendered in *Cloud*, *Home*, sidebar, and *Properties*), Mount/Unmount and per-remote Windows Startup auto-mount toggle (`AeroFiles-GoogleDrive.lnk` / `AeroFiles-Cloud-<name>.lnk`), and 6 one-click provider cards (Google Drive, Dropbox, MEGA, OneDrive, Nextcloud/WebDAV, SFTP).
   - `mount_args()` omits `--no-console` (removed in newer `rclone` releases), and `connect_provider_wizard()` uses `pick_unique_remote_name()` so clicking *Connect* never overwrites an existing remote.
   - Command Palette actions: `OpenCloudSettings`, `MountAllClouds`.
9. **15 Official built-in Aero themes + Visual Gallery + embedded Aero Icons (`themes/aero*`, `crates/rf-app/src/themes.rs`, `theme.rs`, `image_cache.rs`, `settings_view.rs`):**
   - 15 built-in themes embedded directly in the binary via `include_str!`: **`Aero`**, **`Aero OLED`**, **`Aero Sunset`**, **`Aero Amber`**, **`Aero Crimson`**, **`Aero Coral`**, **`Aero Emerald`**, **`Aero Mint`**, **`Aero Cyan`**, **`Aero Ocean`**, **`Aero Indigo`**, **`Aero Violet`**, **`Aero Rose`**, **`Aero Slate`**, and **`Aero OLED Gold`**.
   - Transparent `titlebar_bg` over Glass/Liquid Glass (`p.titlebar_bg.a = 0.0` unconditionally when `glass::shown(hwnd)` in `theme.rs`, plus `#...00` alpha in `themes/aero*/theme.toml`).
   - 19 custom vector SVG icons in `themes/aero/icons/*.svg` including 5 semantic folder icons (`folder-code`, `folder-downloads`, `folder-docs`, `folder-media`, `folder-git`) resolved by `themes::icon_file_named()` and tinted `folder.svg` per theme inside `<data>/themes/.aero-icons/<slug>/`.
   - Interactive **Galería rápida Aero (15 temas integrados)** swatch picker (`aero_theme_gallery_card`) in *Settings → Appearance* with `Nativo` reset chip and active `✓` border.
10. **AeroSpaces + Aero Focus (`crates/rf-app/src/spaces.rs`, `workspace.rs`, `actions.rs`, `command_palette.rs`):**
   - Arc/Zen-inspired named workspaces storing tab lists + optional dual-pane paths + optional Aero Focus `theme`/`view` overrides in `<config_dir>/aerospaces.json` (retrocompatible via `#[serde(default)]`).
   - Activating a space automatically switches to its saved Aero theme (`spaces::theme_of()`).
   - Collapsible **Espacios** section in the sidebar above *Pinned* with `+` button, colored dot per space, click-to-restore, and right-click Update/Delete menu. Command Palette action: `SaveAeroSpace`.
11. **Aero Welcome, Smart Project Bar, SHA-256 Inspector, Send to AeroCloud, Aero Drop, Aero Rules & Aero Profile (`welcome.rs`, `project_bar.rs`, `preview.rs`, `drop_tray.rs`, `rules.rs`, `profile_sync.rs`, `cloud_page.rs`, `gdrive.rs`, `ctx_menu.rs`):**
   - `welcome.rs`: single-step first-launch modal offering **Aero Midnight**, **Aero Ice**, or **Windows nativo** plus quick link to AeroCloud (`OpenWelcome`).
   - `project_bar.rs`: contextual bar above `FolderView`'s listing for Rust/Node/Python/Go/Git folders with ecosystem badge, active branch, pending change count, and 1-click **Editor**, **Terminal**, **Sync**, and **GitHub** buttons.
   - `preview.rs`: 1-click **Copiar SHA-256** button off the UI thread (`sha2::Sha256`).
   - `gdrive::send_to_cloud_items` + `ctx_menu.rs`: **Enviar a AeroCloud…** submenu for local items (`rclone copy <src> <remote>:AeroFiles-Uploads`).
   - `drop_tray.rs`: **Aero Drop 2.0** staging basket with context menu **Añadir a Aero Drop**, Command Palette actions, floating bottom-right pill (`drop_tray::overlay`) with **expandable item drawer** (`toggle_open`), per-item remove (`remove`), total size readout, **Copiar**, **Mover**, **ZIP** (`tar.exe -a`), **Nube** (upload batch to AeroCloud), and **✕**.
   - `rules.rs`: **Aero Rules 2.0** auto-organizer persisted in `<config_dir>/aerorules.json` with default templates, editable toggle switches, delete (`remove_rule`), quick presets (`+ Vídeos`, `+ Audio`, `+ Código`), live **Previsualizar** (`dry_run`), 1-click **Organizar Descargas**, and Command Palette action (`RunAeroRules`).
   - `profile_sync.rs`: 1-click backup/restore of `settings.toml`, `aerospaces.json`, `aerorules.json`, and `tags.json` to/from `<remote>:AeroFiles-Profile` via `rclone copy`, recording `last_backup_at` in `aeroprofile.json` and displayed in *Settings → Cloud*.
   - `compare.rs`: **Aero Compare** (`CompareDualPanes`) top-level diff for Dual Pane mode reporting left-only, right-only, modified, and identical files.
   - `themes::import_theme_toml()`: **Importar .toml…** button in *Settings → Appearance* copies and validates user `.toml` themes into `<config_dir>/themes/<stem>/theme.toml`.
   - `spaces.rs` + `workspace.rs`: right-click menu on sidebar **Espacios** now exposes **Renombrar espacio…** (`spaces::rename`) and **Tema de Aero Focus…** (`spaces::set_theme`).
12. **Own GitHub identity & updater (`crates/rf-app/src/installer.rs`, `settings_view.rs`, `.github/`):**
   - `installer::REPO`, `REPO_URL`, `ISSUES_URL`, `RELEASES_URL` all point to `https://github.com/Isaac503WT/AeroFiles`.
   - `installer::check_github_release_portable()` checks `api.github.com/repos/Isaac503WT/AeroFiles/releases/latest` directly against `installer::AEROFILES_VERSION` (`"0.5.0"`). **Bump `AEROFILES_VERSION` whenever tagging a new release.** On **portable** builds its Download button opens the `.zip` asset in the browser; on **Setup-installed** builds (`!rf_win::portable::is_portable()`) it downloads `AeroFiles-Setup-x64.exe` to `%TEMP%` with progress (`State::Downloading` → `State::Ready`) and applies it silently on restart (`/VERYSILENT /CLOSEAPPLICATIONS /RESTARTAPPLICATIONS /SUPPRESSMSGBOXES`).
   - Removed upstream `FUNDING.yml` and legacy workflows (`badges`, `cache`, `fuzz`, `moderate`, `sign-test`, `virustotal`); `CODEOWNERS` points to `@Isaac503WT`.
   - `ci.yml` runs Windows build + focused unit tests (`rf-i18n`, `rf-win`, `rf-app`).
   - `release.yml` builds `rf-dialog` cdylib explicitly alongside `--bin` targets and publishes both **`AeroFiles-Portable-x64.zip`** and the per-user Inno Setup installer **`AeroFiles-Setup-x64.exe`** (`packaging/aerofiles-setup.iss`) on `v*` tags / manual dispatch.
   - `settings_reset.rs` keeps `home_folded` and `show_experimental_settings` registered in `FIELD_NAMES` and `FIELDS_ON` so `every_field_is_on_a_page_or_kept_or_named` stays green.

> **Maintenance rule:** Whenever a major feature or architectural change lands, update this `AGENTS.md` in the same session so future agents (OpenCode, Claude, Antigravity, Codex) always have an accurate map.

## 3. Coding Rules

- **Minimal, focused changes.** Don't refactor unrelated code.
- **Never run `cargo fmt` globally.** The tree is not rustfmt-formatted; reformatting destroys diffs and auditability.
- **Nothing blocks the UI thread.** Disk, shell, registry, and network calls run on a background executor; notify/refresh windows on the UI thread when done.
- **No new dependencies** without asking the user first.
- **Safety first:** Never terminate `explorer.exe`, never modify the user's real registry/shell settings during automated tests, and always test GUI changes with an isolated config (`RUSTYFILES_CONFIG_DIR=<temp>` and `RUSTYFILES_MULTI_INSTANCE=1`).
- **i18n convention:** Keys inside `t!("...")` are Turkish strings (matched by FNV-1a hash in `locales/*.json`); add English values in `crates/rf-app/src/i18n_en.rs`. If adding a new Spanish string directly in `es-ES.json` / `es-419.json`, compute the exact FNV-1a 32-bit hex key (`rf_i18n::key_id`).
- **ARM64 & Windows compatibility:** Keep code free of unguarded x86-only assumptions.

## 4. Build, Test & Deploy (Windows PowerShell)

`rc.exe` from the Windows SDK is required for embedding icons/version resources when not running in a VS Developer Prompt:

```powershell
$rc = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\rc.exe" | Sort-Object FullName -Descending | Select-Object -First 1
$env:PATH = "$($rc.DirectoryName);$env:PATH"; $env:RC = $rc.FullName
```

Useful commands (from `D:\Explorador Rust\AeroFiles-src`):

```powershell
# Targeted unit tests (always fast once target/debug is warm)
cargo test -p rf-i18n --lib
cargo test -p rf-win --lib -- default_fm::tests
cargo test -p rf-win --lib -- portable::tests
cargo test -p rf-app --lib -- settings_nav::tests
cargo test -p rf-app --lib -- git_ui::tests

# Full portable rebuild + update D:\Explorador Rust\AeroFiles (preserves ./data)
& 'D:\Explorador Rust\actualizar-portable.ps1'

# Full release build with LTO (for GitHub Releases)
& 'D:\Explorador Rust\actualizar-portable.ps1' -Release -NoLaunch
```

## 5. Multi-Agent Handoff & Audit Checklist

Before ending a work session in any AI tool (OpenCode, Claude, Antigravity, etc.):

1. Run the relevant unit tests and verify compilation passes with zero new errors.
2. Check `git status` and `git diff --stat` — make sure no scratch files, logs, or screenshots are left tracked or untracked in the repo.
3. Make a **clean, descriptive commit** on `custom-files-ux` summarizing *what changed* and *why* (never leave half-finished edits uncommitted).
4. Note clearly in your final message **what was tested on a live window vs. only compiled/unit-tested**, so the next agent or audit session starts with full context.
