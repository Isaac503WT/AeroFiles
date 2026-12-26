//! Installing and updating through Velopack (see notes/design/2026-11-08-install-update-design.md):
//! the Setup.exe on GitHub Releases installs per user, updates come from the same Releases.
//! A copy that wasn't installed by Velopack (a dev build, scripts/install.ps1) runs without
//! updates.

use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use velopack::sources::{GithubSource, UpdateSource};
use velopack::{VelopackAsset, VelopackAssetFeed};
use velopack::{UpdateCheck, UpdateInfo, UpdateManager, VelopackApp};

pub const REPO: &str = "https://github.com/Isaac503WT/AeroFiles";
/// AeroFiles' own release version (matches GitHub release tags like `v0.2.0`).
pub const AEROFILES_VERSION: &str = "0.7.0";
/// AppUserModelID of the installed app (Velopack names shortcuts "velopack.<pack id>").
pub const APP_ID: &str = "AeroFiles.App";

/// The id this copy's windows have on the taskbar: the portable copy's own, so that its windows neither group under the installed
/// copy's pinned button nor start the installed copy from it (discussion 1208). Notifications keep [`APP_ID`], which is the one
/// a shortcut is registered for.
pub fn window_app_id() -> &'static str {
    if rf_win::portable::data_dir().is_some() { "AeroFiles.Portable" } else { APP_ID }
}

/// Whether a process started with this first argument may apply a waiting update as it starts. Velopack does that before any code
/// of ours runs, and it ends every running rustyfiles process to do it.
///
/// WHY NOT EVERY PROCESS (the updater's log: an update from 0.7.0 to 0.7.2 was applied by a process
/// started with `--pick`, that is by another program's Open dialog; the dock, the picker, the quick search and the main app in the
/// background are all started without the user asking for rustyfiles). Only a start the user means as "open rustyfiles" applies it:
/// no argument, a folder or file to open, or a Settings page. Everything that begins with `--` otherwise is a side process (and
/// the updater's own hooks, which never apply anything). The update is not lost: the next such start applies it, and so does the
/// button in Settings and in the status bar.
///
/// WHY NOT A `packaged` ONE (the update of issue 1711): started by a program inside an MSIX package, we can run inside that package too
/// (an Open/Save dialog there starts us with `--pick`, and with no rustyfiles running yet that process stays as the main app). Windows
/// can send what it writes under %LOCALAPPDATA% to the package's private folder while what it deletes there is really deleted: the
/// update from 1.1.5 to 1.1.6 removed the installed `current` and put the new one where only that package sees it, and rustyfiles was
/// gone after the next restart.
pub fn applies_update_at_start(first_arg: Option<&str>, packaged: bool, pending: Option<&str>, dismissed: Option<&str>) -> bool {
    if packaged {
        return false;
    }
    // Later on the update card means this version waits for the Restart button (issue 2076): the card only hid itself, and
    // the next start applied the update anyway. A newer waiting version was never put off, so it is not held back.
    if pending.is_some() && pending == dismissed {
        return false;
    }
    match first_arg {
        None => true,
        Some(a) if a.starts_with("--settings=") => true,
        Some(a) => !a.starts_with("--"),
    }
}

/// First thing in `main`: Velopack's install / update / uninstall hooks run here and exit.
pub fn startup() {
    let first = std::env::args().nth(1);
    // one value only: the settings are loaded properly later, with their side effects (a full parse here also delayed every forwarded launch)
    let dismissed = crate::settings::Settings::dismissed_update_only();
    let pending = dismissed.as_ref().and_then(|_| manager()).and_then(|um| um.get_update_pending_restart()).map(|asset| asset.Version);
    VelopackApp::build()
        .set_auto_apply_on_startup(applies_update_at_start(first.as_deref(), rf_win::package::is_packaged(), pending.as_deref(), dismissed.as_deref()))
        // (an install registers nothing new by itself: what a new install may take over is asked in its first window, `ask_first_start`)
        .on_after_install_fast_callback(|_| after_install_or_update())
        .on_after_update_fast_callback(|_| {
            after_install_or_update();
            remember_dialogs_turned_off();
        })
        .on_before_uninstall_fast_callback(|_| before_uninstall())
        .run();
}

/// Registrations that are on follow this install: the default file manager, DirectLook's start
/// with Windows, and the Open/Save dialog DLL (a per-build copy).
fn after_install_or_update() {
    let Ok(me) = std::env::current_exe().map(|e| rf_win::package::launch_path(&e)) else { return };
    if rf_win::default_fm::is_enabled(rf_win::default_fm::CLASSES) {
        let _ = rf_win::default_fm::enable(&me.display().to_string(), rf_win::default_fm::CLASSES);
    }
    // the start at sign-in written by an older version opened a window: it starts in the background now
    if rf_win::dialogs::starts_with_windows() {
        let _ = rf_win::dialogs::set_start_with_windows(&me, true);
    }
    if rf_win::dialogs::starts_with_windows_as("DirectLook") {
        let _ = rf_win::dialogs::set_start_with_windows_as("DirectLook", &me.with_file_name("directlook.exe"), &["--background"], true);
    }
    let _ = crate::dialog_registration(crate::DialogReg::Follow);
    // the icon the user chose for rustyfiles' shortcuts (the update wrote them with the default)
    if let Some(icon) = crate::settings::Settings::load().app_icon {
        rf_win::shell::ensure_com();
        rf_win::app_icon::apply(Some(&icon));
    }
}

/// Whether the first start's question has rustyfiles' Open/Save dialogs ticked: when they are off and it was not the user who
/// turned them off (the mark of `crate::set_file_dialogs`, issue 3007). Until 1.3.0 an install turned them on by itself in these
/// cases; see [`ask_first_start`] for why it asks now.
fn ticks_dialogs(already_on: bool, turned_off_by_hand: bool) -> bool {
    !already_on && !turned_off_by_hand
}

/// An update of an installed copy that finds the dialogs off: the user turned them off (or did not take them at the first start's
/// question), perhaps in a version that left no mark of that yet. The mark is written now (issue 3007).
fn remember_dialogs_turned_off() {
    if !rf_win::dialog_reg::is_enabled(rf_win::dialog_reg::CLASSES) {
        crate::mark_file_dialogs_off(true);
    }
}

/// Everything rustyfiles changed in Windows goes back (settings in %APPDATA% stay).
fn before_uninstall() {
    let classes = rf_win::default_fm::CLASSES;
    if rf_win::default_fm::is_enabled(classes) {
        let _ = rf_win::default_fm::disable(classes);
    }
    let _ = rf_win::dialog_reg::disable(rf_win::dialog_reg::CLASSES);
    // "rustyfiles as the Windows shell": the next sign-in starts Explorer again, and so does this session when we were its shell
    // (issue 1086: the value stayed and named a file the uninstall had deleted)
    if rf_win::shell_switch::undo_for_uninstall() {
        log::info!("uninstall: the Windows shell was given back to Explorer");
    }
    let none = Path::new("");
    let _ = rf_win::dialogs::set_start_with_windows_as("DirectLook", none, &[], false);
    let _ = rf_win::dialogs::set_start_with_windows(none, false);
    // Explorer's auto-hide, if the Dock turned it on, back to the user's own value
    if let Some(dir) = crate::settings::path().and_then(|p| p.parent().map(Path::to_path_buf)) {
        rf_win::taskbar_autohide::release(&dir);
    }
    // DirectLook holds its exe open
    rf_win::single_instance::send_to(&crate::look::ipc::app_name(), &crate::look::ipc::Msg::Quit.encode());
    std::thread::sleep(Duration::from_millis(500));
    // and so does a running dock (a process of its own that outlives rustyfiles' window)
    crate::dock::control::stop_for_update();
    // The add-ons live beside rustyfiles' folder, so the uninstall would leave them (see `addons::root`): HyperDownload's browser
    // and "Open with" entries go first, while its program is there, then the folder (what a running add-on holds stays).
    crate::hyperdownload::unregister_host();
    if let Some(root) = crate::addons::root().filter(|r| !r.starts_with(crate::settings::local_data_dir().unwrap_or_default())) {
        let _ = std::fs::remove_dir_all(root);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Not installed by Velopack: no updates.
    NotInstalled,
    /// The Microsoft Store edition (an MSIX package): the Store updates it, Velopack never looks. Nothing waiting there, or the
    /// Store could not be asked.
    Store,
    /// The Store edition: the Store has a newer version; the About page and the Status Center lead to its page.
    StoreUpdate,
    Idle,
    Checking,
    UpToDate,
    /// Found by a check that was not to download it (auto-download is off): the About page offers to download it.
    Available(String),
    /// Version and percent downloaded.
    Downloading(String, u8),
    /// The delta packages have arrived and the full package is being built from them: no percent
    /// of its own, and it can take a minute (issue 3319: the card said "Downloading · 70%" for
    /// that whole time, so the update looked stuck).
    Preparing(String),
    /// Downloaded: applied on restart (or at the next start anyway).
    Ready(String),
    Failed(String),
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// The downloaded version, when a release between this one and it is marked important (see [`IMPORTANT_MARK`]).
static IMPORTANT: Mutex<Option<String>> = Mutex::new(None);

/// The mark that makes a release an important one: a line in its release notes on GitHub, an HTML comment, so nobody reading the
/// notes sees it. WHY (0.8.6 left the dock empty): an update was always
/// announced the same quiet way, "ready, restart", which a fix for a broken dock should not be.
pub const IMPORTANT_MARK: &str = "<!-- rustyfiles: important -->";

/// Whether the downloaded `version` brings an important fix.
pub fn is_important(version: &str) -> bool {
    IMPORTANT.lock().unwrap_or_else(|p| p.into_inner()).as_deref() == Some(version)
}

/// "0.8.7", "v0.8.7", "0.8.7-beta.1" as numbers (a pre-release counts as its version).
fn version_parts(s: &str) -> Option<(u64, u64, u64)> {
    let core = s.trim().trim_start_matches('v').split(['-', '+']).next()?;
    let mut it = core.split('.').map(|x| x.parse::<u64>().ok());
    Some((it.next()??, it.next()??, it.next()??))
}

/// Whether one of `releases` (tag, notes) newer than `current` and not newer than `target` carries [`IMPORTANT_MARK`]: a copy that
/// skipped several releases is told when any of them was important.
fn any_important(releases: &[(String, String)], current: &str, target: &str) -> bool {
    let (Some(cur), Some(tgt)) = (version_parts(current), version_parts(target)) else { return false };
    releases.iter().any(|(tag, notes)| version_parts(tag).is_some_and(|v| v > cur && v <= tgt) && notes.contains(IMPORTANT_MARK))
}

/// The waiting version whose release notes were already read by [`learn_importance`].
static IMPORTANCE_LEARNED: Mutex<Option<String>> = Mutex::new(None);

/// Shared HTTPS agent using the Windows platform certificate verifier for GitHub API calls.
fn github_api_agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
        .build()
        .into()
}

/// Reads the latest releases' notes from GitHub and remembers whether the update to `target` is an important one. One request, only
/// when an update was downloaded; on any failure the update is an ordinary one. Blocking. The same waiting version is asked about
/// once. Every check used to spend one more GitHub call on notes it had already read (issue 3701).
fn learn_importance(target: &str) {
    if IMPORTANCE_LEARNED.lock().unwrap_or_else(|p| p.into_inner()).as_deref() == Some(target) {
        return;
    }
    let agent = github_api_agent(Duration::from_secs(8));
    let api = REPO.replace("https://github.com/", "https://api.github.com/repos/") + "/releases?per_page=15";
    let answer = agent
        .get(api)
        .header("User-Agent", format!("rustyfiles/{}", version()))
        .header("Accept", "application/vnd.github+json")
        .call()
        .ok()
        .filter(|r| r.status() == 200)
        .and_then(|mut r| r.body_mut().read_to_string().ok())
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|v| v.as_array().cloned());
    let learned = answer.is_some();
    let releases: Vec<(String, String)> = answer
        .unwrap_or_default()
        .into_iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false))
        .filter_map(|r| Some((r["tag_name"].as_str()?.to_string(), r["body"].as_str().unwrap_or("").to_string())))
        .collect();
    let important = any_important(&releases, &version(), target);
    if important {
        log::info!("update: {target} is an important update");
    }
    *IMPORTANT.lock().unwrap_or_else(|p| p.into_inner()) = important.then(|| target.to_string());
    if learned {
        *IMPORTANCE_LEARNED.lock().unwrap_or_else(|p| p.into_inner()) = Some(target.to_string());
    }
}
static PENDING: Mutex<Option<UpdateInfo>> = Mutex::new(None);
/// The update a check found and did not download (`State::Available`), for the About page's Download button.
static AVAILABLE: Mutex<Option<UpdateInfo>> = Mutex::new(None);
/// Direct download URL (or release page URL) for a newer release on GitHub.
static PORTABLE_RELEASE_URL: Mutex<Option<String>> = Mutex::new(None);
/// Tag associated with `PORTABLE_RELEASE_URL` (shown while downloading the Setup installer).
static PORTABLE_RELEASE_TAG: Mutex<Option<String>> = Mutex::new(None);
/// Ed25519 public key (32 bytes, 64 hex chars) used to verify `SHA256SUMS.txt.sig`.
/// Only the PUBLIC key lives in the repository; the private key stays encrypted offline on the maintainer's PC.
pub const UPDATE_SIGNING_PUBLIC_KEY_HEX: Option<&str> =
    Some("c2d569f844e5679a550d7f0dcf8357ab69a544594c2794d578d62faf0eb6d78f");

