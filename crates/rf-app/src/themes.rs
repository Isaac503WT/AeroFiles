//! Theme folders: colours and icons of the user's own (issues 93 and 94: "a theme folder that loads colors and icons" as the first
//! step towards themes and icon packs).
//!
//! A theme is a folder in `<settings folder>\themes\` (Settings > Appearance > Theme folder picks one):
//! * `theme.toml`: optional font family and text size at the top level, and colours over the built-in palette, in a `[dark]` and a `[light]` table (one is enough), each key a colour of the
//!   palette (`accent`, `text`, `window_bg` ...: [`COLOR_KEYS`]) and each value `#RRGGBB` or `#RRGGBBAA`;
//! * `fonts/`: optional TrueType or OpenType faces of the selected family.
//! * `icons\`: pictures (`.png`, `.svg` or `.ico`) for folders (`folder`), for file types by extension (`pdf`, `zip` ...) and for
//!   every other file (`file`). A program's own icon (an .exe's, a shortcut's) stays unless the theme has a picture for exactly
//!   its extension.
//!
//! Read when the setting changes; a theme that cannot be read is no theme (and says why in the log). `docs/themes.md` has an
//! example.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use gpui_kit::Hsla;

use crate::theme::Palette;

mod fonts;
pub use fonts::{personal_fonts, prepare_font};

/// The palette's colours a theme may set, by their names in `theme.toml`.
pub const COLOR_KEYS: &[&str] = &[
    "window_bg", "titlebar_bg", "sidebar_bg", "content_bg", "card_bg", "bar_bg", "tile_bg", "tile_hover", "border", "divider", "text",
    "text_secondary", "text_tertiary", "accent", "accent_text", "hover", "pressed", "selection", "selection_border", "tab_active",
    "danger",
];

/// Official AeroFiles built-in theme names (embedded from `themes/aero*`).
pub const BUILTIN_AERO: &str = "Aero";
pub const BUILTIN_AERO_OLED: &str = "Aero OLED";
pub const BUILTIN_AERO_SUNSET: &str = "Aero Sunset";

struct BuiltinThemeDef {
    name: &'static str,
    slug: &'static str,
    toml: &'static str,
    /// Optional `(top, bottom, flap_highlight, rim_highlight)` hex colors to tint `folder.svg`.
    folder_tint: Option<(&'static str, &'static str, &'static str, &'static str)>,
}

