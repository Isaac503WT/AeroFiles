//! Settings › Installed add-ons (offline-only).
//!
//! The remote add-on and theme catalogues (`addons.json` / `themes.json`) are disabled in AeroFiles so the app never fetches or
//! downloads remote catalogues or binaries. Pre-existing locally installed add-ons are never deleted automatically: they remain
//! listed here so the user can launch them, adjust their local settings, or remove them cleanly.

use std::collections::HashMap;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::*;

use crate::addons::{self, Installed};
use crate::settings_view::{button, card};
use crate::t;
use crate::theme::Palette;

#[derive(Default)]
struct State {
    /// The last thing that went wrong while removing or configuring a local add-on.
    errors: HashMap<String, String>,
    /// hypersnip's drawing tools after a region (its own settings file, read off the interface thread when its card first shows them).
    hypersnip_tools: Option<bool>,
    hypersnip_tools_reading: bool,
}

impl Global for State {}

fn state(cx: &mut App) -> &mut State {
    if !cx.has_global::<State>() {
        cx.set_global(State::default());
    }
    cx.global_mut::<State>()
}

/// Disabled in AeroFiles: the status bar never offers remote add-on updates.
pub fn update_waiting() -> Option<String> {
    None
}

/// Disabled in AeroFiles: background polling for remote add-on updates never runs.
#[allow(dead_code)]
pub fn start_checks(_cx: &mut App) {}

/// Disabled in AeroFiles: no remote add-on updates are ever queued or installed.
pub fn update_waiting_now(_cx: &mut App) {}