#[cfg(not(debug_assertions))]
const fn is_valid_hex_32_const(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 64 {
        return false;
    }
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let hex = (c >= b'0' && c <= b'9') || (c >= b'a' && c <= b'f') || (c >= b'A' && c <= b'F');
        if !hex {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg(not(debug_assertions))]
const _: () = {
    match UPDATE_SIGNING_PUBLIC_KEY_HEX {
        Some(hex) if is_valid_hex_32_const(hex) => {}
        _ => panic!("Release build requires a valid 64-hex Ed25519 UPDATE_SIGNING_PUBLIC_KEY_HEX"),
    }
};

/// Resolves and validates the Ed25519 public key hex; fails closed if unset or malformed.
pub fn resolve_signing_pubkey(opt: Option<&str>) -> Result<[u8; 32], String> {
    let hex = opt.ok_or_else(|| "Actualización automática bloqueada: aún no hay clave pública Ed25519 configurada.".to_string())?;
    parse_hex_32(hex).ok_or_else(|| "Actualización automática bloqueada: clave pública Ed25519 inválida.".to_string())
}

/// Local path and verified SHA-256 hex of a downloaded `AeroFiles-Setup-x64.exe` waiting to be applied on restart.
static PENDING_SETUP_EXE: Mutex<Option<(std::path::PathBuf, String)>> = Mutex::new(None);
/// Cached ETag keyed by `(channel_id, prefer_setup)` to avoid hitting GitHub's anonymous rate limit.
static LAST_RELEASES_ETAG: Mutex<Option<(u8, bool, String)>> = Mutex::new(None);

/// Clears any pending update offer when the user switches update channels.
pub fn clear_pending_update() {
    *AVAILABLE.lock().unwrap_or_else(|p| p.into_inner()) = None;
    *PORTABLE_RELEASE_URL.lock().unwrap_or_else(|p| p.into_inner()) = None;
    *PORTABLE_RELEASE_TAG.lock().unwrap_or_else(|p| p.into_inner()) = None;
    *LAST_RELEASES_ETAG.lock().unwrap_or_else(|p| p.into_inner()) = None;
    if !matches!(state(), State::Downloading(_, _) | State::Preparing(_)) {
        set(State::Idle);
    }
}

/// Parses an HTTPS URL into `(lowercase_host, path)` rejecting non-HTTPS, userinfo (`@`),
/// non-443 ports, fragments, or `..` path traversal segments.
fn parse_strict_https_url(url: &str) -> Option<(String, &str)> {
    let trimmed = url.trim();
    if trimmed.contains(['\r', '\n', '\0']) {
        return None;
    }
    let (scheme, rest) = trimmed.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return None;
    }
    let host = match authority.split_once(':') {
        Some((h, port)) if port == "443" => h,
        Some(_) => return None,
        None => authority,
    };
    if host.is_empty() {
        return None;
    }
    let path_only = path_and_query.split(['?', '#']).next().unwrap_or(path_and_query);
    if path_only.contains('\\') || path_only.split('/').any(|seg| seg == "..") {
        return None;
    }
    Some((host.to_ascii_lowercase(), path_only))
}

/// Only official GitHub release asset URLs belonging to `Isaac503WT/AeroFiles` are accepted.
pub fn is_trusted_initial_release_url(url: &str) -> bool {
    let Some((host, path)) = parse_strict_https_url(url) else {
        return false;
    };
    host == "github.com"
        && path.starts_with("/Isaac503WT/AeroFiles/releases/download/")
        && path.len() > "/Isaac503WT/AeroFiles/releases/download/".len()
}

/// Official GitHub release page URL (fallback only when a release has no asset entries).
pub fn is_trusted_release_page_url(url: &str) -> bool {
    let Some((host, path)) = parse_strict_https_url(url) else {
        return false;
    };
    host == "github.com" && path.starts_with("/Isaac503WT/AeroFiles/releases/")
}

/// Redirect allowlist for downloading release artifacts over HTTPS.
pub fn is_allowed_download_redirect_url(url: &str) -> bool {
    let Some((host, path)) = parse_strict_https_url(url) else {
        return false;
    };
    match host.as_str() {
        "github.com" => path.starts_with("/Isaac503WT/AeroFiles/releases/"),
        "objects.githubusercontent.com"
        | "release-assets.githubusercontent.com"
        | "github-releases.githubusercontent.com" => true,
        _ => false,
    }
}

fn pick_asset_url(val: &serde_json::Value, prefer_setup: bool) -> Option<String> {
    let assets_arr = val.get("assets").and_then(|v| v.as_array());
    if let Some(assets) = assets_arr
        && !assets.is_empty()
    {
        let find_ext = |ext: &str| {
            assets.iter().find_map(|a| {
                let name = a.get("name")?.as_str()?;
                if name.to_ascii_lowercase().ends_with(ext) {
                    let url = a.get("browser_download_url")?.as_str()?;
                    is_trusted_initial_release_url(url).then(|| url.to_string())
                } else {
                    None
                }
            })
        };
        return if prefer_setup {
            find_ext(".exe").or_else(|| find_ext(".zip"))
        } else {
            find_ext(".zip").or_else(|| find_ext(".exe"))
        };
    }
    if let Some(html_url) = val.get("html_url").and_then(|v| v.as_str()) {
        if is_trusted_release_page_url(html_url) {
            return Some(html_url.to_string());
        }
        return None;
    }
    Some(format!("{REPO}/releases/latest"))
}

/// Verified metadata parsed from a signed `SHA256SUMS.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedManifest {
    pub version: String,
    /// `(filename, lowercase_64_hex_sha256)` entries.
    pub entries: Vec<(String, String)>,
}

fn parse_hex_bytes<const N: usize>(raw: &str) -> Option<[u8; N]> {
    let s = raw.trim();
    if s.len() != N * 2 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; N];
    let bytes = s.as_bytes();
    for i in 0..N {
        let hi = (bytes[i * 2] as char).to_digit(16)?;
        let lo = (bytes[i * 2 + 1] as char).to_digit(16)?;
        out[i] = ((hi << 4) | lo) as u8;
    }
    Some(out)
}

pub fn parse_hex_32(raw: &str) -> Option<[u8; 32]> {
    parse_hex_bytes::<32>(raw)
}

pub fn decode_ed25519_sig(raw: &[u8]) -> Result<[u8; 64], String> {
    if raw.len() == 64 {
        let mut sig = [0u8; 64];
        sig.copy_from_slice(raw);
        return Ok(sig);
    }
    let text = std::str::from_utf8(raw).map_err(|_| "Firma Ed25519 inválida (no es binaria de 64 bytes ni hexadecimal).".to_string())?;
    parse_hex_bytes::<64>(text).ok_or_else(|| "Firma Ed25519 inválida (longitud incorrecta).".to_string())
}

/// Parses `SHA256SUMS.txt` requiring a `# version: <ver>` header and `<64-hex>  <filename>` entries.
pub fn parse_signed_checksums(manifest_text: &str) -> Result<VerifiedManifest, String> {
    let mut version: Option<String> = None;
    let mut entries = Vec::new();
    for line in manifest_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('#') {
            let comment = rest.trim();
            if let Some(ver) = comment.strip_prefix("version:") {
                let v = ver.trim().trim_start_matches('v').to_string();
                if v.is_empty() {
                    return Err("El manifiesto firmado tiene una versión vacía.".to_string());
                }
                version = Some(v);
            }
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(file_name) = parts.next() else {
            return Err(format!("Línea inválida en SHA256SUMS.txt: {trimmed}"));
        };
        if parse_hex_32(hash).is_none() {
            return Err(format!("Hash SHA-256 inválido en SHA256SUMS.txt para {file_name}."));
        }
        entries.push((file_name.to_string(), hash.to_ascii_lowercase()));
    }
    let version = version.ok_or_else(|| "El manifiesto SHA256SUMS.txt no incluye '# version: <ver>'.".to_string())?;
    if entries.is_empty() {
        return Err("El manifiesto SHA256SUMS.txt no contiene archivos.".to_string());
    }
    Ok(VerifiedManifest { version, entries })
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| format!("No se pudo abrir archivo para SHA-256: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| format!("Error leyendo archivo para SHA-256: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

fn ct_eq_hex(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Fail-closed verification of a downloaded update artifact:
/// 1. Ed25519 signature over `manifest_bytes` using embedded `pubkey_bytes`.
/// 2. Requires `# version: <ver>` strictly newer than `current_version` (anti-downgrade).
/// 3. Exact SHA-256 match of `file_path` against `expected_filename`.
/// On ANY failure, deletes `file_path` and returns `Err`.
pub fn verify_update_payload(
    manifest_bytes: &[u8],
    sig_bytes: &[u8],
    pubkey_bytes: &[u8; 32],
    current_version: &str,
    expected_filename: &str,
    file_path: &Path,
) -> Result<String, String> {
    let cleanup = |err: String| {
        let _ = std::fs::remove_file(file_path);
        Err(err)
    };
    let sig = match decode_ed25519_sig(sig_bytes) {
        Ok(s) => s,
        Err(e) => return cleanup(e),
    };
    let pk = ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, pubkey_bytes);
    if pk.verify(manifest_bytes, &sig).is_err() {
        return cleanup("La firma Ed25519 de SHA256SUMS.txt no es válida.".to_string());
    }
    let manifest_text = match std::str::from_utf8(manifest_bytes) {
        Ok(t) => t,
        Err(_) => return cleanup("SHA256SUMS.txt no es UTF-8 válido.".to_string()),
    };
    let manifest = match parse_signed_checksums(manifest_text) {
        Ok(m) => m,
        Err(e) => return cleanup(e),
    };
    if !newer_than_waiting(&manifest.version, current_version) {
        return cleanup(format!(
            "Actualización rechazada por protección anti-downgrade (firmada: {}, actual: {}).",
            manifest.version, current_version
        ));
    }
    let Some((_, expected_hash)) = manifest
        .entries
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(expected_filename))
    else {
        return cleanup(format!("'{expected_filename}' no aparece en SHA256SUMS.txt firmado."));
    };
    let actual_hash = match sha256_file(file_path) {
        Ok(h) => h,
        Err(e) => return cleanup(e),
    };
    if !ct_eq_hex(&actual_hash, expected_hash) {
        return cleanup("El hash SHA-256 del instalador descargado no coincide con la firma.".to_string());
    }
    Ok(actual_hash)
}

fn updates_dir() -> Result<std::path::PathBuf, String> {
    let base = crate::settings::local_data_dir()
        .or_else(crate::settings::app_dir)
        .ok_or_else(|| "No se encontró un directorio privado de datos para actualizaciones.".to_string())?;
    let dir = base.join("updates");
    std::fs::create_dir_all(&dir).map_err(|e| format!("No se pudo crear la carpeta de actualizaciones: {e}"))?;
    Ok(dir)
}

fn http_get_with_verified_redirects(
    agent: &ureq::Agent,
    initial_url: &str,
) -> Result<ureq::http::Response<ureq::Body>, String> {
    if !is_trusted_initial_release_url(initial_url) {
        return Err("URL inicial de descarga no autorizada.".to_string());
    }
    let mut url = initial_url.to_string();
    for _ in 0..=5 {
        let resp = agent
            .get(&url)
            .header("User-Agent", format!("AeroFiles/{AEROFILES_VERSION}"))
            .call()
            .map_err(|e| format!("Error de red al descargar actualización: {e}"))?;
        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let loc = resp
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| "Redirección HTTP sin encabezado Location.".to_string())?;
            if !is_allowed_download_redirect_url(loc) {
                return Err(format!("Redirección bloqueada hacia host no autorizado: {loc}"));
            }
            url = loc.to_string();
            continue;
        }
        if status == 200 {
            return Ok(resp);
        }
        return Err(format!("Descarga fallida (HTTP {status})."));
    }
    Err("Demasiadas redirecciones al descargar la actualización.".to_string())
}