const BUILTIN_AERO_THEMES: &[BuiltinThemeDef] = &[
    BuiltinThemeDef { name: BUILTIN_AERO, slug: "aero", toml: include_str!("../../../themes/aero/theme.toml"), folder_tint: None },
    BuiltinThemeDef { name: BUILTIN_AERO_OLED, slug: "aero-oled", toml: include_str!("../../../themes/aero-oled/theme.toml"), folder_tint: None },
    BuiltinThemeDef { name: BUILTIN_AERO_SUNSET, slug: "aero-sunset", toml: include_str!("../../../themes/aero-sunset/theme.toml"), folder_tint: Some(("#FB7185", "#BE123C", "#FECDD3", "#FFE4E6")) },
    BuiltinThemeDef { name: "Aero Amber", slug: "aero-amber", toml: include_str!("../../../themes/aero-amber/theme.toml"), folder_tint: Some(("#FACC15", "#D97706", "#FEF08A", "#FEF9C3")) },
    BuiltinThemeDef { name: "Aero Crimson", slug: "aero-crimson", toml: include_str!("../../../themes/aero-crimson/theme.toml"), folder_tint: Some(("#FB7185", "#BE123C", "#FECDD3", "#FFE4E6")) },
    BuiltinThemeDef { name: "Aero Coral", slug: "aero-coral", toml: include_str!("../../../themes/aero-coral/theme.toml"), folder_tint: Some(("#FB923C", "#C2410C", "#FED7AA", "#FFEDD5")) },
    BuiltinThemeDef { name: "Aero Emerald", slug: "aero-emerald", toml: include_str!("../../../themes/aero-emerald/theme.toml"), folder_tint: Some(("#34D399", "#047857", "#A7F3D0", "#D1FAE5")) },
    BuiltinThemeDef { name: "Aero Mint", slug: "aero-mint", toml: include_str!("../../../themes/aero-mint/theme.toml"), folder_tint: Some(("#2DD4BF", "#0F766E", "#99F6E4", "#CCFBF1")) },
    BuiltinThemeDef { name: "Aero Cyan", slug: "aero-cyan", toml: include_str!("../../../themes/aero-cyan/theme.toml"), folder_tint: Some(("#22D3EE", "#0E7490", "#A5F3FC", "#CFFAFE")) },
    BuiltinThemeDef { name: "Aero Ocean", slug: "aero-ocean", toml: include_str!("../../../themes/aero-ocean/theme.toml"), folder_tint: Some(("#60A5FA", "#1D4ED8", "#BFDBFE", "#DBEAFE")) },
    BuiltinThemeDef { name: "Aero Indigo", slug: "aero-indigo", toml: include_str!("../../../themes/aero-indigo/theme.toml"), folder_tint: Some(("#818CF8", "#4338CA", "#C7D2FE", "#E0E7FF")) },
    BuiltinThemeDef { name: "Aero Violet", slug: "aero-violet", toml: include_str!("../../../themes/aero-violet/theme.toml"), folder_tint: Some(("#A78BFA", "#6D28D9", "#DDD6FE", "#EDE9FE")) },
    BuiltinThemeDef { name: "Aero Rose", slug: "aero-rose", toml: include_str!("../../../themes/aero-rose/theme.toml"), folder_tint: Some(("#E879F9", "#A21CAF", "#F5D0FE", "#FAE8FF")) },
    BuiltinThemeDef { name: "Aero Slate", slug: "aero-slate", toml: include_str!("../../../themes/aero-slate/theme.toml"), folder_tint: Some(("#94A3B8", "#475569", "#E2E8F0", "#F1F5F9")) },
    BuiltinThemeDef { name: "Aero OLED Gold", slug: "aero-oled-gold", toml: include_str!("../../../themes/aero-oled-gold/theme.toml"), folder_tint: Some(("#FACC15", "#CA8A04", "#FEF08A", "#FEF9C3")) },
];

pub fn is_builtin_aero(name: &str) -> bool {
    BUILTIN_AERO_THEMES.iter().any(|t| t.name == name)
}

/// Validates all embedded Aero themes and SVG icons without writing to disk or starting GPU/UI.
/// Returns the number of validated themes on success.
pub fn validate_builtins() -> Result<usize, String> {
    if BUILTIN_AERO_THEMES.is_empty() {
        return Err("no built-in Aero themes registered".to_string());
    }
    for def in BUILTIN_AERO_THEMES {
        let parsed = parse(def.toml).map_err(|e| format!("theme '{}' failed to parse: {e}", def.name))?;
        if parsed.dark.len() != COLOR_KEYS.len() {
            return Err(format!("theme '{}' dark palette has {} keys, expected {}", def.name, parsed.dark.len(), COLOR_KEYS.len()));
        }
        if parsed.light.len() != COLOR_KEYS.len() {
            return Err(format!("theme '{}' light palette has {} keys, expected {}", def.name, parsed.light.len(), COLOR_KEYS.len()));
        }
    }
    if BUILTIN_AERO_ICONS.len() < 19 {
        return Err(format!("expected >= 19 built-in Aero icons, found {}", BUILTIN_AERO_ICONS.len()));
    }
    for &(stem, svg) in BUILTIN_AERO_ICONS {
        if !svg.contains("<svg") {
            return Err(format!("built-in icon '{stem}' is not valid SVG"));
        }
    }
    for &(alias, target) in BUILTIN_AERO_ICON_ALIASES {
        if !BUILTIN_AERO_ICONS.iter().any(|(s, _)| *s == target) {
            return Err(format!("icon alias '{alias}' points to missing icon '{target}'"));
        }
    }
    Ok(BUILTIN_AERO_THEMES.len())
}

