//! AeroSpaces: Arc/Zen-inspired named workspaces for AeroFiles.
//!
//! Each space stores a name, a subtle accent color tag, and a list of tabs (each with a primary
//! folder path and an optional secondary dual-pane path). Stored separately in
//! `<settings_dir>/aerospaces.json` so `settings.toml` stays completely untouched.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

/// A single tab saved inside an AeroSpace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceTab {
    pub left: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<String>,
}

/// A named AeroSpace workspace (with optional Aero Focus theme/view overrides).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AeroSpace {
    pub id: String,
    pub name: String,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default)]
    pub tabs: Vec<SpaceTab>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
}

fn default_color() -> String {
    "#38BDF8".to_string()
}

/// Preset accent colors for AeroSpaces.
pub const SPACE_COLORS: &[&str] = &[
    "#38BDF8", // Aero cyan
    "#60A5FA", // Sky blue
    "#A78BFA", // Violet
    "#34D399", // Emerald
    "#FBBF24", // Amber
    "#FB7185", // Rose
];

/// On-disk container for all AeroSpaces.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceStore {
    #[serde(default)]
    pub active_id: Option<String>,
    #[serde(default)]
    pub spaces: Vec<AeroSpace>,
}

static STORE: OnceLock<Mutex<Option<SpaceStore>>> = OnceLock::new();

/// Path to `aerospaces.json` inside the active AeroFiles settings folder.
pub fn store_path() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join("aerospaces.json"))
}

/// Strictly parse a [`SpaceStore`] from JSON text (tolerates an optional UTF-8 BOM).
pub fn parse_strict(txt: &str) -> Result<SpaceStore, String> {
    serde_json::from_str::<SpaceStore>(txt.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
}

/// Drops the in-memory AeroSpaces cache so the next access reloads `aerospaces.json` from disk.
pub fn invalidate_cache() {
    if let Some(cell) = STORE.get() {
        let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
        *guard = None;
    }
}

/// Load a [`SpaceStore`] from an explicit file path (tolerates an optional UTF-8 BOM).
pub fn load_from(path: &Path) -> SpaceStore {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|txt| parse_strict(&txt).ok())
        .unwrap_or_default()
}

/// Persist a [`SpaceStore`] to an explicit file path atomically.
pub fn save_to(path: &Path, store: &SpaceStore) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(store)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    crate::rules::write_atomic(path, json.as_bytes())
}

fn with_store<R>(f: impl FnOnce(&mut SpaceStore) -> R) -> R {
    let cell = STORE.get_or_init(|| Mutex::new(None));
    let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let loaded = store_path().map(|p| load_from(&p)).unwrap_or_default();
        *guard = Some(loaded);
    }
    f(guard.as_mut().expect("store initialized"))
}

fn persist_now(store: &SpaceStore) {
    if let Some(path) = store_path() {
        let _ = save_to(&path, store);
    }
}

/// Return a snapshot of all saved AeroSpaces and the active space id.
pub fn snapshot() -> (Option<String>, Vec<AeroSpace>) {
    with_store(|s| (s.active_id.clone(), s.spaces.clone()))
}

/// Generate a unique slug id from a space name.
pub fn make_id(name: &str, existing: &[AeroSpace]) -> String {
    let base: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let base = if base.is_empty() { "space".to_string() } else { base };
    if existing.iter().all(|s| s.id != base) {
        return base;
    }
    for n in 2..=999 {
        let cand = format!("{base}-{n}");
        if existing.iter().all(|s| s.id != cand) {
            return cand;
        }
    }
    format!("{base}-new")
}

/// Save (or add) an AeroSpace from the given tab snapshots.
pub fn save_new(name: String, tabs: Vec<SpaceTab>) -> AeroSpace {
    with_store(|s| {
        let id = make_id(&name, &s.spaces);
        let color = SPACE_COLORS[s.spaces.len() % SPACE_COLORS.len()].to_string();
        let space = AeroSpace {
            id: id.clone(),
            name: name.trim().to_string(),
            color,
            tabs,
            theme: None,
            view: None,
        };
        s.spaces.push(space.clone());
        s.active_id = Some(id);
        persist_now(s);
        space
    })
}