fn download_small_bytes(agent: &ureq::Agent, url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let resp = http_get_with_verified_redirects(agent, url)?;
    let mut reader = resp.into_body().into_reader().take((max_bytes + 1) as u64);
    let mut out = Vec::new();
    reader.read_to_end(&mut out).map_err(|e| format!("Error leyendo metadatos de actualización: {e}"))?;
    if out.len() > max_bytes {
        return Err("Los metadatos de verificación exceden el tamaño máximo permitido.".to_string());
    }
    Ok(out)
}

/// Parse GitHub's `/releases/latest` JSON into `(tag_name, download_url)`.
/// Prefers a `.zip` portable asset URL, falling back to the release's `html_url`.
pub fn parse_latest_github_release(json: &str) -> Option<(String, String)> {
    parse_latest_github_release_for(json, false)
}

/// Parse GitHub's `/releases/latest` JSON choosing either the Inno Setup `.exe` (`prefer_setup = true`)
/// or the portable `.zip` (`prefer_setup = false`), falling back to the other asset or `html_url`.
pub fn parse_latest_github_release_for(json: &str, prefer_setup: bool) -> Option<(String, String)> {
    let val: serde_json::Value = serde_json::from_str(json).ok()?;
    if val.get("draft").and_then(|v| v.as_bool()).unwrap_or(false) {
        return None;
    }
    let tag = val.get("tag_name")?.as_str()?.trim().to_string();
    if tag.is_empty() {
        return None;
    }
    Some((tag, pick_asset_url(&val, prefer_setup)?))
}

/// Parse GitHub's `/releases?per_page=...` array (or a single release object) and return the newest
/// non-draft release accepted by `channel`.
pub fn parse_github_releases_for_channel(
    json: &str,
    channel: crate::settings::UpdateChannel,
    prefer_setup: bool,
) -> Option<(String, String)> {
    let val: serde_json::Value = serde_json::from_str(json).ok()?;
    if let Some(arr) = val.as_array() {
        let mut best: Option<(String, String)> = None;
        for entry in arr {
            if entry.get("draft").and_then(|v| v.as_bool()).unwrap_or(false) {
                continue;
            }
            let is_pre = entry.get("prerelease").and_then(|v| v.as_bool()).unwrap_or(false);
            if channel == crate::settings::UpdateChannel::Stable && is_pre {
                continue;
            }
            let Some(tag) = entry.get("tag_name").and_then(|v| v.as_str()).map(|s| s.trim().to_string()) else {
                continue;
            };
            if tag.is_empty() || !channel.accepts(&tag) {
                continue;
            }
            let replace = match &best {
                None => true,
                Some((cur, _)) => newer_than_waiting(&tag, cur),
            };
            if replace {
                if let Some(url) = pick_asset_url(entry, prefer_setup) {
                    best = Some((tag, url));
                }
            }
        }
        best
    } else {
        let (tag, url) = parse_latest_github_release_for(json, prefer_setup)?;
        channel.accepts(&tag).then_some((tag, url))
    }
}

/// Downloads `AeroFiles-Setup-x64.exe` into the private `updates/` folder, verifies
/// Ed25519 signature over `SHA256SUMS.txt` (including version anti-downgrade) and SHA-256
/// of the downloaded file before marking it `State::Ready`. Fail-closed on any error.
fn download_setup_installer(tag: &str, url: &str) {
    use std::io::{Read, Write};
    if !is_trusted_initial_release_url(url) {
        set(State::Failed("URL de descarga no autorizada (solo se permite el repositorio oficial).".to_string()));
        return;
    }
    let pubkey_bytes = match resolve_signing_pubkey(UPDATE_SIGNING_PUBLIC_KEY_HEX) {
        Ok(k) => k,
        Err(e) => {
            set(State::Failed(e));
            return;
        }
    };
    let upd_dir = match updates_dir() {
        Ok(d) => d,
        Err(e) => {
            set(State::Failed(e));
            return;
        }
    };
    set(State::Downloading(tag.to_string(), 0));
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .max_redirects(0)
        .http_status_as_error(false)
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
        .build()
        .into();

    let sums_url = format!("{REPO}/releases/download/{tag}/SHA256SUMS.txt");
    let sig_url = format!("{REPO}/releases/download/{tag}/SHA256SUMS.txt.sig");
    let manifest_bytes = match download_small_bytes(&agent, &sums_url, 64 * 1024) {
        Ok(b) => b,
        Err(e) => {
            set(State::Failed(format!("No se pudo descargar SHA256SUMS.txt: {e}")));
            return;
        }
    };
    let sig_bytes = match download_small_bytes(&agent, &sig_url, 4096) {
        Ok(b) => b,
        Err(e) => {
            set(State::Failed(format!("No se pudo descargar SHA256SUMS.txt.sig: {e}")));
            return;
        }
    };
    let resp = match http_get_with_verified_redirects(&agent, url) {
        Ok(r) => r,
        Err(e) => {
            set(State::Failed(e));
            return;
        }
    };
    let total = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let expected_filename = url.rsplit('/').next().unwrap_or("AeroFiles-Setup-x64.exe");
    let safe_ver: String = tag
        .trim_start_matches('v')
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .collect();
    let part = upd_dir.join(format!("AeroFiles-Setup-{safe_ver}-{}.exe.part", std::process::id()));
    let dest = upd_dir.join(format!("AeroFiles-Setup-{safe_ver}.exe"));
    let _ = std::fs::remove_file(&part);
    let mut file = match std::fs::OpenOptions::new().write(true).create_new(true).open(&part) {
        Ok(f) => f,
        Err(e) => {
            set(State::Failed(format!("No se pudo guardar el instalador: {e}")));
            return;
        }
    };
    let mut body = resp.into_body().into_reader();
    let mut buf = [0u8; 64 * 1024];
    let mut got = 0u64;
    let mut last_pct = 0u8;
    loop {
        match body.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if let Err(e) = file.write_all(&buf[..n]) {
                    let _ = std::fs::remove_file(&part);
                    set(State::Failed(format!("Error escribiendo el instalador: {e}")));
                    return;
                }
                got += n as u64;
                if total > 0 {
                    let pct = ((got.saturating_mul(100)) / total).min(100) as u8;
                    if pct != last_pct {
                        last_pct = pct;
                        set(State::Downloading(tag.to_string(), pct));
                    }
                }
            }
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                set(State::Failed(format!("Descarga interrumpida: {e}")));
                return;
            }
        }
    }
    if let Err(e) = file.sync_all() {
        let _ = std::fs::remove_file(&part);
        set(State::Failed(format!("Error sincronizando el instalador: {e}")));
        return;
    }
    drop(file);

    set(State::Preparing(tag.to_string()));
    let verified_sha256 = match verify_update_payload(
        &manifest_bytes,
        &sig_bytes,
        &pubkey_bytes,
        AEROFILES_VERSION,
        expected_filename,
        &part,
    ) {
        Ok(h) => h,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            set(State::Failed(e));
            return;
        }
    };
    if let Err(e) = std::fs::rename(&part, &dest) {
        let _ = std::fs::remove_file(&part);
        set(State::Failed(format!("No se pudo finalizar el instalador verificado: {e}")));
        return;
    }
    *PENDING_SETUP_EXE.lock().unwrap_or_else(|p| p.into_inner()) = Some((dest, verified_sha256));
    set(State::Ready(tag.to_string()));
}

/// Check GitHub Releases directly for portable / Inno Setup builds according to the active `UpdateChannel`.
fn check_github_release_portable(quiet: bool) {
    if let Some(left) = rate_limit_left(*RATE_LIMITED_AT.lock().unwrap_or_else(|p| p.into_inner()), std::time::Instant::now()) {
        if !quiet {
            let minutes = left.as_secs().div_ceil(60);
            set(State::Failed(format!("Límite de GitHub alcanzado. Reintenta en ~{minutes} min.")));
        }
        return;
    }
    if !quiet {
        set(State::Checking);
    }
    let channel = update_channel().effective(AEROFILES_VERSION);
    let ch_id = match channel {
        crate::settings::UpdateChannel::Stable => 0u8,
        crate::settings::UpdateChannel::Canary => 1u8,
        crate::settings::UpdateChannel::Nightly => 2u8,
    };
    let prefer_setup = rf_win::portable::data_dir().is_none();
    let repo_api = REPO.replace("https://github.com/", "https://api.github.com/repos/");
    let api = if channel == crate::settings::UpdateChannel::Stable {
        format!("{repo_api}/releases/latest")
    } else {
        format!("{repo_api}/releases?per_page=20")
    };
    let agent = github_api_agent(Duration::from_secs(10));
    let mut req = agent
        .get(&api)
        .header("User-Agent", format!("AeroFiles/{AEROFILES_VERSION}"))
        .header("Accept", "application/vnd.github+json");
    if let Some((cached_ch, cached_setup, etag)) = LAST_RELEASES_ETAG.lock().unwrap_or_else(|p| p.into_inner()).clone()
        && cached_ch == ch_id
        && cached_setup == prefer_setup
    {
        req = req.header("If-None-Match", etag);
    }
    let resp = req.call();
    match resp {
        Ok(r) if r.status() == 304 => {
            if !quiet {
                let pending = PORTABLE_RELEASE_TAG.lock().unwrap_or_else(|p| p.into_inner()).clone();
                match pending {
                    Some(tag) if newer_than_waiting(&tag, AEROFILES_VERSION) => set(State::Available(tag)),
                    _ => set(State::UpToDate),
                }
            }
        }
        Ok(mut r) if r.status() == 200 => {
            if let Some(etag) = r.headers().get("etag").and_then(|v| v.to_str().ok()).map(str::to_string) {
                *LAST_RELEASES_ETAG.lock().unwrap_or_else(|p| p.into_inner()) = Some((ch_id, prefer_setup, etag));
            }
            let Ok(text) = r.body_mut().read_to_string() else {
                if !quiet {
                    set(State::Failed("No se pudo leer la respuesta de GitHub.".to_string()));
                }
                return;
            };
            let Some((tag, url)) = parse_github_releases_for_channel(&text, channel, prefer_setup) else {
                *PORTABLE_RELEASE_URL.lock().unwrap_or_else(|p| p.into_inner()) = None;
                *PORTABLE_RELEASE_TAG.lock().unwrap_or_else(|p| p.into_inner()) = None;
                if !quiet {
                    set(State::UpToDate);
                }
                return;
            };
            if newer_than_waiting(&tag, AEROFILES_VERSION) {
                *PORTABLE_RELEASE_URL.lock().unwrap_or_else(|p| p.into_inner()) = Some(url);
                *PORTABLE_RELEASE_TAG.lock().unwrap_or_else(|p| p.into_inner()) = Some(tag.clone());
                set(State::Available(tag));
            } else {
                *PORTABLE_RELEASE_URL.lock().unwrap_or_else(|p| p.into_inner()) = None;
                *PORTABLE_RELEASE_TAG.lock().unwrap_or_else(|p| p.into_inner()) = None;
                set(State::UpToDate);
            }
        }
        Ok(r) if r.status() == 403 || r.status() == 429 => {
            *RATE_LIMITED_AT.lock().unwrap_or_else(|p| p.into_inner()) = Some(std::time::Instant::now());
            if !quiet {
                set(State::Failed("Límite de GitHub alcanzado. Intenta más tarde.".to_string()));
            }
        }
        Ok(r) => {
            if !quiet {
                set(State::Failed(format!("GitHub respondió HTTP {}.", r.status())));
            }
        }
        Err(e) => {
            if !quiet {
                set(State::Failed(e.to_string()));
            }
        }
    }
}