/// Returns cached `(name, dark_bg_hex, accent_hex)` for every built-in Aero theme (for the visual swatch picker).
pub fn builtin_swatches() -> &'static [(&'static str, u32, u32)] {
    use std::sync::OnceLock;
    static CACHE: OnceLock<Vec<(&'static str, u32, u32)>> = OnceLock::new();
    CACHE.get_or_init(|| {
        fn pick_hex(toml: &str, key: &str, fallback: u32) -> u32 {
            let mut in_dark = false;
            for line in toml.lines() {
                let trimmed = line.trim();
                if trimmed == "[dark]" {
                    in_dark = true;
                    continue;
                }
                if trimmed.starts_with('[') {
                    in_dark = false;
                    continue;
                }
                if in_dark && let Some(rest) = trimmed.strip_prefix(key) {
                    if let Some(val) = rest.trim().strip_prefix('=').map(str::trim) {
                        let h = val.trim_matches('"').trim_start_matches('#');
                        if h.len() >= 6 && let Ok(v) = u32::from_str_radix(&h[..6], 16) {
                            return v;
                        }
                    }
                }
            }
            fallback
        }
        BUILTIN_AERO_THEMES
            .iter()
            .map(|t| (t.name, pick_hex(t.toml, "window_bg", 0x0F172A), pick_hex(t.toml, "accent", 0x38BDF8)))
            .collect()
    })
}

const BUILTIN_AERO_ICONS: &[(&str, &str)] = &[
    ("folder", include_str!("../../../themes/aero/icons/folder.svg")),
    ("folder-code", include_str!("../../../themes/aero/icons/folder-code.svg")),
    ("folder-downloads", include_str!("../../../themes/aero/icons/folder-downloads.svg")),
    ("folder-docs", include_str!("../../../themes/aero/icons/folder-docs.svg")),
    ("folder-media", include_str!("../../../themes/aero/icons/folder-media.svg")),
    ("folder-git", include_str!("../../../themes/aero/icons/folder-git.svg")),
    ("file", include_str!("../../../themes/aero/icons/file.svg")),
    ("pdf", include_str!("../../../themes/aero/icons/pdf.svg")),
    ("zip", include_str!("../../../themes/aero/icons/zip.svg")),
    ("md", include_str!("../../../themes/aero/icons/md.svg")),
    ("rs", include_str!("../../../themes/aero/icons/rs.svg")),
    ("json", include_str!("../../../themes/aero/icons/json.svg")),
    ("toml", include_str!("../../../themes/aero/icons/toml.svg")),
    ("js", include_str!("../../../themes/aero/icons/js.svg")),
    ("py", include_str!("../../../themes/aero/icons/py.svg")),
    ("png", include_str!("../../../themes/aero/icons/png.svg")),
    ("mp3", include_str!("../../../themes/aero/icons/mp3.svg")),
    ("mp4", include_str!("../../../themes/aero/icons/mp4.svg")),
    ("exe", include_str!("../../../themes/aero/icons/exe.svg")),
];

/// Map well-known folder names to semantic Aero icon keys.
pub fn folder_icon_key(name: &str) -> Option<&'static str> {
    match name.trim().to_lowercase().as_str() {
        ".git" | ".github" => Some("folder-git"),
        "src" | "crates" | "node_modules" | "packages" | "lib" | "scripts" | "tools" => Some("folder-code"),
        "descargas" | "downloads" => Some("folder-downloads"),
        "docs" | "documentos" | "documents" => Some("folder-docs"),
        "imágenes" | "imagenes" | "pictures" | "música" | "musica" | "music" | "vídeos" | "videos" | "media" | "assets" => Some("folder-media"),
        _ => None,
    }
}

