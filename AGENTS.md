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

> **Do NOT** run `git fetch/rebase` against `gelenmedya/rustyfiles` or push to `origin` unless the user explicitly asks. `origin` still points upstream until the user configures their own GitHub repository.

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
8. **Google Drive via `rclone` (`crates/rf-app/src/gdrive.rs`, `brand.rs`, `workspace.rs`):**
   - Sidebar **Cloud** section always shows **Google Drive** with its official 4-color SVG logo (reusing `brand::render_svg_image`).
   - Detects `rclone.exe` (PATH / WinGet) and configured `type: "drive"` remotes; offers web link, `winget` install, browser OAuth (`rclone config create gdrive drive`), background `rclone mount` onto a free drive letter (`G:`..`Z:`), and one-click unmount (`unmount_rclone`).
   - `places::is_google_drive_mount` recognizes both `FAT32` (Drive for desktop) and `FUSE-*` (`rclone mount` / WinFsp) with label `"Google Drive"`. `indexer.rs` already treats non-NTFS/ReFS fixed volumes (`FUSE-rclone`) as cloud drives (no recursive USN indexing).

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