pub fn state() -> State {
    STATE.lock().unwrap().clone().unwrap_or(State::Idle)
}

fn set(s: State) {
    if matches!(s, State::Ready(_)) && !matches!(state(), State::Ready(_)) {
        *READY_SINCE.lock().unwrap() = Some(std::time::Instant::now());
    }
    *STATE.lock().unwrap() = Some(s);
}

static READY_SINCE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// When the downloaded update became ready (the Status Center button pulses for a few seconds).
pub fn ready_since() -> Option<std::time::Instant> {
    *READY_SINCE.lock().unwrap()
}

/// A check or download is running (the About page redraws while this is true).
pub fn busy() -> bool {
    matches!(state(), State::Checking | State::Downloading(..) | State::Preparing(_))
}

/// `RUSTYFILES_FAKE_UPDATE=1` (test copies): check, download 0→100 % and "ready" without a network,
/// to see the About page's states.
fn fake_check(download: bool) {
    use std::thread::sleep;
    set(State::Checking);
    sleep(Duration::from_millis(1500));
    if !download {
        set(State::Available("9.9.9".into()));
        return;
    }
    fake_download();
}

fn fake_download() {
    use std::thread::sleep;
    for pct in (0..=100).step_by(4) {
        set(State::Downloading("9.9.9".into(), pct));
        sleep(Duration::from_millis(120));
    }
    set(State::Preparing("9.9.9".into()));
    sleep(Duration::from_millis(1500));
    // (`RUSTYFILES_FAKE_UPDATE=important`: the look of an important one)
    if std::env::var("RUSTYFILES_FAKE_UPDATE").is_ok_and(|v| v.trim() == "important") {
        *IMPORTANT.lock().unwrap_or_else(|p| p.into_inner()) = Some("9.9.9".into());
    }
    set(State::Ready("9.9.9".into()));
}

/// The update channel of the settings (About page), as the update checks read it: they run off the UI thread and cannot ask
/// the settings themselves. Set at start and before every check. Stored as a number: 0 Stable, 1 Canary, 2 Nightly.
static CHANNEL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_update_channel(channel: crate::settings::UpdateChannel) {
    use crate::settings::UpdateChannel;
    let n = match channel { UpdateChannel::Stable => 0, UpdateChannel::Canary => 1, UpdateChannel::Nightly => 2 };
    CHANNEL.store(n, std::sync::atomic::Ordering::Relaxed);
}

fn update_channel() -> crate::settings::UpdateChannel {
    use crate::settings::UpdateChannel;
    match CHANNEL.load(std::sync::atomic::Ordering::Relaxed) {
        1 => UpdateChannel::Canary,
        2 => UpdateChannel::Nightly,
        _ => UpdateChannel::Stable,
    }
}

/// The GitHub source with the channel's releases kept and the rest left out. Velopack's source knows only "pre-releases or
/// not", which cannot tell a beta from a nightly build: without this, a Canary copy would take a nightly build the day one
/// is published. The feed's assets carry their version, so the channel's rule (`UpdateChannel::accepts`) is applied there.
struct ChannelSource {
    inner: GithubSource,
    channel: crate::settings::UpdateChannel,
}

impl UpdateSource for ChannelSource {
    fn get_release_feed(&self, channel: &str, app: &velopack::bundle::Manifest, staged_user_id: &str) -> Result<VelopackAssetFeed, velopack::Error> {
        let mut feed = self.inner.get_release_feed(channel, app, staged_user_id)?;
        feed.Assets.retain(|a| self.channel.accepts(&a.Version));
        Ok(feed)
    }
    fn download_release_entry(&self, asset: &VelopackAsset, local_file: &Path, progress_sender: Option<std::sync::mpsc::Sender<i16>>) -> Result<(), velopack::Error> {
        self.inner.download_release_entry(asset, local_file, progress_sender)
    }
}

/// Whether a version is a beta: it has a pre-release part ("0.7.0-beta.1"; build metadata after a plus does not count). Pure.
pub fn is_beta(version: &str) -> bool {
    version.split('+').next().unwrap_or("").contains('-')
}

fn manager() -> Option<UpdateManager> {
    // a beta or nightly copy follows at least its own channel (`UpdateChannel::effective`); pre-releases are asked for
    // whenever the channel is not Stable, and the feed is then narrowed to the channel's own releases
    let channel = update_channel().effective(env!("CARGO_PKG_VERSION"));
    let prereleases = channel != crate::settings::UpdateChannel::Stable;
    UpdateManager::new(ChannelSource { inner: GithubSource::new(REPO, None, prereleases), channel }, None, None).ok()
}

/// This build's version (Velopack's when installed, else the crate's). Read once.
/// "0.1.0 · b241ace · 2026.11.08 02:40": the version, the commit and when it was built. The year stands first so the day and the
/// month cannot be swapped when the stamp is read (issue 1943).
pub fn version_full() -> String {
    let built = env!("RUSTYFILES_BUILT").parse::<i64>().ok().and_then(|s| chrono::DateTime::from_timestamp(s, 0));
    let when = built.map(|t| build_stamp(&t.with_timezone(&chrono::Local))).unwrap_or_default();
    format!("{} · {} · {when}", version(), env!("RUSTYFILES_COMMIT"))
}

fn build_stamp<Tz: chrono::TimeZone>(when: &chrono::DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    when.format("%Y.%m.%d %H:%M").to_string()
}

pub fn version() -> String {
    static V: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    V.get_or_init(|| manager().map(|m| m.get_current_version_as_string()).unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())).clone()
}

/// Whether the difference packages between the installed version and the newest one are less to download than the full package.
/// Pure.
///
/// WHY WE DECIDE IT: Velopack does not (read in 1.2.161 and 1.3.39: `MaximumDeltasBeforeFallback` is set and never used). It chains
/// EVERY delta the feed lists between the two versions and turns to the full package only when patching fails. A copy updates
/// straight to the newest version, so one that is several releases behind got one delta per release it skipped. Measured on our
/// releases up to 0.8.0: a delta is about 10 MB whatever the release changed, the full package 39 MB, so three releases behind was
/// 31 MB of deltas, four 41 MB (more than the full package), seven 79 MB. And the feed lists only the ten newest releases: a copy
/// older than those would download the whole chain, fail to patch (the first delta is not made from its version) and then download
/// the full package as well. With this rule nobody downloads more than the full package, and nobody more than before.
pub fn deltas_are_the_smaller_download(deltas: &[u64], full: u64) -> bool {
    let sum = deltas.iter().fold(0u64, |all, one| all.saturating_add(*one));
    !deltas.is_empty() && sum < full
}

/// How long a check may wait on GitHub before it is called a failure. The update source has no timeout of its own: a connection that
/// is made and then stalls (a proxy holding the socket, a half-open link) left the card saying "Checking…" until the app was closed
/// (a user in China, 2026-12-04: `api.github.com` answered its headers and then took over 20 s for the body, and the check never
/// came back).
const CHECK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

/// Runs `f` on a thread of its own and gives up after `timeout`: `None` means it did not return in time, and its result is dropped.
fn within<T: Send + 'static>(timeout: std::time::Duration, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(timeout).ok()
}

/// Looks for an update and, with `download`, downloads it; without, an update found is only told (`State::Available`) and waits
/// for the About page's Download button ([`download_available`]).
///
/// WHY `download` (a user on Discord, 2026-11-28, on 1.0.2: "I set to NOT download updates automatically, but it did download an
/// update. I don't want to update anything, until I do it myself."): the About page's "Check for updates" button downloaded what it
/// found whatever "Download updates automatically" said. With that switch off a check now only looks. Blocking: call off the UI
/// thread.
pub fn check(download: bool) {
    check_with(download, false)
}

/// [`check`] from the background checks: an update that waits for the restart stays shown as ready while the feed is asked (the
/// status bar's restart button does not blink away every two hours).
pub fn check_quietly(download: bool) {
    check_with(download, true)
}

/// Whether the feed's newest version `target` is newer than the update `waiting` for the restart: the numbers first, then a release
/// beats a pre-release of the same numbers ("1.1.5" over "1.1.5-beta.1"), then the pre-releases by their numbers. Pure.
pub fn newer_than_waiting(target: &str, waiting: &str) -> bool {
    fn split(v: &str) -> (Vec<u64>, Option<Vec<u64>>) {
        let v = v.trim().trim_start_matches('v').split('+').next().unwrap_or("");
        let (core, pre) = match v.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (v, None),
        };
        let nums = |s: &str| s.split(['.', '-']).map(|p| p.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)).collect::<Vec<u64>>();
        let mut c = nums(core);
        c.resize(3, 0);
        (c, pre.map(nums))
    }
    let (tc, tp) = split(target);
    let (wc, wp) = split(waiting);
    if tc != wc {
        return tc > wc;
    }
    match (tp, wp) {
        (None, Some(_)) => true,
        (Some(t), Some(w)) => t > w,
        _ => false,
    }
}

/// How long a check waits before it asks GitHub again after GitHub said the rate limit is reached (issue 3701). GitHub counts
/// the calls of one address together and the allowance comes back over an hour. Asking again at once only spends the next
/// answer on the same refusal. A plain network failure sets no wait. That one may pass in a moment and the button should
/// work again at once.
const RATE_LIMIT_WAIT: Duration = Duration::from_secs(15 * 60);
static RATE_LIMITED_AT: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// Whether a failed check was refused for the rate limit and not for the network or anything else. Pure.
fn is_rate_limit(error: &str) -> bool {
    error.to_ascii_lowercase().contains("rate limit")
}

/// The wait still left after a rate limit answer at `limited_at`. Pure.
fn rate_limit_left(limited_at: Option<std::time::Instant>, now: std::time::Instant) -> Option<Duration> {
    let left = RATE_LIMIT_WAIT.checked_sub(now.duration_since(limited_at?))?;
    (!left.is_zero()).then_some(left)
}