const BUILTIN_AERO_ICON_ALIASES: &[(&str, &str)] = &[
    ("rar", "zip"), ("7z", "zip"), ("tar", "zip"), ("gz", "zip"),
    ("jpg", "png"), ("jpeg", "png"), ("webp", "png"), ("svg", "png"), ("gif", "png"),
    ("wav", "mp3"), ("flac", "mp3"), ("ogg", "mp3"),
    ("mkv", "mp4"), ("mov", "mp4"), ("webm", "mp4"), ("avi", "mp4"),
    ("ts", "js"), ("tsx", "js"), ("jsx", "js"),
];

fn builtin_aero_icons_map(def: &BuiltinThemeDef) -> HashMap<String, PathBuf> {
    let mut map = HashMap::new();
    let Some(base) = dir().map(|d| d.join(".aero-icons")) else {
        return map;
    };
    let _ = std::fs::create_dir_all(&base);
    for &(stem, svg) in BUILTIN_AERO_ICONS {
        let p = base.join(format!("{stem}.svg"));
        let needs_write = std::fs::read_to_string(&p).ok().as_deref() != Some(svg);
        if needs_write {
            let _ = std::fs::write(&p, svg);
        }
        if p.is_file() {
            map.insert(stem.to_string(), p);
        }
    }
    if let Some((f1, f2, fhi, fhl)) = def.folder_tint {
        if let Some((_, folder_svg)) = BUILTIN_AERO_ICONS.iter().find(|(s, _)| *s == "folder") {
            let tinted = folder_svg
                .replace("#38BDF8", f1)
                .replace("#0EA5E9", f1)
                .replace("#0284C7", f2)
                .replace("#1D4ED8", f2)
                .replace("#7DD3FC", fhi)
                .replace("#E0F2FE", fhl);
            let tint_dir = base.join(def.slug);
            let _ = std::fs::create_dir_all(&tint_dir);
            let tp = tint_dir.join("folder.svg");
            if std::fs::read_to_string(&tp).ok().as_deref() != Some(tinted.as_str()) {
                let _ = std::fs::write(&tp, &tinted);
            }
            if tp.is_file() {
                map.insert("folder".to_string(), tp);
            }
        }
    }
    for &(alias, target) in BUILTIN_AERO_ICON_ALIASES {
        if let Some(path) = map.get(target).cloned() {
            map.insert(alias.to_string(), path);
        }
    }
    map
}

fn builtin_theme(name: &str) -> Option<Theme> {
    let def = BUILTIN_AERO_THEMES.iter().find(|t| t.name == name)?;
    let parsed = parse(def.toml).ok()?;
    let icons = builtin_aero_icons_map(def);
    Some(Theme { name: name.to_string(), icons, ..parsed })
}

const ICON_EXTS: &[&str] = &["png", "svg", "ico"];

#[derive(Default, Debug)]
pub struct Theme {
    pub name: String,
    dark: Vec<(String, Hsla)>,
    light: Vec<(String, Hsla)>,
    font: Option<String>,
    text_percent: Option<u16>,
    font_started: std::sync::OnceLock<()>,
    resolved_font: std::sync::OnceLock<Option<String>>,
    /// "folder", "file" or an extension (lower case) -> its picture.
    icons: HashMap<String, PathBuf>,
}

static CURRENT: RwLock<Option<Arc<Theme>>> = RwLock::new(None);

/// `<settings folder>\themes`.
pub fn dir() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join("themes"))
}

/// Import a user `.toml` theme file into `<settings folder>\themes\<stem>\theme.toml`.
pub fn import_theme_toml(src: &Path) -> Result<String, String> {
    if !src.is_file() {
        return Err("El archivo no existe.".to_string());
    }
    let content = std::fs::read_to_string(src).map_err(|e| e.to_string())?;
    parse(&content).map_err(|_| "El archivo theme.toml no tiene formato válido.".to_string())?;
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("theme"))
        .or_else(|| src.parent().and_then(|p| p.file_name()).and_then(|s| s.to_str()))
        .unwrap_or("Tema Importado")
        .to_string();
    let Some(root) = dir() else {
        return Err("No se encontró la carpeta de temas.".to_string());
    };
    let target_dir = root.join(&stem);
    std::fs::create_dir_all(&target_dir).map_err(|e| e.to_string())?;
    std::fs::write(target_dir.join("theme.toml"), content).map_err(|e| e.to_string())?;
    Ok(stem)
}

