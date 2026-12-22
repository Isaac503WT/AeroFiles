//! Aero Welcome: clean single-step first-launch experience for AeroFiles.
//!
//! Lets new users pick their preferred look live (**Aero Midnight**, **Aero Ice**, or **Windows nativo**),
//! optionally jump straight into **AeroCloud**, and start browsing immediately.
//! Shown automatically when `first_start_ms == 0` (and anytime via Command Palette → `OpenWelcome`).

use std::sync::{Mutex, OnceLock};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::*;

use crate::settings::{self, BackdropPref, ThemePref};
use crate::theme::{self, Palette};

/// Available starter presets on the Welcome card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WelcomePreset {
    AeroMidnight,
    AeroIce,
    WindowsNative,
}

impl WelcomePreset {
    /// Apply this preset to `Settings`.
    pub fn apply(self, s: &mut settings::Settings) {
        match self {
            Self::AeroMidnight => {
                s.theme = ThemePref::Dark;
                s.theme_folder = crate::themes::BUILTIN_AERO.to_string();
                s.backdrop = BackdropPref::Solid;
            }
            Self::AeroIce => {
                s.theme = ThemePref::Light;
                s.theme_folder = crate::themes::BUILTIN_AERO.to_string();
                s.backdrop = BackdropPref::Solid;
            }
            Self::WindowsNative => {
                s.theme = ThemePref::System;
                s.theme_folder = String::new();
                s.backdrop = BackdropPref::Mica;
            }
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::AeroMidnight => "Aero Midnight",
            Self::AeroIce => "Aero Ice",
            Self::WindowsNative => "Windows nativo",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::AeroMidnight => "Azul noche + cian + Aero Icons",
            Self::AeroIce => "Claro luminoso + Aero Icons",
            Self::WindowsNative => "Mica clásico del sistema",
        }
    }
}

fn open_flag() -> &'static Mutex<bool> {
    static OPEN: OnceLock<Mutex<bool>> = OnceLock::new();
    OPEN.get_or_init(|| Mutex::new(false))
}

/// Show the Welcome overlay.
pub fn show() {
    *open_flag().lock().unwrap_or_else(|e| e.into_inner()) = true;
}

/// Dismiss the Welcome overlay.
pub fn close() {
    *open_flag().lock().unwrap_or_else(|e| e.into_inner()) = false;
}

/// True while the Welcome overlay is currently shown.
pub fn is_open() -> bool {
    *open_flag().lock().unwrap_or_else(|e| e.into_inner())
}

fn preset_card(p: &Palette, id: &'static str, preset: WelcomePreset, swatch_bg: Hsla, swatch_accent: Hsla, active: bool) -> AnyElement {
    v_flex()
        .id(id)
        .flex_1()
        .min_w_0()
        .p_3()
        .gap_2()
        .rounded(theme::RADIUS)
        .bg(if active { p.selection } else { p.tile_bg })
        .border_1()
        .border_color(if active { p.accent } else { p.divider })
        .cursor_pointer()
        .hover(|s| s.border_color(p.accent).bg(p.tile_hover))
        .child(
            div()
                .w_full()
                .h(px(44.))
                .rounded(theme::RADIUS_SM)
                .bg(swatch_bg)
                .border_1()
                .border_color(p.border)
                .p_2()
                .flex()
                .items_end()
                .justify_between()
                .child(div().w(px(34.)).h(px(6.)).rounded_full().bg(swatch_accent))
                .child(div().size(px(10.)).rounded_full().bg(swatch_accent.opacity(0.65))),
        )
        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(preset.title()))
        .child(div().text_xs().text_color(p.text_secondary).child(preset.subtitle()))
        .on_click(move |_, _, cx| {
            settings::update(cx, |s| preset.apply(s));
            cx.refresh_windows();
        })
        .into_any_element()
}