fn check_with(download: bool, quiet: bool) {
    if std::env::var_os("RUSTYFILES_FAKE_UPDATE").is_some() {
        return fake_check(download);
    }
    // the Store edition is the Store's to update (its policy: no updates of its own): asked whether the Store has one
    if rf_win::package::is_packaged() {
        if !quiet {
            set(State::Checking);
        }
        match rf_win::package::store_update_available() {
            Ok(true) => set(State::StoreUpdate),
            Ok(false) => set(State::Store),
            Err(e) => {
                log::info!("store edition: the Store could not be asked for an update: {e}");
                set(State::Store);
            }
        }
        return;
    }
    let Some(um) = manager() else {
        check_github_release_portable(quiet);
        return;
    };
    // An update downloaded earlier waits for the restart. The feed is asked anyway: a newer release may have come out since, and
    // taking it now makes the one restart land on the newest version (the user, 2026-12-08: a copy found an update and could not look
    // again, and one several releases behind should come up to the newest in one update). Without anything newer, or when the feed
    // cannot be reached, the waiting update stays as it was.
    let waiting = um.get_update_pending_restart();
    let keep_waiting = |why: &str| match &waiting {
        Some(ready) => {
            log::info!("update: {why}; {} still waits for the restart", ready.Version);
            set(State::Ready(ready.Version.clone()));
            true
        }
        None => false,
    };
    if let Some(left) = rate_limit_left(*RATE_LIMITED_AT.lock().unwrap_or_else(|p| p.into_inner()), std::time::Instant::now()) {
        let minutes = left.as_secs().div_ceil(60);
        if !keep_waiting("the GitHub rate limit wait is still running") {
            set(State::Failed(format!("GitHub rate limit reached. Try again in about {minutes} minutes.")));
        }
        return;
    }
    if let Some(ready) = &waiting {
        learn_importance(&ready.Version);
    }
    if !(quiet && waiting.is_some()) {
        set(State::Checking);
    }
    let asking = um.clone();
    match within(CHECK_TIMEOUT, move || asking.check_for_updates()) {
        Some(Ok(UpdateCheck::UpdateAvailable(info)))
            if waiting.as_ref().is_some_and(|ready| !newer_than_waiting(&info.TargetFullRelease.Version, &ready.Version)) =>
        {
            keep_waiting("nothing newer in the feed");
        }
        Some(Ok(UpdateCheck::UpdateAvailable(mut info))) => {
            *RATE_LIMITED_AT.lock().unwrap_or_else(|p| p.into_inner()) = None;
            let deltas: Vec<u64> = info.DeltasToTarget.iter().map(|a| a.Size).collect();
            if !deltas.is_empty() && !deltas_are_the_smaller_download(&deltas, info.TargetFullRelease.Size) {
                log::info!("update: {} deltas ({:?} bytes) against a full package of {} bytes: taking the full one", deltas.len(), deltas, info.TargetFullRelease.Size);
                info.DeltasToTarget.clear();
                info.BaseRelease = None;
            }
            if !download {
                let v = info.TargetFullRelease.Version.clone();
                *AVAILABLE.lock().unwrap_or_else(|p| p.into_inner()) = Some(*info);
                set(State::Available(v));
                return;
            }
            fetch(&um, *info);
        }
        Some(Ok(_)) => {
            *RATE_LIMITED_AT.lock().unwrap_or_else(|p| p.into_inner()) = None;
            if !keep_waiting("up to date") {
                set(State::UpToDate)
            }
        }
        Some(Err(e)) => {
            if is_rate_limit(&e.to_string()) {
                *RATE_LIMITED_AT.lock().unwrap_or_else(|p| p.into_inner()) = Some(std::time::Instant::now());
            }
            if !keep_waiting(&format!("the check failed ({e})")) {
                set(State::Failed(e.to_string()))
            }
        }
        None => {
            if !keep_waiting("GitHub did not answer") {
                set(State::Failed("GitHub did not answer within 20 seconds; check the connection".into()))
            }
        }
    }
}

/// Downloads the update a check found and left (`State::Available`), or looks again and downloads when there is none kept.
/// Blocking: call off the UI thread.
pub fn download_available() {
    if std::env::var_os("RUSTYFILES_FAKE_UPDATE").is_some() {
        return fake_download();
    }
    if let Some(url) = PORTABLE_RELEASE_URL.lock().unwrap_or_else(|p| p.into_inner()).clone() {
        let is_setup_exe = url.to_ascii_lowercase().ends_with(".exe");
        if is_setup_exe && rf_win::portable::data_dir().is_none() {
            let tag = PORTABLE_RELEASE_TAG
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
                .unwrap_or_else(|| "latest".to_string());
            download_setup_installer(&tag, &url);
        } else {
            let _ = rf_win::shell::open(Path::new(&url));
        }
        return;
    }
    let kept = AVAILABLE.lock().unwrap_or_else(|p| p.into_inner()).take();
    match (kept, manager()) {
        (Some(info), Some(um)) => fetch(&um, info),
        _ => check(true),
    }
}

/// What one progress value from Velopack means for the card: a percent while bytes arrive, and
/// the preparing state while the delta packages are patched into the full one (issue 3319). Pure.
fn progress_state(version: &str, pct: i16) -> State {
    if pct == velopack::PROGRESS_PREPARING {
        State::Preparing(version.to_string())
    } else {
        State::Downloading(version.to_string(), pct.clamp(0, 100) as u8)
    }
}

/// Downloads `info` and makes it the update applied at the next start.
fn fetch(um: &UpdateManager, info: UpdateInfo) {
    let v = info.TargetFullRelease.Version.clone();
    set(State::Downloading(v.clone(), 0));
    // Velopack reports 0–100 on a channel; mirror it into the state while it downloads
    let (tx, rx) = std::sync::mpsc::channel::<i16>();
    let pv = v.clone();
    let progress = std::thread::spawn(move || {
        for pct in rx {
            set(progress_state(&pv, pct));
        }
    });
    let result = um.download_updates(&info, Some(tx));
    let _ = progress.join();
    match result {
        Ok(()) => {
            *PENDING.lock().unwrap() = Some(info);
            // Ready first: the importance lookup is a network call of its own, and while it ran
            // the card still said the update was downloading (issue 3319). The callers redraw
            // once more when this returns, so an important update still gets its louder card.
            set(State::Ready(v.clone()));
            learn_importance(&v);
        }
        Err(e) => set(State::Failed(e.to_string())),
    }
}

/// Starts the background checks: soon after start, then every 2 hours (when auto-download is
/// on; the Check button works either way). Calls `changed` on the UI thread after each.
pub fn spawn_checks(cx: &mut gpui_kit::App, changed: impl Fn(&mut gpui_kit::App) + 'static) {
    // test copies don't look for updates, unless they fake one (RUSTYFILES_FAKE_UPDATE)
    let fake = std::env::var_os("RUSTYFILES_FAKE_UPDATE").is_some();
    // the Store edition: the Store updates it, the checks below ask the Store (asked first, so that a test copy of the package says
    // so too)
    if rf_win::package::is_packaged() && !fake {
        log::info!("store edition: package {}", rf_win::package::full_name().unwrap_or_default());
        set(State::Store);
    }
    if std::env::var_os("RUSTYFILES_CONFIG_DIR").is_some() && !fake {
        return;
    }
    cx.spawn(async move |cx| {
        let mut wait = Duration::from_secs(if fake { 2 } else { 30 });
        loop {
            cx.background_executor().timer(wait).await;
            // a file manager stays open for days: a long gap meant releases waited a day to arrive
            // (GitHub allows 60 unauthenticated calls an hour; this is one call every two hours)
            wait = Duration::from_secs(2 * 3600);
            let (auto, channel) = cx.update(|cx| {
                let s = cx.global::<crate::settings::Settings>();
                (s.auto_update, s.beta_updates)
            });
            set_update_channel(channel);
            if !auto {
                continue;
            }
            let run = cx.background_executor().spawn(async { check_quietly(true) });
            redraw_while_busy(cx).await;
            run.await;
            cx.update(|cx| changed(cx));
        }
    })
    .detach();
}

/// Redraws the active window while a check or download runs, skipping ticks where state/percent did not change.
pub async fn redraw_while_busy(cx: &mut gpui_kit::AsyncApp) {
    fn key_of(s: &State) -> (u8, u8) {
        match s {
            State::Checking => (1, 0),
            State::Downloading(_, pct) => (2, *pct),
            State::Preparing(_) => (3, 0),
            State::Available(_) => (4, 0),
            State::Ready(_) => (5, 0),
            State::UpToDate => (6, 0),
            State::Failed(_) => (7, 0),
            _ => (0, 0),
        }
    }
    cx.background_executor().timer(Duration::from_millis(50)).await;
    let mut last_key = None;
    while busy() {
        let cur = key_of(&state());
        if last_key != Some(cur) {
            last_key = Some(cur);
            cx.update(|cx| crate::refresh_active_window(cx));
        }
        cx.background_executor().timer(Duration::from_millis(150)).await;
    }
    cx.update(|cx| crate::refresh_active_window(cx));
}

/// [`restart_to_update`] as the interface asks for it: every window's open tabs are written first. The restart ends this process
/// with `exit`, which closes no window, and a session is otherwise saved only when its window closes: after "Restart and update"
/// the window came back without the folders that were open (issue 3684). Deferred, so that the window whose button was pressed is
/// not asked for its session while it handles the click.
pub fn restart_to_update_saving(cx: &mut gpui_kit::App) {
    cx.defer(|cx| {
        crate::workspace::save_all_sessions(cx);
        std::thread::spawn(restart_to_update);
    });
}

/// Restarts into the downloaded update. DirectLook is asked to quit first (its exe is replaced). From the interface, call
/// [`restart_to_update_saving`].
pub fn restart_to_update() {
    // (inside a package the new version would land in the package's private folder: see `applies_update_at_start`)
    if let Some(package) = rf_win::package::full_name() {
        log::warn!("update: not applied, this process runs inside the package {package}");
        return;
    }
    if let Some((setup_exe, expected_sha256)) = PENDING_SETUP_EXE.lock().unwrap_or_else(|p| p.into_inner()).clone() {
        match sha256_file(&setup_exe) {
            Ok(actual) if ct_eq_hex(&actual, &expected_sha256) => {}
            _ => {
                let _ = std::fs::remove_file(&setup_exe);
                *PENDING_SETUP_EXE.lock().unwrap_or_else(|p| p.into_inner()) = None;
                set(State::Failed("Verificación de integridad previa a instalar falló; archivo eliminado.".to_string()));
                return;
            }
        }
        rf_win::single_instance::send_to(&crate::look::ipc::app_name(), &crate::look::ipc::Msg::Quit.encode());
        std::thread::sleep(Duration::from_millis(300));
        crate::dock::control::stop_for_update();
        match std::process::Command::new(&setup_exe)
            .args(["/VERYSILENT", "/CLOSEAPPLICATIONS", "/RESTARTAPPLICATIONS", "/SUPPRESSMSGBOXES"])
            .spawn()
        {
            Ok(_) => {
                rf_win::handover::GATE.leave_now();
                std::process::exit(0);
            }
            Err(e) => {
                set(State::Failed(format!("No se pudo iniciar el instalador: {e}")));
                return;
            }
        }
    }
    let Some(um) = manager() else { return };
    let pending = PENDING.lock().unwrap().clone();
    rf_win::single_instance::send_to(&crate::look::ipc::app_name(), &crate::look::ipc::Msg::Quit.encode());
    std::thread::sleep(Duration::from_millis(300));
    // the dock is its own process and holds the exe open too; the new version's start brings it back
    crate::dock::control::stop_for_update();
    let asset = match pending {
        Some(info) => info.TargetFullRelease.clone(),
        None => match um.get_update_pending_restart() {
            Some(asset) => asset,
            None => return,
        },
    };
    // our window with the installer's logo while Velopack applies the update silently (its own
    // box is a plain progress dialog); Velopack's box when that window couldn't start
    let splash = crate::update_splash::launch();
    match um.wait_exit_then_apply_updates(&asset, splash.is_some(), true, Vec::<String>::new()) {
        Ok(()) => {
            // a launch in the next moments must not be forwarded to a process that ends now (see rf_win::handover)
            rf_win::handover::GATE.leave_now();
            std::process::exit(0)
        }
        Err(e) => {
            if let Some(mut s) = splash {
                let _ = s.kill();
            }
            set(State::Failed(e.to_string()));
        }
    }
}

/// The one-time "star it on GitHub" strip: after a week and 30 starts, until answered.
pub fn star_due(s: &crate::settings::Settings) -> bool {
    let now = chrono::Utc::now().timestamp_millis();
    !s.star_asked && s.first_start_ms > 0 && s.starts >= 30 && now - s.first_start_ms >= 7 * 24 * 3600 * 1000
}

/// Where a coffee is bought (the README's button).
pub const DONATE: &str = "https://www.buymeacoffee.com/ozerguzel";

const DAY_MS: i64 = 24 * 3600 * 1000;

/// The "buy me a coffee" strip: after two weeks and 40 starts, then again some weeks after each
/// answer, until turned off. Never on the same day as the star strip.
pub fn donate_due(s: &crate::settings::Settings) -> bool {
    donate_due_at(s, chrono::Utc::now().timestamp_millis())
}