/// Removes an add-on: its running program is ended first, off the interface thread.
fn remove(id: String, cx: &mut App) {
    let task = cx.background_spawn({
        let id = id.clone();
        async move {
            if id == crate::hyperdownload::ID {
                crate::hyperdownload::unregister_host();
                if let Some(rpc) = crate::hyperdownload::running() {
                    let _ = rpc.call("aria2.shutdown", vec![]);
                }
            }
            if let Some(dir) = addons::dir_of(&id) {
                let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
                while std::time::Instant::now() < until && !rf_win::folder_procs::running_in(&dir).is_empty() {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                rf_win::folder_procs::end_in(&dir, std::time::Duration::from_secs(3));
            }
            addons::remove(&id)
        }
    });
    cx.spawn(async move |cx| {
        let got = task.await;
        let _ = cx.update(|cx| {
            let st = state(cx);
            let gone = got.is_ok() && id == crate::ctx_menu::INALTERM;
            match got {
                Ok(()) => {
                    st.errors.remove(&id);
                }
                Err(e) => {
                    st.errors.insert(id, format!("{}: {e}", t!("Kaldırılamadı (program açık olabilir)")));
                }
            }
            // (a terminal that is gone is not left as the one chosen: back to the automatic choice)
            if gone && rf_win::shell::is_inalterm(&cx.global::<crate::settings::Settings>().terminal_path) {
                crate::settings::update(cx, |s| s.choose_terminal(String::new()));
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Starts a locally installed add-on with AeroFiles' theme and language off the interface thread.
fn start_program(exe: std::path::PathBuf, extra: Option<&'static str>, cx: &mut App) {
    let s = cx.global::<crate::settings::Settings>();
    let theme = match s.theme {
        crate::settings::ThemePref::System => "system",
        crate::settings::ThemePref::Light => "light",
        crate::settings::ThemePref::Dark => "dark",
        crate::settings::ThemePref::Black => "black",
    };
    let mut args = vec!["--theme".to_string(), theme.to_string(), "--lang".to_string(), s.language.code().to_string()];
    args.extend(extra.map(str::to_string));
    std::thread::spawn(move || {
        if let Err(e) = std::process::Command::new(&exe).args(&args).spawn() {
            log::warn!("add-on: could not start {}: {e}", exe.display());
        }
    });
}

/// HyperDownload's folder for what the browsers hand it.
fn download_folder_card(p: &Palette, cx: &mut App) -> AnyElement {
    let s = cx.global::<crate::settings::Settings>();
    let custom = !s.hd_downloads.trim().is_empty();
    let shown = crate::hyperdownload::download_folder(s).map(|d| d.display().to_string()).unwrap_or_default();
    card(
        p,
        L::FolderDown,
        t!("İndirme klasörü"),
        Some(shown.as_str()),
        h_flex()
            .gap_2()
            .children(custom.then(|| {
                button("hd-downloads-reset", p, t!("Varsayılan"), |_, cx| {
                    crate::settings::update(cx, |s| s.hd_downloads.clear());
                    let now = cx.global::<crate::settings::Settings>().clone();
                    cx.background_spawn(async move { crate::hyperdownload::register_host_with(&now) }).detach();
                })
            }))
            .child(button("hd-downloads", p, t!("Değiştir…"), |_, cx| {
                let (tx, rx) = futures::channel::oneshot::channel::<Option<std::path::PathBuf>>();
                let title = t!("İndirmelerin klasörünü seçin");
                rf_win::sta::run(move |owner| {
                    let _ = tx.send(rf_win::dialogs::pick(owner, title, rf_win::dialogs::Pick::Folder));
                });
                cx.spawn(async move |cx| {
                    if let Ok(Some(path)) = rx.await {
                        let _ = cx.update(|cx| {
                            crate::settings::update(cx, |s| s.hd_downloads = path.to_string_lossy().into_owned());
                            let now = cx.global::<crate::settings::Settings>().clone();
                            cx.background_spawn(async move { crate::hyperdownload::register_host_with(&now) }).detach();
                        });
                    }
                })
                .detach();
            }))
            .into_any_element(),
    )
}

/// hypersnip's drawing tools as its card shows them: read from its file the first time (true, its default, until then).
fn hypersnip_tools(cx: &mut App) -> bool {
    let st = state(cx);
    if st.hypersnip_tools.is_none() && !st.hypersnip_tools_reading {
        st.hypersnip_tools_reading = true;
        cx.spawn(async move |cx| {
            let on = cx.background_spawn(async { addons::hypersnip_tools() }).await;
            cx.update(|cx| {
                let st = state(cx);
                st.hypersnip_tools = Some(on);
                st.hypersnip_tools_reading = false;
                cx.refresh_windows();
            });
        })
        .detach();
    }
    state(cx).hypersnip_tools.unwrap_or(true)
}

/// The card's switch: shown at once, written to hypersnip's file on a worker thread (a failure is said under the card).
fn set_hypersnip_tools(on: bool, cx: &mut App) {
    state(cx).hypersnip_tools = Some(on);
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        let r = cx.background_spawn(async move { addons::set_hypersnip_tools(on) }).await;
        cx.update(|cx| {
            let st = state(cx);
            match r {
                Ok(()) => {
                    st.errors.remove("hypersnip");
                }
                Err(e) => {
                    log::warn!("add-on: hypersnip's setting was not written: {e}");
                    st.errors.insert("hypersnip".into(), e);
                    st.hypersnip_tools = None;
                }
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Local settings of an already-installed add-on (no remote browser-extension installer or store links).
fn addon_settings(id: &str, p: &Palette, cx: &mut App) -> Vec<AnyElement> {
    let mut out = Vec::new();
    match id {
        crate::hyperdownload::ID => {
            out.push(heading(p, t!("HyperDownload ayarları"), None));
            out.push(download_folder_card(p, cx));
            let own = cx.global::<crate::settings::Settings>().hd_own_window;
            out.push(card(
                p,
                L::PictureInPicture2,
                t!("İndirilenler ayrı pencerede açılsın"),
                Some(t!("Kenar çubuğundaki HyperDownload satırı, sayfayı sekme yerine kendi penceresinde açar")),
                crate::settings_view::switch("hd-own-window", p, own, move |_, cx| crate::settings::update(cx, |s| s.hd_own_window = !own)),
            ));
        }
        crate::ctx_menu::INALTERM => {
            out.push(heading(p, t!("inalterm ayarları"), None));
            let on = rf_win::shell::is_inalterm(&cx.global::<crate::settings::Settings>().terminal_path);
            out.push(card(
                p,
                L::SquareTerminal,
                t!("rustyfiles'ın terminali inalterm olsun"),
                Some(t!("Sağ tık menüsündeki \"Terminalde aç\" ve \"Terminalde yönetici olarak aç\" satırları, araç çubuğundaki terminal düğmesi ve kısayolu inalterm'i açar. Kapalıyken terminal kendiliğinden seçilir; başka bir terminali Ayarlar'daki terminal seçiminden belirleyebilirsiniz.")),
                crate::settings_view::switch("addon-inalterm-default", p, on, move |_, cx| {
                    crate::settings::update(cx, |s| s.choose_terminal(if on { String::new() } else { crate::ctx_menu::INALTERM.to_string() }))
                }),
            ));
        }
        "hypersnip" => {
            out.push(heading(p, t!("hypersnip ayarları"), None));
            let snip = cx.global::<crate::settings::Settings>().hypersnip_snip;
            out.push(card(
                p,
                L::Scissors,
                t!("Ekran alıntısını hypersnip alsın"),
                Some(t!("Win+Shift+S, kontrol merkezindeki Ekran alıntısı düğmesi ve rustyfiles --snip, rustyfiles'ın kendi alıntısı yerine hypersnip'i açar. hypersnip açılamazsa rustyfiles'ın kendi alıntısı çalışır.")),
                crate::settings_view::switch("addon-hypersnip-snip", p, snip, move |_, cx| crate::settings::update(cx, |s| s.hypersnip_snip = !snip)),
            ));
            let on = hypersnip_tools(cx);
            out.push(card(
                p,
                L::PenTool,
                t!("Bölge seçilince çizim araçları açılsın"),
                Some(t!("Seçilen bölgenin yanında oklar, şekiller, yazı, bulanıklaştırma gibi araçlar çıkar; Enter ya da Ctrl+C ile kopyalanır. Kapalıyken bölge çizilir çizilmez panoya kopyalanır. Aynı düğme hypersnip'in araç çubuğunda da var.")),
                crate::settings_view::switch("addon-hypersnip-tools", p, on, move |_, cx| set_hypersnip_tools(!on, cx)),
            ));
        }
        "hypertask" => {
            out.push(heading(p, t!("HyperTask ayarları"), None));
            let on = cx.global::<crate::settings::Settings>().dock_hypertask;
            out.push(card(
                p,
                L::Activity,
                t!("Windows Görev Yöneticisi yerine HyperTask'ı aç"),
                Some(t!("Dock'un sağ tık menüsündeki ve Başlat'taki Görev Yöneticisi, HyperTask kuruluysa onu açar (Ayarlar › Eklentiler). Kurulu değilse Windows'un Görev Yöneticisi eskisi gibi açılır.")),
                crate::settings_view::switch("addon-hypertask-dock", p, on, move |_, cx| crate::settings::update(cx, |s| s.dock_hypertask = !on)),
            ));
            let key_on = cx.global::<crate::settings::Settings>().hypertask_key;
            out.push(card(
                p,
                L::Keyboard,
                t!("Ctrl+Shift+Esc HyperTask'i açsın"),
                Some(t!("Ctrl+Shift+Esc tuşlarına basınca Windows'un Görev Yöneticisi yerine HyperTask açılır. Yönetici izni ya da kayıt defteri değişikliği gerekmez; rustyfiles çalışırken geçerlidir. HyperTask kurulu değilse ya da açılamazsa Windows'un Görev Yöneticisi açılır.")),
                crate::settings_view::switch("addon-hypertask-key", p, key_on, move |_, cx| crate::settings::update(cx, |s| s.hypertask_key = !key_on)),
            ));
        }
        _ => {}
    }
    out
}

fn display_name(id: &str) -> &str {
    match id {
        "hyperdownload" => "HyperDownload",
        "hypertask" => "HyperTask",
        "inalterm" => "inalterm",
        "hypersnip" => "HyperSnip",
        other => other,
    }
}

fn symbol(id: &str) -> L {
    match id {
        "hyperdownload" => L::CloudDownload,
        "hypertask" => L::Activity,
        "inalterm" => L::SquareTerminal,
        "hypersnip" => L::Scissors,
        _ => L::Package,
    }
}

fn action(id: impl Into<ElementId>, p: &Palette, label: impl Into<SharedString>, primary: bool, run: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    let ring = p.text;
    let base = div()
        .id(id)
        .h(px(32.))
        .px_4()
        .flex()
        .items_center()
        .justify_center()
        .whitespace_nowrap()
        .rounded(crate::theme::RADIUS_SM)
        .border_1()
        .text_sm()
        .cursor_pointer()
        .tab_index(0)
        .focus_visible(move |s| s.border_color(ring))
        .active(|s| s.opacity(0.8));
    let base = if primary {
        let accent = p.accent;
        base.bg(accent).border_color(accent).text_color(p.accent_text).font_weight(FontWeight::MEDIUM).hover(|s| s.opacity(0.9))
    } else {
        base.bg(p.hover).border_color(p.border).hover(|s| s.bg(p.pressed))
    };
    base.child(label.into()).on_click(move |_, window, cx| run(window, cx)).into_any_element()
}

fn pill(p: &Palette, icon: Option<L>, text: impl Into<SharedString>, tint: bool) -> AnyElement {
    let (fg, bg, line) = if tint { (p.accent, p.accent.opacity(0.14), p.accent.opacity(0.0)) } else { (p.text_secondary, p.hover, p.border) };
    h_flex()
        .flex_shrink_0()
        .h(px(20.))
        .px(px(7.))
        .gap_1()
        .items_center()
        .rounded_full()
        .border_1()
        .border_color(line)
        .bg(bg)
        .text_size(px(11.))
        .text_color(fg)
        .whitespace_nowrap()
        .children(icon.map(|i| Icon::new(i).size(px(11.)).text_color(fg)))
        .child(text.into())
        .into_any_element()
}

fn heading(p: &Palette, title: &str, note: Option<String>) -> AnyElement {
    h_flex()
        .pt_5()
        .pb_1()
        .gap_2()
        .items_baseline()
        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(title.to_string()))
        .children(note.map(|n| div().text_xs().text_color(p.text_secondary).child(n)))
        .into_any_element()
}

fn notice(p: &Palette, icon: L, title: &str, body: Option<&str>, control: Option<AnyElement>) -> AnyElement {
    v_flex()
        .w_full()
        .items_center()
        .gap_2()
        .px_4()
        .py_6()
        .rounded(crate::theme::RADIUS)
        .border_1()
        .border_color(p.border)
        .child(Icon::new(icon).size(px(24.)).text_color(p.text_tertiary))
        .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(p.text).child(title.to_string()))
        .children(body.map(|b| div().max_w(px(460.)).text_xs().text_center().text_color(p.text_secondary).child(b.to_string())))
        .children(control.map(|c| div().pt_1().child(c)))
        .into_any_element()
}

fn local_addon_card(id: &str, installed: &Installed, p: &Palette, cx: &mut App) -> AnyElement {
    let error = state(cx).errors.get(id).cloned();
    let dir_text = addons::dir_of(id).map(|d| d.display().to_string());
    let program = (id != crate::hyperdownload::ID).then(|| addons::program(id)).flatten();

    let mut actions = h_flex().gap_2().flex_wrap().items_center();
    if let Some(exe) = program {
        let snip = id == "hypersnip";
        let (label, extra) = if snip { (t!("Ekran alıntısı al"), Some("--snip")) } else { (t!("Aç"), None) };
        let open_exe = exe.clone();
        actions = actions.child(action(SharedString::from(format!("addon-open-{id}")), p, label, true, move |_, cx| {
            start_program(open_exe.clone(), extra, cx)
        }));
        if snip {
            actions = actions.child(action(SharedString::from(format!("addon-settings-{id}")), p, t!("Ayarlar"), false, move |_, cx| {
                start_program(exe.clone(), Some("--settings"), cx)
            }));
        }
    }
    if addons::can_add_desktop_link(id) {
        let did = id.to_string();
        actions = actions.child(action(SharedString::from(format!("addon-desktop-{id}")), p, t!("Masaüstüne kısayol"), false, move |_, cx| {
            let did = did.clone();
            cx.spawn(async move |cx| {
                let r = cx.background_spawn(async move { addons::add_desktop_link(&did) }).await;
                if let Err(e) = r {
                    log::warn!("add-on: the desktop shortcut was not made: {e}");
                }
                cx.update(|cx| cx.refresh_windows());
            })
            .detach();
        }));
    }
    let rid = id.to_string();
    actions = actions.child(action(SharedString::from(format!("addon-remove-{id}")), p, t!("Kaldır"), false, move |_, cx| {
        remove(rid.clone(), cx)
    }));

    let mark = div()
        .flex_shrink_0()
        .size(px(36.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::theme::RADIUS_SM)
        .bg(p.accent.opacity(0.14))
        .child(Icon::new(symbol(id)).size(px(18.)).text_color(p.accent));

    let mut frame = v_flex()
        .w_full()
        .rounded(crate::theme::RADIUS)
        .bg(p.hover)
        .border_1()
        .border_color(p.border)
        .child(
            h_flex()
                .w_full()
                .gap_3()
                .p_3()
                .items_center()
                .child(mark)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(display_name(id).to_string()))
                                .child(pill(p, Some(L::CircleCheck), format!("v{}", installed.version), false)),
                        )
                        .children(dir_text.map(|d| div().text_xs().text_color(p.text_secondary).truncate().child(d))),
                )
                .child(actions),
        );
    if let Some(e) = error {
        frame = frame.child(div().px_3().pb_3().text_xs().text_color(p.danger).child(e));
    }
    frame.into_any_element()
}

/// Offline-only installed add-ons page. No remote catalogue, theme store, auto-update switch, or network request runs here.
pub fn page(p: &Palette, cx: &mut App) -> Vec<AnyElement> {
    let installed = addons::installed_local();
    if crate::settings_view::collecting() {
        let mut out = Vec::new();
        for (id, _) in &installed {
            out.extend(addon_settings(id, p, cx));
        }
        return out;
    }
    let mut out: Vec<AnyElement> = vec![
        v_flex()
            .pb_1()
            .gap_1()
            .child(
                div()
                    .max_w(px(640.))
                    .text_sm()
                    .text_color(p.text_secondary)
                    .child(t!("Uzak eklenti ve tema kataloğu AeroFiles'da kapalıdır. Yerleşik ve yerel temalar Ayarlar › Görünüm › Tema ve renkler bölümünden yönetilir.")),
            )
            .child(
                div()
                    .max_w(px(640.))
                    .text_xs()
                    .text_color(p.text_tertiary)
                    .child(t!("Kurulu eklentiler çalışmaya devam eder ve kendiliğinden güncellenmez; buradan veya klasörlerini silerek kaldırabilirsiniz.")),
            )
            .into_any_element(),
    ];
    if installed.is_empty() {
        out.push(notice(
            p,
            L::Package,
            t!("Kurulu eklenti yok."),
            Some(t!("Uzak mağaza kapalı olduğu için yeni eklenti indirilmez.")),
            None,
        ));
        return out;
    }
    out.push(heading(p, t!("Kurulu eklentiler"), Some(installed.len().to_string())));
    for (id, info) in &installed {
        out.push(local_addon_card(id, info, p, cx));
        out.extend(addon_settings(id, p, cx));
    }
    out
}

#[cfg(test)]
mod store_helpers_for_tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use gpui_kit::RenderImage;

    use crate::addons::{self, AddonInfo};
    use crate::themes_market::ThemeInfo;

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum AddonSort {
        #[default]
        List,
        Downloads,
        Stars,
        Name,
    }

    pub fn sorted_addons(list: &[AddonInfo], mut shown: Vec<usize>, sort: AddonSort, stats: &HashMap<String, addons::Stats>) -> Vec<usize> {
        let number = |i: &usize, pick: fn(&addons::Stats) -> u64| std::cmp::Reverse(stats.get(&list[*i].id).map(pick));
        match sort {
            AddonSort::List => {}
            AddonSort::Downloads => shown.sort_by_key(|i| number(i, |s| s.downloads)),
            AddonSort::Stars => shown.sort_by_key(|i| number(i, |s| s.stars)),
            AddonSort::Name => shown.sort_by_key(|&i| rf_core::entry::fold_case(&list[i].name)),
        }
        shown
    }

    pub fn short_count(n: u64) -> String {
        let scaled = |v: f64, unit: &str| if v < 10. { format!("{v:.1}{unit}").replace(".0", "") } else { format!("{v:.0}{unit}") };
        match n {
            0..=999 => n.to_string(),
            1_000..=999_499 => scaled(n as f64 / 1e3, "K"),
            _ => scaled(n as f64 / 1e6, "M"),
        }
    }

    pub fn full_count(n: u64) -> String {
        let digits = n.to_string();
        let mut out = String::new();
        for (k, c) in digits.chars().enumerate() {
            if k > 0 && (digits.len() - k) % 3 == 0 {
                out.push(',');
            }
            out.push(c);
        }
        out
    }

    #[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
    pub enum ThemeFilter {
        #[default]
        All,
        Dark,
        Light,
    }

    impl ThemeFilter {
        fn admits(self, appearance: Option<&str>) -> bool {
            match (self, appearance.map(str::trim)) {
                (ThemeFilter::All, _) | (_, None) | (_, Some("")) => true,
                (ThemeFilter::Dark, Some(a)) => a.eq_ignore_ascii_case("dark"),
                (ThemeFilter::Light, Some(a)) => a.eq_ignore_ascii_case("light"),
            }
        }
    }

    pub fn matching_themes(list: &[ThemeInfo], hay: &[String], query: &str, filter: ThemeFilter) -> Vec<usize> {
        let words: Vec<String> = query.split_whitespace().map(rf_core::entry::fold_case).collect();
        (0..list.len())
            .filter(|&i| filter.admits(list[i].appearance.as_deref()) && hay.get(i).is_some_and(|h| words.iter().all(|w| h.contains(w.as_str()))))
            .collect()
    }

    pub fn installed_first(list: &[ThemeInfo], mut hits: Vec<usize>, installed: &std::collections::HashSet<String>, applied: &str) -> Vec<usize> {
        hits.sort_by_key(|&i| {
            let id = list[i].id.as_str();
            match (installed.contains(id), id == applied) {
                (true, true) => 0,
                (true, false) => 1,
                (false, _) => 2,
            }
        });
        hits
    }

    pub fn matching_addons(list: &[AddonInfo], query: &str, words_of: impl Fn(&AddonInfo) -> String) -> Vec<usize> {
        let words: Vec<String> = query.split_whitespace().map(rf_core::entry::fold_case).collect();
        if words.is_empty() {
            return (0..list.len()).collect();
        }
        (0..list.len())
            .filter(|&i| {
                let hay = rf_core::entry::fold_case(&words_of(&list[i]));
                words.iter().all(|w| hay.contains(w.as_str()))
            })
            .collect()
    }

    pub fn kept_is_enough(age: Option<std::time::Duration>, max_age: Option<std::time::Duration>) -> bool {
        age.is_some_and(|a| max_age.is_none_or(|m| a <= m))
    }

    pub fn downloading(active: &[serde_json::Value]) -> bool {
        let num = |v: &serde_json::Value| v.as_str().and_then(|s| s.parse::<u64>().ok()).or_else(|| v.as_u64()).unwrap_or(0);
        active.iter().any(|d| {
            let total = num(&d["totalLength"]);
            total == 0 || num(&d["completedLength"]) < total
        })
    }

    pub fn decode_logo(bytes: &[u8], url: &str) -> Option<Arc<RenderImage>> {
        if url.to_ascii_lowercase().ends_with(".svg") {
            return crate::icon_theme::raster_svg_bytes(bytes, 88);
        }
        let img = image::load_from_memory(bytes).ok()?;
        let mut buf = img.resize(88, 88, image::imageops::FilterType::Lanczos3).to_rgba8();
        crate::icon_theme::to_bgra(buf.as_mut());
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
    }

    pub fn has_settings(id: &str) -> bool {
        id == crate::hyperdownload::ID || id == "hypertask" || id == crate::ctx_menu::INALTERM || id == "hypersnip"
    }

    pub fn terminal_after_install(id: &str, current: &str) -> Option<String> {
        (id == crate::ctx_menu::INALTERM && current.trim().is_empty()).then(|| crate::ctx_menu::INALTERM.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::store_helpers_for_tests::{
        AddonSort, ThemeFilter, decode_logo, downloading, full_count, has_settings, installed_first, kept_is_enough,
        matching_addons, matching_themes, short_count, sorted_addons, terminal_after_install,
    };
    use crate::themes_market::ThemeInfo;
    use serde_json::json;

    #[test]
    fn add_ons_sort_by_downloads_stars_and_name_and_keep_the_lists_order_otherwise() {
        use crate::addons::Stats;
        use AddonSort::*;
        let list: crate::addons::Manifest = serde_json::from_value(json!({"addons": [
            {"id": "hd", "name": "HyperDownload", "version": "1", "license": "MIT", "source": ""},
            {"id": "ht", "name": "hypertask", "version": "1", "license": "MIT", "source": ""},
            {"id": "new", "name": "Brand new", "version": "1", "license": "MIT", "source": ""},
            {"id": "bt", "name": "Battray", "version": "1", "license": "MIT", "source": ""},
        ]}))
        .unwrap();
        let stats: std::collections::HashMap<String, Stats> = [("hd", (77, 32_115)), ("ht", (90, 23_884)), ("bt", (27, 9_620))]
            .into_iter()
            .map(|(id, (stars, downloads))| (id.to_string(), Stats { stars, downloads }))
            .collect();
        let ids = |sort, shown: Vec<usize>| sorted_addons(&list.addons, shown, sort, &stats).into_iter().map(|i| list.addons[i].id.as_str()).collect::<Vec<_>>();
        let all = || vec![0, 1, 2, 3];
        assert_eq!(ids(List, all()), ["hd", "ht", "new", "bt"]);
        assert_eq!(ids(Downloads, all()), ["hd", "ht", "bt", "new"], "the one with no numbers yet comes last");
        assert_eq!(ids(Stars, all()), ["ht", "hd", "bt", "new"]);
        assert_eq!(ids(Name, all()), ["bt", "new", "hd", "ht"], "capitals do not decide the order");
        assert_eq!(ids(Downloads, vec![3, 1]), ["ht", "bt"], "only what the search left");
        assert_eq!(ids(Stars, all()), ids(Stars, all()));
        let none = std::collections::HashMap::new();
        assert_eq!(sorted_addons(&list.addons, all(), Downloads, &none), all(), "before any number has come: the list's order");
    }

    #[test]
    fn a_count_is_short_on_the_row_and_whole_in_the_opened_one() {
        assert_eq!([short_count(0), short_count(830), short_count(999)], ["0", "830", "999"]);
        assert_eq!([short_count(1_000), short_count(9_620), short_count(13_066), short_count(32_115)], ["1K", "9.6K", "13K", "32K"]);
        assert_eq!([short_count(999_499), short_count(999_500), short_count(1_234_567), short_count(25_000_000)], ["999K", "1M", "1.2M", "25M"]);
        assert_eq!([full_count(0), full_count(999), full_count(1_000), full_count(32_115), full_count(1_234_567)], ["0", "999", "1,000", "32,115", "1,234,567"]);
    }

    #[test]
    fn a_logo_is_read_from_an_svg_and_a_broken_file_keeps_the_symbol() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="red"/></svg>"#;
        assert!(decode_logo(svg, "https://x/icon.svg").is_some());
        assert!(decode_logo(b"not a picture", "https://x/icon.png").is_none(), "a broken download falls back to the symbol");
    }

    #[test]
    fn every_listed_add_on_names_a_logo_and_the_ones_with_settings_have_the_button() {
        let list: crate::addons::Manifest = serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../addons.json")).unwrap()).unwrap();
        for a in &list.addons {
            assert!(a.icon.as_deref().is_some_and(|u| u.starts_with("https://")), "{} has no logo", a.id);
        }
        assert!(has_settings("hyperdownload") && has_settings("hypertask") && has_settings("inalterm") && !has_settings("battray"));
        assert_eq!(terminal_after_install("inalterm", ""), Some("inalterm".to_string()));
        assert_eq!(terminal_after_install("inalterm", "  "), Some("inalterm".to_string()));
        assert_eq!(terminal_after_install("inalterm", r"C:\tools\wezterm.exe"), None);
        assert_eq!(terminal_after_install("hypertask", ""), None);
    }

    fn theme(name: &str, author: &str, appearance: Option<&str>) -> ThemeInfo {
        serde_json::from_value(json!({"id": name, "name": name, "author": author, "version": "1", "appearance": appearance,
                                       "file": {"url": "u", "sha256": "s"}}))
        .unwrap()
    }

    #[test]
    fn the_theme_search_and_filter_pick_the_right_cards() {
        let list = vec![theme("Nord Ice", "Ann Lee", Some("dark")), theme("Paper", "Bo", Some("light")), theme("Plain", "Cy", None)];
        let hay: Vec<String> = list.iter().map(|t| rf_core::entry::fold_case(&format!("{} {}", t.name, t.author.as_deref().unwrap_or("")))).collect();
        assert_eq!(matching_themes(&list, &hay, "", ThemeFilter::All), vec![0, 1, 2]);
        assert_eq!(matching_themes(&list, &hay, "", ThemeFilter::Dark), vec![0, 2]);
        assert_eq!(matching_themes(&list, &hay, "", ThemeFilter::Light), vec![1, 2]);
        assert_eq!(matching_themes(&list, &hay, "NORD lee", ThemeFilter::All), vec![0]);
        assert!(matching_themes(&list, &hay, "nord", ThemeFilter::Light).is_empty());
    }

    #[test]
    fn installed_themes_come_first_and_the_applied_one_before_them() {
        let list: Vec<ThemeInfo> = ["a", "b", "c", "d", "e", "f"].iter().map(|n| theme(n, "x", None)).collect();
        let set = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<std::collections::HashSet<String>>();
        let all: Vec<usize> = (0..list.len()).collect();
        assert_eq!(installed_first(&list, all.clone(), &set(&[]), ""), [0, 1, 2, 3, 4, 5], "nothing installed: the list's order");
        assert_eq!(installed_first(&list, all.clone(), &set(&["e", "b"]), ""), [1, 4, 0, 2, 3, 5]);
        assert_eq!(installed_first(&list, all.clone(), &set(&["e", "b"]), "e"), [4, 1, 0, 2, 3, 5]);
        assert_eq!(installed_first(&list, all.clone(), &set(&["e"]), "mine"), [4, 0, 1, 2, 3, 5]);
        assert_eq!(installed_first(&list, all, &set(&["b"]), "c"), [1, 0, 2, 3, 4, 5], "applied but not installed stays in place");
        assert_eq!(installed_first(&list, vec![0, 2, 5], &set(&["f", "b"]), "f"), [5, 0, 2], "among a search's matches");
    }

    #[test]
    fn the_add_on_search_finds_by_name_maker_and_what_it_does() {
        let list: crate::addons::Manifest = serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../addons.json")).unwrap()).unwrap();
        let words = |a: &crate::addons::AddonInfo| format!("{} {} {} {}", a.name, a.id, a.author.as_deref().unwrap_or(""), a.summary.as_deref().unwrap_or(""));
        let ids = |q: &str| matching_addons(&list.addons, q, words).into_iter().map(|i| list.addons[i].id.clone()).collect::<Vec<_>>();
        assert_eq!(ids("").len(), list.addons.len());
        assert_eq!(ids("   ").len(), list.addons.len());
        assert_eq!(ids("HYPERTASK"), ["hypertask"]);
        assert_eq!(ids("hyper"), ["hyperdownload", "hypertask", "hypersnip"]);
        assert!(ids("hyper task download").is_empty(), "every word has to match");
        assert_eq!(ids("task hyper"), ["hypertask"], "in any order");
        assert!(ids("no such add-on anywhere").is_empty());
    }

    #[test]
    fn a_kept_picture_is_used_until_it_is_old() {
        use std::time::Duration;
        let week = Some(Duration::from_secs(7 * 24 * 3600));
        assert!(!kept_is_enough(None, week), "nothing kept: the web");
        assert!(kept_is_enough(Some(Duration::from_secs(60)), week));
        assert!(kept_is_enough(Some(Duration::from_secs(7 * 24 * 3600)), week));
        assert!(!kept_is_enough(Some(Duration::from_secs(8 * 24 * 3600)), week), "older than a week: asked again");
        assert!(kept_is_enough(Some(Duration::from_secs(400 * 24 * 3600)), None), "a screenshot's copy never ages");
    }

    #[test]
    fn only_unfinished_downloads_hold_an_update() {
        assert!(!downloading(&[]));
        assert!(!downloading(&[json!({"totalLength": "100", "completedLength": "100"})]));
        assert!(downloading(&[json!({"totalLength": "100", "completedLength": "40"})]));
        assert!(downloading(&[json!({"totalLength": "0", "completedLength": "0"})]));
        assert!(downloading(&[json!({"totalLength": 100, "completedLength": 99})]));
    }

    #[test]
    fn addon_update_banner_stays_disabled() {
        assert!(super::update_waiting().is_none());
    }
}