/// The theme folders there, by name (with the built-in Aero themes always listed first).
pub fn list() -> Vec<String> {
    let mut v: Vec<String> = BUILTIN_AERO_THEMES.iter().map(|t| t.name.to_string()).collect();
    if let Some(d) = dir() {
        let mut disk: Vec<String> = std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            // (a store install unpacks into `.<id>.<pid>.install` first: one left by a crash is not a theme)
            .filter(|n| !n.starts_with('.') && !is_builtin_aero(n))
            .collect();
        disk.sort_by_key(|s| s.to_lowercase());
        v.extend(disk);
    }
    v
}

/// The theme in use (`""`: none). Called when the settings change.
pub fn set(name: &str) {
    let now = CURRENT.read().ok().and_then(|c| c.as_ref().map(|t| t.name.clone())).unwrap_or_default();
    if now == name && !name.is_empty() {
        return;
    }
    let theme = if let Some(builtin) = builtin_theme(name) {
        Some(Arc::new(builtin))
    } else {
        // a theme is a folder IN the themes folder: one name, no way out of it or onto another drive or server (a private security report:
        // an imported settings file named "\\host\share" and the theme was read from there)
        let one_name = !name.is_empty() && !name.contains(['/', '\\', ':']) && name != "." && name != "..";
        one_name.then(|| dir().map(|d| load(&d.join(name), name))).flatten().map(Arc::new)
    };
    if let Ok(mut c) = CURRENT.write() {
        *c = theme;
    }
}

fn current() -> Option<Arc<Theme>> {
    CURRENT.read().ok()?.clone()
}

/// Resolve once per loaded theme, not on every settings change.
pub fn font() -> Option<String> {
    current()?.resolved_font.get()?.clone()
}

fn match_family(family: &str, names: Vec<String>) -> Option<String> {
    names.into_iter().find(|name| name.eq_ignore_ascii_case(family))
}

pub fn text_percent() -> Option<u16> {
    current()?.text_percent
}

/// Reads a theme folder. Colours that cannot be read are left out and logged.
pub fn load(folder: &Path, name: &str) -> Theme {
    let mut t = Theme { name: name.to_string(), ..Default::default() };
    let file = folder.join("theme.toml");
    match std::fs::read(&file) {
        Ok(bytes) => match toml_text(&bytes) {
            Some(text) => match parse(&text) {
                Ok(parsed) => t = Theme { name: t.name, ..parsed },
                Err(e) => log::warn!("theme {name}: theme.toml: {e}"),
            },
            None => log::warn!("theme {name}: theme.toml is not UTF-8 or UTF-16 text; its colours are not used"),
        },
        // (a theme of icons only has no theme.toml)
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => log::warn!("theme {name}: theme.toml: {e}"),
    }
    for e in std::fs::read_dir(folder.join("icons")).into_iter().flatten().flatten() {
        let p = e.path();
        let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()) else { continue };
        if ICON_EXTS.contains(&ext.as_str()) {
            // (one picture per name: an .svg is preferred, then a .png)
            let better = |old: &PathBuf| rank(&ext) < rank(&old.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default());
            if t.icons.get(&stem).is_none_or(better) {
                t.icons.insert(stem, p);
            }
        }
    }
    // what was found, in the log, so that a theme that "does nothing" says why (issue 997: "Nothing is written to rustyfiles.log")
    log::info!(target: "rustyfiles::start", "theme {name}: {} dark and {} light colours, {} icons", t.dark.len(), t.light.len(), t.icons.len());
    t
}