fn donate_due_at(s: &crate::settings::Settings, now: i64) -> bool {
    if s.donate_never || star_due(s) || s.first_start_ms == 0 {
        return false;
    }
    if s.starts < 40 {
        return stuck_count_due(s, now);
    }
    let first = s.first_start_ms + 14 * DAY_MS;
    now >= first.max(s.donate_next_ms)
}

/// An install from before this had a count of starts that stood still while it ran in the background (`count_window_from_none`
/// has the reason): 2026-12-20, about when that was fixed.
const COUNT_FIXED_MS: i64 = 1_797_724_800_000;

/// The coffee strip for an install whose count stood still: it runs in the background, is two weeks old, was never shown the strip
/// and could not reach the 40 starts. It gets the strip once without them (the user, 2026-12-19); after its answer the usual rule
/// holds, with a count that moves again. An install made after the fix is not one of these.
fn stuck_count_due(s: &crate::settings::Settings, now: i64) -> bool {
    s.donate_seen == 0 && s.run_in_background && s.first_start_ms < COUNT_FIXED_MS && now >= s.first_start_ms + 14 * DAY_MS
}

/// How long the strip stays away after an answer: longer after a coffee than after "later".
pub fn donate_answered(s: &mut crate::settings::Settings, donated: bool) {
    let now = chrono::Utc::now().timestamp_millis();
    s.donate_next_ms = now + if donated { 120 } else { 30 } * DAY_MS;
    s.donate_seen = s.donate_seen.saturating_add(1);
}

/// Counted at each start of the app that opens a window (not for test copies or a dialog-only start). The very first start of a
/// new install also asks whether folders open in rustyfiles (`ask_first_start`).
pub fn count_start(cx: &mut gpui_kit::App) {
    if std::env::var_os("RUSTYFILES_CONFIG_DIR").is_some() {
        return;
    }
    START_COUNTED.store(true, std::sync::atomic::Ordering::Relaxed);
    let now = chrono::Utc::now().timestamp_millis();
    let first = cx.global::<crate::settings::Settings>().first_start_ms == 0;
    crate::settings::update(cx, |s| {
        if s.first_start_ms == 0 {
            s.first_start_ms = now;
        }
        s.starts = s.starts.saturating_add(1);
    });
    if first {
        FIRST_START_ASK.store(true, std::sync::atomic::Ordering::Relaxed);
        crate::welcome::show();
    }
}

/// The window of a start that [`count_start`] counted is about to open: its opening is not counted a second time.
static START_COUNTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether a main window that opens while none is open is one more start. Pure.
fn window_counts_as_a_start(test_copy: bool, start_just_counted: bool) -> bool {
    !test_copy && !start_just_counted
}

/// A main window opens while none was open: one more start, for a copy that waits in the notification area or started at sign-in
/// with no window. There a window opens with no new process, so `starts` stood still, and the star and coffee strips, which wait
/// for 30 and 40 starts ([`star_due`], [`donate_due`]), never came. That is nearly everyone since running in the background became
/// the default (1.2.2): the strips were seen by far fewer people from then on. A window opening beside an open one is not a start,
/// as a second tab never was.
pub fn count_window_from_none(cx: &mut gpui_kit::App) {
    let test_copy = std::env::var_os("RUSTYFILES_CONFIG_DIR").is_some();
    if !window_counts_as_a_start(test_copy, START_COUNTED.swap(false, std::sync::atomic::Ordering::Relaxed)) {
        return;
    }
    crate::settings::update(cx, |s| s.starts = s.starts.saturating_add(1));
}

/// Whether the first start asks to take over folders: not for a portable copy (it leaves the registry alone), not when another
/// file manager already opens folders for this user (taking that over would be a surprise; Quick setup offers it instead), and not
/// for the Microsoft Store edition (there the user turns it on in Settings or Quick setup).
fn asks_at_first_start(portable: bool, other_handler: bool, packaged: bool) -> bool {
    !portable && !other_handler && !packaged
}