/// Replace an existing space's tabs with a new snapshot.
pub fn update_tabs(id: &str, tabs: Vec<SpaceTab>) {
    with_store(|s| {
        if let Some(sp) = s.spaces.iter_mut().find(|sp| sp.id == id) {
            sp.tabs = tabs;
            s.active_id = Some(id.to_string());
            persist_now(s);
        }
    });
}

/// Mark a space as active and return its saved tabs.
pub fn activate(id: &str) -> Option<Vec<SpaceTab>> {
    with_store(|s| {
        let tabs = s.spaces.iter().find(|sp| sp.id == id)?.tabs.clone();
        s.active_id = Some(id.to_string());
        persist_now(s);
        Some(tabs)
    })
}

/// Update the preferred Aero theme for a space (Aero Focus).
pub fn set_theme(id: &str, theme: Option<String>) {
    with_store(|s| {
        if let Some(sp) = s.spaces.iter_mut().find(|sp| sp.id == id) {
            sp.theme = theme.filter(|t| !t.trim().is_empty());
            persist_now(s);
        }
    });
}

/// Read the preferred Aero theme stored on a space, if any.
pub fn theme_of(id: &str) -> Option<String> {
    with_store(|s| s.spaces.iter().find(|sp| sp.id == id).and_then(|sp| sp.theme.clone()))
}

/// Remove a saved space by id.
pub fn delete(id: &str) {
    with_store(|s| {
        s.spaces.retain(|sp| sp.id != id);
        if s.active_id.as_deref() == Some(id) {
            s.active_id = None;
        }
        persist_now(s);
    });
}

/// Rename a saved space by id.
pub fn rename(id: &str, new_name: String) {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return;
    }
    with_store(|s| {
        if let Some(sp) = s.spaces.iter_mut().find(|sp| sp.id == id) {
            sp.name = trimmed.to_string();
            persist_now(s);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{AeroSpace, SpaceStore, SpaceTab, load_from, make_id, save_to};

    #[test]
    fn round_trips_aerospaces_json() {
        let dir = std::env::temp_dir().join(format!("aerofiles-spaces-test-{}", std::process::id()));
        let path = dir.join("aerospaces.json");
        let store = SpaceStore {
            active_id: Some("dev".to_string()),
            spaces: vec![AeroSpace {
                id: "dev".to_string(),
                name: "Desarrollo".to_string(),
                color: "#38BDF8".to_string(),
                tabs: vec![SpaceTab {
                    left: r"D:\Explorador Rust\AeroFiles-src".to_string(),
                    right: Some(r"D:\Explorador Rust\AeroFiles".to_string()),
                }],
                theme: Some("Aero OLED".to_string()),
                view: None,
            }],
        };
        save_to(&path, &store).expect("save aerospaces");
        let loaded = load_from(&path);
        assert_eq!(loaded, store);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn generates_unique_space_ids() {
        let existing = vec![AeroSpace {
            id: "trabajo".to_string(),
            name: "Trabajo".to_string(),
            color: "#38BDF8".to_string(),
            tabs: vec![],
            theme: None,
            view: None,
        }];
        assert_eq!(make_id("Trabajo", &existing), "trabajo-2");
        assert_eq!(make_id("  Proyecto Rust!  ", &existing), "proyecto-rust");
        assert_eq!(make_id("!!!", &existing), "space");
    }

    #[test]
    fn loads_aerospaces_json_with_utf8_bom() {
        let dir = std::env::temp_dir().join(format!("aerofiles-spaces-bom-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("aerospaces.json");
        let bom_json = "\u{feff}{\"active_id\":\"dev\",\"spaces\":[{\"id\":\"dev\",\"name\":\"Desarrollo\",\"color\":\"#38BDF8\",\"tabs\":[]}]}";
        std::fs::write(&path, bom_json).expect("write bom json");
        let loaded = load_from(&path);
        assert_eq!(loaded.active_id.as_deref(), Some("dev"));
        assert_eq!(loaded.spaces.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