/// The text of a theme file: UTF-8, or UTF-16 with its byte order mark, which Windows PowerShell's `>` writes. A byte order mark
/// is dropped. Issue 997: a theme.toml written that way was read as no file at all, without a word in the log. Pure.
pub(crate) fn toml_text(bytes: &[u8]) -> Option<String> {
    let units = |be: bool| bytes[2..].chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect::<Vec<u16>>();
    match bytes {
        [0xFF, 0xFE, ..] => String::from_utf16(&units(false)).ok(),
        [0xFE, 0xFF, ..] => String::from_utf16(&units(true)).ok(),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).ok(),
        _ => String::from_utf8(bytes.to_vec()).ok(),
    }
}

fn rank(ext: &str) -> usize {
    ICON_EXTS.iter().position(|e| *e == ext).map_or(usize::MAX, |i| [1, 0, 2][i])
}

impl Theme {
    #[cfg(test)]
    pub fn has_both_palettes(&self) -> bool {
        !self.dark.is_empty() && !self.light.is_empty()
    }

    #[cfg(test)]
    pub fn has_overrides(&self) -> bool {
        !self.dark.is_empty() || !self.light.is_empty() || self.font.is_some() || self.text_percent.is_some()
    }
}

/// Invalid overrides are independent: keep the rest of the theme.
pub fn parse(text: &str) -> Result<Theme, String> {
    let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    let part = |key: &str| -> Vec<(String, Hsla)> {
        let Some(toml::Value::Table(t)) = table.get(key) else { return Vec::new() };
        t.iter()
            .filter(|(k, _)| {
                let known = COLOR_KEYS.contains(&k.as_str());
                if !known {
                    log::warn!("theme: {key}.{k} is no colour key of the palette (docs/themes.md lists them)");
                }
                known
            })
            .filter_map(|(k, v)| match v.as_str().and_then(parse_hex) {
                Some(c) => Some((k.clone(), c)),
                None => {
                    log::warn!("theme: {key}.{k} is no #RRGGBB colour");
                    None
                }
            })
            .collect()
    };
    let font = table.get("font").and_then(|v| {
        let name = v.as_str().map(str::trim).filter(|s| !s.is_empty() && !s.contains(char::is_control));
        if name.is_none() {
            log::warn!("theme: font must be a non-empty family name");
        }
        name.map(str::to_owned)
    });
    let text_percent = table.get("text_percent").and_then(|v| {
        let size = v.as_integer().filter(|n| (75..=125).contains(n));
        if size.is_none() {
            log::warn!("theme: text_percent must be an integer from 75 to 125");
        }
        size.map(|n| n as u16)
    });
    Ok(Theme { dark: part("dark"), light: part("light"), font, text_percent, ..Default::default() })
}

/// `#RRGGBB` or `#RRGGBBAA`. Pure.
pub fn parse_hex(s: &str) -> Option<Hsla> {
    let h = s.trim().strip_prefix('#')?;
    let v = u32::from_str_radix(h, 16).ok()?;
    match h.len() {
        6 => Some(gpui_kit::rgb(v).into()),
        8 => Some(gpui_kit::rgba(v).into()),
        _ => None,
    }
}

/// Puts the theme's colours over a palette (its dark or light set, as the palette is).
pub fn apply(p: &mut Palette) {
    let Some(t) = current() else { return };
    let set = if p.dark { &t.dark } else { &t.light };
    for (k, c) in set {
        if let Some(slot) = field(p, k) {
            *slot = *c;
        }
    }
}

fn field<'a>(p: &'a mut Palette, key: &str) -> Option<&'a mut Hsla> {
    Some(match key {
        "window_bg" => &mut p.window_bg,
        "titlebar_bg" => &mut p.titlebar_bg,
        "sidebar_bg" => &mut p.sidebar_bg,
        "content_bg" => &mut p.content_bg,
        "card_bg" => &mut p.card_bg,
        "bar_bg" => &mut p.bar_bg,
        "tile_bg" => &mut p.tile_bg,
        "tile_hover" => &mut p.tile_hover,
        "border" => &mut p.border,
        "divider" => &mut p.divider,
        "text" => &mut p.text,
        "text_secondary" => &mut p.text_secondary,
        "text_tertiary" => &mut p.text_tertiary,
        "accent" => &mut p.accent,
        "accent_text" => &mut p.accent_text,
        "hover" => &mut p.hover,
        "pressed" => &mut p.pressed,
        "selection" => &mut p.selection,
        "selection_border" => &mut p.selection_border,
        "tab_active" => &mut p.tab_active,
        "danger" => &mut p.danger,
        _ => return None,
    })
}