/// Set by the first start of a new install ([`count_start`]) and taken when its first window is up ([`ask_first_start`]).
static FIRST_START_ASK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A new install asks once, in its first window, whether folders open in rustyfiles: the default file manager (Win+E, folders on
/// the desktop, the Recycle Bin, other programs' "Show in folder"), the catch of the Explorer windows other programs open, and, as
/// a tick in the question, rustyfiles in other programs' Open / Save dialogs. "Not now" leaves all of it to Quick setup on Home
/// and to Settings. Existing installs are not asked and keep what they have.
///
/// Up to 1.3.0 both were done with no question: the default file manager at the first start (the user, 2026-12-07: "otherwise why
/// would they download it") and the dialogs in the install hook (0.3.2). They are writes to the shell's and COM's classes in the
/// user's registry, and an unsigned installer making them with nobody clicking anything is what a trojan does: the sandboxes on
/// VirusTotal matched the 1.3.0 Setup with "Registry Persistence Mechanisms in Recycle Bin" and "Bypass UAC Using DelegateExecute",
/// and Microsoft Defender's cloud named it Trojan:Win32/Malgent and removed it from people's downloads (issues 3698, 3746, 2422).
/// The same registrations after a Yes in a window are the user's choice, and an automated run never gets there.
pub fn ask_first_start(cx: &mut gpui_kit::App) {
    if !FIRST_START_ASK.swap(false, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let portable = rf_win::portable::data_dir().is_some();
    let asks = cx.background_executor().spawn(async move {
        // let the window settle first, as the question about an interrupted copy does
        std::thread::sleep(Duration::from_millis(700));
        let classes = rf_win::default_fm::CLASSES;
        let other = rf_win::default_fm::other_folder_handler(classes).is_some_and(|o| o.program_exists);
        if !asks_at_first_start(portable, other, rf_win::package::is_packaged()) || rf_win::default_fm::is_enabled(classes) {
            return None;
        }
        Some(ticks_dialogs(rf_win::dialog_reg::is_enabled(rf_win::dialog_reg::CLASSES), crate::file_dialogs_turned_off_by_hand()))
    });
    cx.spawn(async move |cx| {
        let Some(dialogs) = asks.await else { return };
        let _ = cx.update(|cx| {
            let Some(w) = cx.active_window().or_else(|| cx.windows().first().copied()) else { return };
            let _ = w.update(cx, |_, window, cx| first_start_question(dialogs, window, cx));
        });
    })
    .detach();
}


/// The first question's text. While Smart App Control is on it ends with a line about the Open / Save dialogs: it blocks their
/// unsigned DLL inside browsers (issue 4165). The tick is left as it is; the user decides.
fn first_start_message() -> String {
    let base = crate::t!("Evet derseniz rustyfiles varsayılan dosya yöneticiniz olur: masaüstündeki klasörler, Win+E, Geri Dönüşüm Kutusu ve başka programların \"Klasörde göster\" komutu rustyfiles'ta açılır. İstediğiniz zaman Ayarlar'dan ya da Ana Sayfa'daki Hızlı kurulum'dan değiştirebilirsiniz.").to_string();
    if rf_win::smart_app_control::is_on() {
        format!("{base}\n\n{}", crate::t!("Akıllı Uygulama Denetimi açık: \"Aç / Kaydet pencerelerinde rustyfiles\" işaretliyken tarayıcılarda indirmeler engellenebilir (rustyfiles imzalanana kadar)."))
    } else {
        base
    }
}
fn first_start_question(dialogs: bool, window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    use crate::prompt::{Button, Check, Kind};
    let tick = std::rc::Rc::new(std::cell::Cell::new(dialogs));
    let picked = tick.clone();
    let yes = Button::new(crate::t!("Evet"), Kind::Primary, move |_, _, cx| {
        log::warn!("first start: the user chose rustyfiles as the file manager (Open / Save dialogs: {})", picked.get());
        crate::suggest::open_folders_in_rustyfiles(picked.get(), cx);
        Ok(())
    });
    let later = Button::new(crate::t!("Şimdi değil"), Kind::Normal, |_, _, _| Ok(()));
    let check = Check { label: crate::t!("Aç / Kaydet pencerelerinde rustyfiles").into(), note: "".into(), on: tick };
    crate::prompt::show_with_checks(
        crate::t!("Klasörler rustyfiles'ta açılsın mı?"),
        Some(first_start_message()),
        Vec::new(),
        vec![check],
        vec![yes, later],
        None,
        window,
        cx,
    );
}

#[cfg(test)]
mod tests {
    /// The restart into an update ends the process without closing a window, so the open tabs are saved by the one way in the
    /// interface has (issue 3684). No button may start the restart by itself again.
    #[test]
    fn every_restart_button_saves_the_open_tabs_first() {
        for (name, src) in [
            ("settings_view.rs", include_str!("settings_view.rs")),
            ("status_center.rs", include_str!("status_center.rs")),
            ("workspace.rs", include_str!("workspace.rs")),
        ] {
            assert!(!src.contains("spawn(crate::installer::restart_to_update)"), "{name} restarts without saving the session");
            assert!(src.contains("restart_to_update_saving(cx)"), "{name}");
        }
    }

    use super::{DAY_MS, RATE_LIMIT_WAIT, State, progress_state, build_stamp, donate_answered, donate_due, is_beta, is_rate_limit, rate_limit_left, star_due, newer_than_waiting, asks_at_first_start, ticks_dialogs, window_counts_as_a_start, within};

    #[test]
    fn the_first_question_ticks_the_open_save_dialogs_unless_the_user_turned_them_off() {
        assert!(ticks_dialogs(false, false), "a first install");
        assert!(!ticks_dialogs(false, true), "someone who turned them off (issue 3007)");
        assert!(!ticks_dialogs(true, false));
        assert!(!ticks_dialogs(true, true));
    }

    /// Nothing registers rustyfiles in the shell's or COM's classes without a click: not the install hook and not the first start
    /// (issue 3698: done silently by an unsigned installer, that is what antivirus programs call a trojan).
    #[test]
    fn an_install_and_a_first_start_register_nothing_by_themselves() {
        let src = include_str!("installer.rs");
        let part = |from: &str, to: &str| {
            let a = src.find(from).unwrap_or_else(|| panic!("{from}"));
            &src[a..a + src[a..].find(to).unwrap_or_else(|| panic!("{to}"))]
        };
        let hooks = part("pub fn startup()", "fn after_install_or_update()");
        assert!(!hooks.contains("DialogReg::Enable") && !hooks.contains("default_fm::enable"), "the install hook");
        let first = part("pub fn count_start(", "fn first_start_question(");
        assert!(!first.contains("default_fm::enable") && !first.contains("set_file_dialogs") && !first.contains("DialogReg::Enable"), "the first start");
    }

    #[test]
    fn the_build_stamp_reads_year_first() {
        let when = chrono::DateTime::from_timestamp(1_793_000_000, 0).unwrap();
        assert_eq!(build_stamp(&when), "2026.10.26 07:33");
    }

    /// An install whose count of starts stood still in the background gets the coffee strip once without the 40 starts.
    #[test]
    fn an_install_with_a_stuck_count_gets_the_coffee_strip_once() {
        let fixed = super::COUNT_FIXED_MS;
        let mut s = crate::settings::Settings::default();
        s.star_asked = true;
        s.run_in_background = true;
        s.starts = 3;
        s.first_start_ms = fixed - 20 * DAY_MS;
        assert!(super::donate_due_at(&s, fixed), "two weeks old, in the background, never shown");
        assert!(!super::donate_due_at(&s, s.first_start_ms + 13 * DAY_MS), "not two weeks yet");
        // answered: the usual rule from here (40 starts, and the wait after the answer)
        s.donate_seen = 1;
        assert!(!super::donate_due_at(&s, fixed));
        s.donate_seen = 0;
        s.run_in_background = false;
        assert!(!super::donate_due_at(&s, fixed), "its count always moved");
        s.run_in_background = true;
        s.first_start_ms = fixed + DAY_MS;
        assert!(!super::donate_due_at(&s, fixed + 30 * DAY_MS), "installed after the fix: counts as everyone");
        s.first_start_ms = fixed - 20 * DAY_MS;
        s.donate_never = true;
        assert!(!super::donate_due_at(&s, fixed));
    }

    /// A window that comes up from nothing is a start for the strips' count, except the window of a start already counted and
    /// anything in a test copy.
    #[test]
    fn a_window_from_nothing_is_one_more_start() {
        assert!(window_counts_as_a_start(false, false), "the tray copy shows its window again");
        assert!(!window_counts_as_a_start(false, true), "the window of the start count_start counted");
        assert!(!window_counts_as_a_start(true, false), "a test copy counts nothing");
    }

    /// A new install asks to take over folders, unless it is a portable copy or another file manager opens them already.
    #[test]
    fn the_first_start_asks_about_folders_only_when_nothing_else_opens_them() {
        assert!(asks_at_first_start(false, false, false));
        assert!(!asks_at_first_start(true, false, false), "a portable copy leaves the registry alone");
        assert!(!asks_at_first_start(false, true, false), "another file manager is kept");
        assert!(!asks_at_first_start(false, false, true), "the Store edition: Settings or Quick setup");
    }
    use std::time::Duration;

    /// Manual, needs the network: the update source's TLS setup (vendor/velopack: Windows' certificate store, issue 121) reaches
    /// GitHub. `cargo test -p rf-app --lib installer::tests::github_answers_through_the_windows_store -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn github_answers_through_the_windows_store() {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
            .build()
            .into();
        let body = agent.get("https://api.github.com/repos/Isaac503WT/AeroFiles/releases?per_page=1").call().unwrap().body_mut().read_to_string().unwrap();
        println!("{} bytes", body.len());
        assert!(body.contains("AeroFiles-Portable-x64.zip"));
    }

    /// The patch step after a delta download has no percent: the card says the update is being
    /// prepared instead of standing at the last download percent (issue 3319).
    #[test]
    fn the_patch_step_is_preparing_and_not_a_stuck_percent() {
        assert_eq!(progress_state("1.3.0", velopack::PROGRESS_PREPARING), State::Preparing("1.3.0".into()));
        assert_eq!(progress_state("1.3.0", 70), State::Downloading("1.3.0".into(), 70));
        assert_eq!(progress_state("1.3.0", 100), State::Downloading("1.3.0".into(), 100));
        assert_eq!(progress_state("1.3.0", 140), State::Downloading("1.3.0".into(), 100));
    }

    #[test]
    fn parses_github_latest_release_for_portable_notifier() {
        use super::{AEROFILES_VERSION, parse_github_releases_for_channel, parse_latest_github_release, parse_latest_github_release_for};
        use crate::settings::UpdateChannel;
        let json = r#"{
            "tag_name": "v0.8.0",
            "draft": false,
            "html_url": "https://github.com/Isaac503WT/AeroFiles/releases/tag/v0.8.0",
            "assets": [
                {
                    "name": "AeroFiles-Portable-x64.zip",
                    "browser_download_url": "https://github.com/Isaac503WT/AeroFiles/releases/download/v0.8.0/AeroFiles-Portable-x64.zip"
                },
                {
                    "name": "AeroFiles-Setup-x64.exe",
                    "browser_download_url": "https://github.com/Isaac503WT/AeroFiles/releases/download/v0.8.0/AeroFiles-Setup-x64.exe"
                }
            ]
        }"#;
        let (tag, url) = parse_latest_github_release(json).expect("valid release json");
        assert_eq!(tag, "v0.8.0");
        assert!(url.ends_with("AeroFiles-Portable-x64.zip"));
        let (setup_tag, setup_url) = parse_latest_github_release_for(json, true).expect("valid setup json");
        assert_eq!(setup_tag, "v0.8.0");
        assert!(setup_url.ends_with("AeroFiles-Setup-x64.exe"));
        assert!(newer_than_waiting(&tag, AEROFILES_VERSION));
        assert!(!newer_than_waiting("v0.7.0", AEROFILES_VERSION));
        assert!(!newer_than_waiting("v0.6.0", AEROFILES_VERSION));
        assert!(!newer_than_waiting("v0.5.0", AEROFILES_VERSION));

        let feed = r#"[
            {"tag_name": "v0.6.1-nightly.20261224", "draft": false, "prerelease": true, "assets": []},
            {"tag_name": "v0.6.1-beta.1", "draft": false, "prerelease": true, "assets": []},
            {"tag_name": "v0.6.0", "draft": false, "prerelease": false, "assets": []},
            {"tag_name": "v0.9.0", "draft": true, "prerelease": false, "assets": []}
        ]"#;
        assert_eq!(parse_github_releases_for_channel(feed, UpdateChannel::Stable, true).unwrap().0, "v0.6.0");
        assert_eq!(parse_github_releases_for_channel(feed, UpdateChannel::Canary, true).unwrap().0, "v0.6.1-beta.1");
        assert_eq!(parse_github_releases_for_channel(feed, UpdateChannel::Nightly, true).unwrap().0, "v0.6.1-nightly.20261224");

        let draft = r#"{"tag_name": "v9.9.9", "draft": true}"#;
        assert!(parse_latest_github_release(draft).is_none());
    }

    #[test]
    fn a_beta_is_a_version_with_a_pre_release_part() {
        assert!(is_beta("0.7.0-beta.1"));
        assert!(is_beta("1.0.0-rc.2+build.5"));
        assert!(!is_beta("0.6.5"));
        assert!(!is_beta("0.7.0"));
        assert!(!is_beta("0.7.0+with-a-hyphen-in-the-build-part"));
        assert!(!is_beta(""));
    }

    #[test]
    fn a_rate_limit_answer_starts_a_wait_and_a_network_failure_does_not() {
        assert!(is_rate_limit("http status: 403: API rate limit exceeded"));
        assert!(is_rate_limit("Rate Limit reached"));
        assert!(!is_rate_limit("connection reset by peer"));
        let at = std::time::Instant::now();
        assert_eq!(rate_limit_left(None, at), None);
        assert_eq!(rate_limit_left(Some(at), at), Some(RATE_LIMIT_WAIT));
        assert_eq!(rate_limit_left(Some(at), at + Duration::from_secs(60)), Some(RATE_LIMIT_WAIT - Duration::from_secs(60)));
        assert_eq!(rate_limit_left(Some(at), at + RATE_LIMIT_WAIT), None);
        assert_eq!(rate_limit_left(Some(at), at + RATE_LIMIT_WAIT + Duration::from_secs(60)), None);
    }

    #[test]
    fn a_check_that_does_not_come_back_is_given_up_on() {
        assert_eq!(
            within(Duration::from_millis(30), || {
                std::thread::sleep(Duration::from_millis(400));
                7
            }),
            None
        );
        assert_eq!(within(Duration::from_secs(5), || 7), Some(7));
    }

    #[test]
    fn channels_take_only_their_own_releases_and_a_test_build_keeps_its_channel() {
        use crate::settings::UpdateChannel::{Canary, Nightly, Stable};
        // Stable: full releases only, the installed copies of today never download a test build by themselves
        assert!(Stable.accepts("1.3.0") && !Stable.accepts("1.3.0-beta.2") && !Stable.accepts("1.4.0-nightly.20261218.abc1234"));
        // Canary: the betas and the release after them, never a nightly build
        assert!(Canary.accepts("1.3.0") && Canary.accepts("1.3.0-beta.2") && !Canary.accepts("1.4.0-nightly.20261218.abc1234"));
        // Nightly: everything, and until nightly builds exist it simply finds the canary and stable ones
        assert!(Nightly.accepts("1.3.0") && Nightly.accepts("1.3.0-beta.2") && Nightly.accepts("1.4.0-nightly.20261218.abc1234"));
        // a copy that is a test build follows at least its own channel, whatever the setting says
        assert_eq!(Stable.effective("1.3.0"), Stable);
        assert_eq!(Stable.effective("1.3.0-beta.2"), Canary, "installed by hand: the next betas and then the release");
        assert_eq!(Stable.effective("1.4.0-nightly.20261218.abc1234"), Nightly);
        assert_eq!(Canary.effective("1.3.0"), Canary);
        assert_eq!(Nightly.effective("1.3.0"), Nightly);
        // the old switch migrates: false is Stable, true is Canary, and both save back as the same boolean
        let old: crate::settings::UpdateChannel = toml::Value::Boolean(true).try_into().unwrap();
        assert_eq!(old, Canary);
        let old: crate::settings::UpdateChannel = toml::Value::Boolean(false).try_into().unwrap();
        assert_eq!(old, Stable);
        assert_eq!(toml::Value::try_from(Canary).unwrap(), toml::Value::Boolean(true));
        assert_eq!(toml::Value::try_from(Stable).unwrap(), toml::Value::Boolean(false));
        assert_eq!(toml::Value::try_from(Nightly).unwrap().as_str(), Some("nightly"));
        // the default of the setting is Stable
        assert_eq!(crate::settings::Settings::default().beta_updates, Stable);
        // version order across channels: a nightly of the next version beats this version's beta and release, and a
        // channel switch never offers a downgrade because only a strictly newer version is an update
        assert!(newer_than_waiting("1.4.0-nightly.20261218.abc1234", "1.3.0"));
        assert!(newer_than_waiting("1.3.0", "1.3.0-beta.2"));
        assert!(!newer_than_waiting("1.3.0", "1.4.0-nightly.20261218.abc1234"));
    }

    #[test]
    fn coffee_strip_now_and_then() {
        let now = chrono::Utc::now().timestamp_millis();
        let mut s = crate::settings::Settings::default();
        // (a copy that does not run in the background: its count of starts always moved)
        s.run_in_background = false;
        s.star_asked = true;
        s.first_start_ms = now - 15 * DAY_MS;
        s.starts = 39;
        assert!(!donate_due(&s)); // too few starts
        s.starts = 40;
        assert!(donate_due(&s));
        s.first_start_ms = now - 13 * DAY_MS;
        assert!(!donate_due(&s)); // not two weeks yet
        s.first_start_ms = now - 15 * DAY_MS;
        donate_answered(&mut s, false);
        assert!(!donate_due(&s) && s.donate_seen == 1); // "later": a month away
        s.donate_next_ms = now - 1;
        assert!(donate_due(&s));
        donate_answered(&mut s, true);
        assert!(s.donate_next_ms - now >= 119 * DAY_MS); // after a coffee: four months
        s.donate_next_ms = 0;
        s.donate_never = true;
        assert!(!donate_due(&s));
        // never together with the star strip
        let mut t = crate::settings::Settings::default();
        t.first_start_ms = now - 15 * DAY_MS;
        t.starts = 50;
        assert!(star_due(&t) && !donate_due(&t));
    }

    #[test]
    fn star_strip_waits_a_week_and_30_starts() {
        let now = chrono::Utc::now().timestamp_millis();
        let week = 7 * 24 * 3600 * 1000;
        let mut s = crate::settings::Settings::default();
        assert!(!star_due(&s)); // never started
        s.first_start_ms = now - week - 1;
        s.starts = 29;
        assert!(!star_due(&s));
        s.starts = 30;
        assert!(star_due(&s));
        s.first_start_ms = now - week + 60_000;
        assert!(!star_due(&s)); // not a week yet
        s.first_start_ms = now - week - 1;
        s.star_asked = true;
        assert!(!star_due(&s));
    }
}

#[cfg(test)]
mod delta_tests {
    use super::deltas_are_the_smaller_download;

    const MB: u64 = 1024 * 1024;

    /// With the sizes of our own releases (0.7.2 to 0.8.0: deltas of 10.0, 9.6, 9.7, 10.0 and 11.5 MB, a full package of 38.8 MB).
    #[test]
    fn deltas_are_taken_only_while_they_are_less_to_download() {
        let full = 388 * MB / 10;
        let chain = [115 * MB / 10, 100 * MB / 10, 97 * MB / 10, 96 * MB / 10, 100 * MB / 10];
        assert!(deltas_are_the_smaller_download(&chain[..1], full), "one release behind: 11.5 MB");
        assert!(deltas_are_the_smaller_download(&chain[..2], full), "two behind: 21.5 MB");
        assert!(deltas_are_the_smaller_download(&chain[..3], full), "three behind: 31.2 MB");
        assert!(!deltas_are_the_smaller_download(&chain[..4], full), "four behind: 40.8 MB is more than the full package");
        assert!(!deltas_are_the_smaller_download(&chain, full));
    }