/// Render the centered Welcome modal overlay if open.
pub fn overlay(p: &Palette, _window: &Window, cx: &App) -> Option<AnyElement> {
    if !is_open() {
        return None;
    }
    let s = cx.global::<settings::Settings>();
    let active_midnight = s.theme_folder == crate::themes::BUILTIN_AERO && s.theme == ThemePref::Dark;
    let active_ice = s.theme_folder == crate::themes::BUILTIN_AERO && s.theme == ThemePref::Light;
    let active_win = s.theme_folder.is_empty();
    let logo = crate::brand::small_logo_image(96);

    Some(
        div()
            .id("aero-welcome-backdrop")
            .absolute()
            .inset_0()
            .bg(rgba(0x020612B8))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                v_flex()
                    .w(px(620.))
                    .max_w_full()
                    .mx_4()
                    .p_6()
                    .gap_5()
                    .rounded(px(14.))
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .child(match logo {
                                Some(im) => img(im).size(px(46.)).flex_shrink_0().into_any_element(),
                                None => Icon::new(L::FolderOpen).size(px(32.)).text_color(p.accent).into_any_element(),
                            })
                            .child(
                                v_flex()
                                    .gap(px(2.))
                                    .child(div().text_xl().font_weight(FontWeight::BOLD).text_color(p.text).child("Bienvenido a AeroFiles"))
                                    .child(div().text_sm().text_color(p.text_secondary).child("Elige tu estilo visual para empezar (puedes cambiarlo cuando quieras).")),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(preset_card(p, "wel-midnight", WelcomePreset::AeroMidnight, rgb(0x0B1220).into(), rgb(0x38BDF8).into(), active_midnight))
                            .child(preset_card(p, "wel-ice", WelcomePreset::AeroIce, rgb(0xEFF6FF).into(), rgb(0x0284C7).into(), active_ice))
                            .child(preset_card(p, "wel-win", WelcomePreset::WindowsNative, rgb(0x202020).into(), rgb(0x60CDFF).into(), active_win)),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .pt_2()
                            .border_t_1()
                            .border_color(p.divider)
                            .child(
                                div()
                                    .id("wel-cloud")
                                    .px_3()
                                    .py(px(8.))
                                    .rounded(theme::RADIUS_SM)
                                    .bg(p.tile_bg)
                                    .border_1()
                                    .border_color(p.border)
                                    .text_sm()
                                    .text_color(p.text)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(p.hover))
                                    .on_click(|_, window, cx| {
                                        close();
                                        window.dispatch_action(Box::new(crate::actions::OpenCloudSettings), cx);
                                        cx.refresh_windows();
                                    })
                                    .child(h_flex().gap_2().items_center().child(Icon::new(L::Cloud).size(px(15.)).text_color(p.accent)).child("Conectar AeroCloud")),
                            )
                            .child(
                                div()
                                    .id("wel-start")
                                    .px_5()
                                    .py(px(8.))
                                    .rounded(theme::RADIUS_SM)
                                    .bg(p.accent)
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.9))
                                    .on_click(|_, _, cx| {
                                        close();
                                        cx.refresh_windows();
                                    })
                                    .child("Empezar"),
                            ),
                    ),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::{WelcomePreset, close, is_open, show};
    use crate::settings::{BackdropPref, Settings, ThemePref};

    #[test]
    fn welcome_presets_apply_expected_themes() {
        let mut s = Settings::default();
        WelcomePreset::AeroMidnight.apply(&mut s);
        assert_eq!(s.theme, ThemePref::Dark);
        assert_eq!(s.theme_folder, crate::themes::BUILTIN_AERO);
        assert_eq!(s.backdrop, BackdropPref::Solid);

        WelcomePreset::AeroIce.apply(&mut s);
        assert_eq!(s.theme, ThemePref::Light);
        assert_eq!(s.theme_folder, crate::themes::BUILTIN_AERO);

        WelcomePreset::WindowsNative.apply(&mut s);
        assert_eq!(s.theme, ThemePref::System);
        assert!(s.theme_folder.is_empty());
        assert_eq!(s.backdrop, BackdropPref::Mica);
    }

    #[test]
    fn welcome_overlay_toggles_cleanly() {
        show();
        assert!(is_open());
        close();
        assert!(!is_open());
    }
}