/// The theme's picture for an item: checks semantic folder name first when `is_dir`,
/// then extension, then generic file/folder icon.
pub fn icon_file_named(is_dir: bool, name: &str, ext: &str, own_picture: bool) -> Option<PathBuf> {
    let t = current()?;
    if is_dir {
        if let Some(key) = folder_icon_key(name) {
            if let Some(p) = t.icons.get(key) {
                return Some(p.clone());
            }
        }
    }
    pick_icon(&t.icons, is_dir, ext, own_picture)
}

/// The theme's picture for an item: a folder's, its extension's, or (for a file without a picture of its own, such as a
/// program's) the theme's picture for every file.
#[allow(dead_code)]
pub fn icon_file(is_dir: bool, ext: &str, own_picture: bool) -> Option<PathBuf> {
    let t = current()?;
    pick_icon(&t.icons, is_dir, ext, own_picture)
}

/// [`icon_file`] for a given set of pictures. Pure.
fn pick_icon(icons: &HashMap<String, PathBuf>, is_dir: bool, ext: &str, own_picture: bool) -> Option<PathBuf> {
    if is_dir {
        return icons.get("folder").cloned();
    }
    let ext = ext.to_lowercase();
    if let Some(p) = icons.get(&ext).filter(|_| !ext.is_empty()) {
        return Some(p.clone());
    }
    (!own_picture).then(|| icons.get("file").cloned()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_and_size_are_independent_of_the_palette() {
        let t = parse("font = '  Inal Sans  '\ntext_percent = 112\n[dark]\ntext = '#FFFFFF'").unwrap();
        assert_eq!(t.font.as_deref(), Some("Inal Sans"));
        assert_eq!(t.text_percent, Some(112));
        assert_eq!(t.dark.len(), 1);
        assert!(parse("font = 'Segoe UI'").unwrap().has_overrides());
        for size in [75, 100, 125] {
            let t = parse(&format!("text_percent = {size}")).unwrap();
            assert_eq!(t.text_percent, Some(size));
            assert!(t.font.is_none() && t.has_overrides());
        }
    }

    #[test]
    fn invalid_type_settings_do_not_discard_valid_overrides() {
        for size in ["74", "126", "-1", "65536", "100.5", "'112'"] {
            let t = parse(&format!("font = 'Arial'\ntext_percent = {size}")).unwrap();
            assert_eq!(t.font.as_deref(), Some("Arial"));
            assert_eq!(t.text_percent, None);
        }
        for font in ["'  '", "false", "42", r#""a\nb""#] {
            let t = parse(&format!("font = {font}\ntext_percent = 93\n[light]\ntext = '#101010'")).unwrap();
            assert!(t.font.is_none());
            assert_eq!(t.text_percent, Some(93));
            assert_eq!(t.light.len(), 1);
        }
        assert!(!parse("font = ''\ntext_percent = 0").unwrap().has_overrides());
        let plain = parse("[dark]\ntext = '#FFFFFF'").unwrap();
        assert!(plain.font.is_none() && plain.text_percent.is_none());
    }

    #[test]
    fn a_missing_theme_font_leaves_the_personal_font_in_use() {
        let names = vec![String::from("Segoe UI")];
        assert_eq!(match_family("segoe ui", names.clone()).as_deref(), Some("Segoe UI"));
        assert_eq!(match_family("Missing", names), None);
    }

    /// Issue 997: a theme.toml saved as UTF-16 (Windows PowerShell's `>`) or with a UTF-8 byte order mark is read like a plain one.
    #[test]
    fn a_theme_file_in_utf16_or_with_a_byte_order_mark_is_read() {
        let text = "[dark]
accent = \"#4CC3FF\"
";
        let mut le = vec![0xFF, 0xFE];
        le.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let mut be = vec![0xFE, 0xFF];
        be.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend(text.as_bytes());
        for bytes in [le, be, bom, text.as_bytes().to_vec()] {
            let read = toml_text(&bytes).expect("read");
            assert_eq!(read, text);
            let dark = parse(&read).unwrap().dark;
            assert_eq!(dark.len(), 1);
        }
        assert!(toml_text(&[0xC3, 0x28]).is_none(), "bytes that are no text are refused, not read as an empty file");
    }

    #[test]
    fn colours_are_read_by_the_palettes_names() {
        let Theme { dark, light, .. } = parse("[dark]\naccent = \"#88C0D0\"\nwindow_bg = \"#2E3440CC\"\nnot_a_colour = \"#FFFFFF\"\ntext = \"blue\"\n[light]\naccent = \"#5E81AC\"\n").unwrap();
        let keys: Vec<&str> = dark.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["accent", "window_bg"], "unknown keys and colours that are no #RRGGBB are left out");
        assert_eq!(light.len(), 1);
        assert!((dark[1].1.a - 0.8).abs() < 0.01, "#RRGGBBAA keeps its alpha");
        assert!(parse("[dark\n").is_err());
    }

    #[test]
    fn a_program_keeps_its_own_icon_unless_its_extension_has_a_picture() {
        let icons: HashMap<String, PathBuf> =
            [("folder", "f.svg"), ("file", "x.svg"), ("pdf", "pdf.png"), ("lnk", "lnk.svg")].into_iter().map(|(k, v)| (k.to_string(), PathBuf::from(v))).collect();
        assert_eq!(pick_icon(&icons, true, "", true), Some(PathBuf::from("f.svg")));
        assert_eq!(pick_icon(&icons, false, "PDF", false), Some(PathBuf::from("pdf.png")));
        assert_eq!(pick_icon(&icons, false, "txt", false), Some(PathBuf::from("x.svg")), "any other file");
        assert_eq!(pick_icon(&icons, false, "exe", true), None, "a program's own icon stays");
        assert_eq!(pick_icon(&icons, false, "lnk", true), Some(PathBuf::from("lnk.svg")), "unless its extension has a picture");
    }

    #[test]
    fn builtin_aero_theme_has_dark_and_light_palettes() {
        assert_eq!(BUILTIN_AERO_THEMES.len(), 15);
        for def in BUILTIN_AERO_THEMES {
            let t = builtin_theme(def.name).expect("built-in Aero theme should parse");
            assert_eq!(t.name, def.name);
            assert!(t.has_both_palettes());
            assert_eq!(t.dark.len(), COLOR_KEYS.len(), "missing dark keys in {}", def.name);
            assert_eq!(t.light.len(), COLOR_KEYS.len(), "missing light keys in {}", def.name);
        }
        assert!(list().first().is_some_and(|n| n == BUILTIN_AERO));
        assert_eq!(folder_icon_key(".git"), Some("folder-git"));
        assert_eq!(folder_icon_key("crates"), Some("folder-code"));
        assert_eq!(folder_icon_key("Descargas"), Some("folder-downloads"));
        assert_eq!(folder_icon_key("docs"), Some("folder-docs"));
        assert_eq!(folder_icon_key("Imágenes"), Some("folder-media"));
        assert_eq!(folder_icon_key("random"), None);
        assert!(BUILTIN_AERO_ICONS.len() >= 19);
        assert!(BUILTIN_AERO_ICONS.iter().all(|(_, svg)| svg.contains("<svg")));
        assert!(BUILTIN_AERO_ICON_ALIASES.iter().all(|(_, target)| BUILTIN_AERO_ICONS.iter().any(|(s, _)| s == target)));
    }
}