    #[test]
    fn nothing_to_chain_or_an_unknown_size_means_the_full_package() {
        assert!(!deltas_are_the_smaller_download(&[], 40 * MB));
        assert!(!deltas_are_the_smaller_download(&[5 * MB], 0), "a feed that does not tell the full package's size");
        assert!(deltas_are_the_smaller_download(&[0], 40 * MB), "a delta of unknown size is still tried: Velopack falls back by itself");
        assert!(!deltas_are_the_smaller_download(&[u64::MAX, 1], u64::MAX), "no overflow");
        assert!(!deltas_are_the_smaller_download(&[40 * MB], 40 * MB), "the same size: the full package, which needs no patching");
    }
}

#[cfg(test)]
mod start_apply_tests {
    use super::applies_update_at_start;

    /// A waiting update is applied when the user opens rustyfiles, and never by a process started behind the user's back.
    #[test]
    fn only_a_start_the_user_means_applies_a_waiting_update() {
        for open in [None, Some(r"C:\Users\x\Documents"), Some("D:\\"), Some("report.pdf"), Some("--settings=dock"), Some("--settings=speed")] {
            assert!(applies_update_at_start(open, false, Some("1.2.2"), None), "{open:?}");
            assert!(!applies_update_at_start(open, true, Some("1.2.2"), None), "{open:?} inside a package: the new version would land in its private folder");
            // Later on the card put this version off (issue 2076): it waits for the Restart button
            assert!(!applies_update_at_start(open, false, Some("1.2.2"), Some("1.2.2")), "{open:?} put off with Later");
            // a newer version than the one put off was never dismissed
            assert!(applies_update_at_start(open, false, Some("1.2.3"), Some("1.2.2")), "{open:?} newer than the dismissed one");
        }
        for side in ["--pick", "--dock", "--shell", "--quick-search", "--no-window", "--update-splash", "--bar-preview", "--shell-probe", "--veloapp-updated", "--veloapp-obsolete", "--open-with-folder"] {
            assert!(!applies_update_at_start(Some(side), false, Some("1.2.2"), None), "{side}");
        }
    }
}

#[cfg(test)]
mod important_tests {
    use super::{IMPORTANT_MARK, any_important, version_parts};

    #[test]
    fn versions_are_read_as_numbers() {
        assert_eq!(version_parts("v0.8.7"), Some((0, 8, 7)));
        assert_eq!(version_parts("0.10.0-beta.2"), Some((0, 10, 0)));
        assert_eq!(version_parts("0.8"), None);
        assert!(version_parts("0.10.0") > version_parts("0.9.12"), "numbers, not text");
    }

    #[test]
    fn an_update_is_important_when_a_release_on_the_way_is_marked() {
        let notes = |important: bool| if important { format!("## Fixed\n{IMPORTANT_MARK}\n- the dock") } else { "## Fixed\n- a typo".to_string() };
        let rel = |tag: &str, imp: bool| (tag.to_string(), notes(imp));
        let list = vec![rel("v0.8.9", false), rel("v0.8.8", false), rel("v0.8.7", true), rel("v0.8.6", false)];
        assert!(any_important(&list, "0.8.6", "0.8.9"), "0.8.7 is on the way from 0.8.6 to 0.8.9");
        assert!(any_important(&list, "0.8.6", "0.8.7"));
        assert!(!any_important(&list, "0.8.7", "0.8.9"), "already past the important one");
        assert!(!any_important(&list, "0.8.5", "0.8.6"), "the important one is after the target");
        assert!(!any_important(&[rel("v0.8.7", false)], "0.8.6", "0.8.7"));
        assert!(!any_important(&list, "x", "0.8.9"), "an unreadable version: ordinary");
    }
}

#[cfg(test)]
mod waiting_tests {
    use super::newer_than_waiting;

    /// A release that came out after an update was downloaded replaces it; the same or an older one does not (the user, 2026-12-08).
    #[test]
    fn a_newer_release_replaces_the_update_that_waits_for_the_restart() {
        assert!(newer_than_waiting("1.1.6", "1.1.5"));
        assert!(newer_than_waiting("1.2.0", "1.1.9"));
        assert!(newer_than_waiting("2.0.0", "1.10.3"));
        assert!(!newer_than_waiting("1.1.5", "1.1.5"));
        assert!(!newer_than_waiting("1.1.4", "1.1.5"));
        // a release beats its own pre-release, and pre-releases go by their numbers
        assert!(newer_than_waiting("1.1.5", "1.1.5-beta.1"));
        assert!(!newer_than_waiting("1.1.5-beta.1", "1.1.5"));
        assert!(newer_than_waiting("1.1.5-beta.2", "1.1.5-beta.1"));
        assert!(newer_than_waiting("1.1.6-beta.1", "1.1.5"));
        // the local packages' names ("-local.N") and a leading v
        assert!(newer_than_waiting("v1.1.6", "1.1.5-local.4"));
        assert!(!newer_than_waiting("1.1.5-local.3", "1.1.5-local.4"));
    }

    #[test]
    fn c1_rejects_untrusted_download_url_from_release_json() {
        let evil = r#"{
            "tag_name": "v9.9.9",
            "draft": false,
            "assets": [{
                "name": "AeroFiles-Setup-x64.exe",
                "browser_download_url": "https://evil.example/AeroFiles-Setup-x64.exe"
            }]
        }"#;
        assert!(
            super::parse_latest_github_release_for(evil, true).is_none(),
            "el actualizador debe rechazar URLs de descarga que no pertenezcan al repo oficial de GitHub"
        );
        let http_downgrade = r#"{
            "tag_name": "v9.9.9",
            "draft": false,
            "assets": [{
                "name": "AeroFiles-Setup-x64.exe",
                "browser_download_url": "http://github.com/Isaac503WT/AeroFiles/releases/download/v9.9.9/AeroFiles-Setup-x64.exe"
            }]
        }"#;
        assert!(
            super::parse_latest_github_release_for(http_downgrade, true).is_none(),
            "el actualizador debe rechazar URLs HTTP sin TLS"
        );
    }

    #[test]
    fn c1_signed_update_policy_ed25519_antidowngrade_and_github_redirects() {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        use super::{
            UPDATE_SIGNING_PUBLIC_KEY_HEX, is_allowed_download_redirect_url,
            is_trusted_initial_release_url, sha256_file, verify_update_payload,
        };

        // Configured public key is valid; missing key fails closed.
        assert!(super::resolve_signing_pubkey(UPDATE_SIGNING_PUBLIC_KEY_HEX).is_ok());
        assert!(super::resolve_signing_pubkey(None).is_err());
        assert!(super::resolve_signing_pubkey(Some("not-hex")).is_err());

        // URL & redirect allowlist checks.
        assert!(is_trusted_initial_release_url(
            "https://github.com/Isaac503WT/AeroFiles/releases/download/v0.7.0/AeroFiles-Setup-x64.exe"
        ));
        assert!(!is_trusted_initial_release_url(
            "http://github.com/Isaac503WT/AeroFiles/releases/download/v0.7.0/AeroFiles-Setup-x64.exe"
        ));
        assert!(!is_trusted_initial_release_url(
            "https://github.com/OtherOwner/AeroFiles/releases/download/v0.7.0/AeroFiles-Setup-x64.exe"
        ));
        assert!(!is_trusted_initial_release_url(
            "https://github.com@evil.example/Isaac503WT/AeroFiles/releases/download/v0.7.0/AeroFiles-Setup-x64.exe"
        ));
        assert!(!is_trusted_initial_release_url(
            "https://github.com/Isaac503WT/AeroFiles/releases/download/../../evil/setup.exe"
        ));

        assert!(is_allowed_download_redirect_url("https://objects.githubusercontent.com/github-production-release-asset/abc"));
        assert!(is_allowed_download_redirect_url("https://release-assets.githubusercontent.com/asset/123"));
        assert!(is_allowed_download_redirect_url("https://github-releases.githubusercontent.com/asset/123"));
        assert!(!is_allowed_download_redirect_url("http://objects.githubusercontent.com/asset/123"));
        assert!(!is_allowed_download_redirect_url("https://objects.githubusercontent.com.evil.example/asset"));
        assert!(!is_allowed_download_redirect_url("https://evil.example/setup.exe"));

        // Ephemeral test-only Ed25519 keypair (never committed as a real signing key).
        let kp = Ed25519KeyPair::from_seed_unchecked(&[0x42u8; 32]).unwrap();
        let mut pubkey = [0u8; 32];
        pubkey.copy_from_slice(kp.public_key().as_ref());
        let wrong_kp = Ed25519KeyPair::from_seed_unchecked(&[0x99u8; 32]).unwrap();
        let mut wrong_pubkey = [0u8; 32];
        wrong_pubkey.copy_from_slice(wrong_kp.public_key().as_ref());

        let dir = std::env::temp_dir().join(format!("aerofiles-c1-sig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let write_pkg = |name: &str, bytes: &[u8]| {
            let p = dir.join(name);
            std::fs::write(&p, bytes).unwrap();
            p
        };

        // 1. Valid newer release passes.
        let pkg = write_pkg("valid.exe", b"authentic-installer-bytes");
        let hash = sha256_file(&pkg).unwrap();
        let manifest = format!("# version: 0.7.0\n{hash}  AeroFiles-Setup-x64.exe\n");
        let sig = kp.sign(manifest.as_bytes());
        assert_eq!(
            verify_update_payload(manifest.as_bytes(), sig.as_ref(), &pubkey, "0.6.0", "AeroFiles-Setup-x64.exe", &pkg).unwrap(),
            hash
        );

        // 2. Tampered manifest fails and deletes downloaded file.
        let pkg_t = write_pkg("tampered_manifest.exe", b"authentic-installer-bytes");
        let bad_manifest = format!("# version: 0.7.1\n{hash}  AeroFiles-Setup-x64.exe\n");
        assert!(verify_update_payload(bad_manifest.as_bytes(), sig.as_ref(), &pubkey, "0.6.0", "AeroFiles-Setup-x64.exe", &pkg_t).is_err());
        assert!(!pkg_t.exists());

        // 3. Wrong public key fails and deletes file.
        let pkg_k = write_pkg("wrong_key.exe", b"authentic-installer-bytes");
        assert!(verify_update_payload(manifest.as_bytes(), sig.as_ref(), &wrong_pubkey, "0.6.0", "AeroFiles-Setup-x64.exe", &pkg_k).is_err());
        assert!(!pkg_k.exists());

        // 4. Equal or older signed version rejected (anti-downgrade) and deletes file.
        for old_ver in ["0.6.0", "0.5.9"] {
            let pkg_d = write_pkg(&format!("downgrade_{old_ver}.exe"), b"authentic-installer-bytes");
            let m_old = format!("# version: {old_ver}\n{hash}  AeroFiles-Setup-x64.exe\n");
            let s_old = kp.sign(m_old.as_bytes());
            assert!(verify_update_payload(m_old.as_bytes(), s_old.as_ref(), &pubkey, "0.6.0", "AeroFiles-Setup-x64.exe", &pkg_d).is_err());
            assert!(!pkg_d.exists());
        }

        // 5. Tampered binary (SHA-256 mismatch) fails and deletes file.
        let pkg_b = write_pkg("tampered_bin.exe", b"evil-modified-bytes");
        assert!(verify_update_payload(manifest.as_bytes(), sig.as_ref(), &pubkey, "0.6.0", "AeroFiles-Setup-x64.exe", &pkg_b).is_err());
        assert!(!pkg_b.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn m5_github_api_agent_builds_with_platform_verifier() {
        let _agent = super::github_api_agent(std::time::Duration::from_secs(5));
    }
}
