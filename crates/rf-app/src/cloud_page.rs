//! AeroCloud settings page: unified native multi-cloud manager built on `rclone` + `WinFsp`.
//!
//! Displays live status for `rclone` and `WinFsp`, lists all configured remotes with Mount/Unmount
//! controls and per-remote Windows Startup auto-mount toggles, and offers one-click setup cards
//! for Google Drive, Dropbox, MEGA, OneDrive (rclone), Nextcloud/WebDAV, and SFTP.

use std::sync::{Mutex, OnceLock};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::gdrive::{self, CloudRemote};
use crate::settings_view::{button, card, section, switch};
use crate::theme::{self, Palette};

#[derive(Debug, Clone, Default)]
struct Snapshot {
    loaded: bool,
    loading: bool,
    has_rclone: bool,
    has_winfsp: bool,
    remotes: Vec<(CloudRemote, Option<char>, bool, Option<gdrive::CloudQuota>)>, // (remote, mounted_letter, autostart_enabled, quota)
}

fn state() -> &'static Mutex<Snapshot> {
    static SNAP: OnceLock<Mutex<Snapshot>> = OnceLock::new();
    SNAP.get_or_init(|| Mutex::new(Snapshot::default()))
}

fn collect_snapshot() -> Snapshot {
    let has_rclone = gdrive::rclone_exe().is_some();
    let has_winfsp = gdrive::winfsp_installed();
    let mounted = gdrive::mounted_rclone_drives();
    let remotes = if has_rclone {
        gdrive::list_all_remotes()
            .into_iter()
            .map(|r| {
                let vol = r.default_volname();
                let letter = mounted
                    .iter()
                    .find(|(_, lbl)| {
                        lbl.eq_ignore_ascii_case(&vol)
                            || (r.is_google_drive() && lbl.eq_ignore_ascii_case("Google Drive"))
                            || lbl.eq_ignore_ascii_case(&r.name)
                    })
                    .map(|(l, _)| *l);
                let auto = gdrive::is_autostart_enabled(&r.name);
                let quota = gdrive::fetch_remote_quota(&r.name);
                (r, letter, auto, quota)
            })
            .collect()
    } else {
        Vec::new()
    };
    Snapshot { loaded: true, loading: false, has_rclone, has_winfsp, remotes }
}

/// Trigger a background refresh of `rclone` / `WinFsp` / mounted drives state.
pub fn refresh_async(cx: &mut App) {
    {
        let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
        if s.loading {
            return;
        }
        s.loading = true;
    }
    let task = cx.background_executor().spawn(async move { collect_snapshot() });
    cx.spawn(async move |cx| {
        let next = task.await;
        {
            let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
            *s = next;
        }
        let _ = cx.update(|cx| crate::refresh_active_window(cx));
    })
    .detach();
}

fn status_pill(p: &Palette, ok: bool, ok_label: &str, missing_label: &str) -> Div {
    let (bg, fg, border) = if ok {
        (p.accent.opacity(0.16), p.accent, p.accent.opacity(0.42))
    } else {
        (p.danger.opacity(0.14), p.danger, p.danger.opacity(0.38))
    };
    div()
        .px(px(9.))
        .py(px(3.))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .child(if ok { ok_label.to_string() } else { missing_label.to_string() })
}

fn provider_card(
    p: &Palette,
    id: &'static str,
    title: &'static str,
    desc: &'static str,
    provider_type: &'static str,
    default_name: &'static str,
    icon: L,
    use_gdrive_logo: bool,
) -> AnyElement {
    let logo = if use_gdrive_logo { gdrive::logo_image(32) } else { None };
    h_flex()
        .w_full()
        .px_4()
        .py_3()
        .gap_3()
        .items_center()
        .rounded(theme::RADIUS)
        .bg(p.card_bg)
        .border_1()
        .border_color(p.divider)
        .child(match logo {
            Some(im) => img(im).size(px(20.)).object_fit(ObjectFit::Contain).flex_shrink_0().into_any_element(),
            None => Icon::new(icon).size(px(18.)).text_color(p.accent).flex_shrink_0().into_any_element(),
        })
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(p.text).child(title))
                .child(div().text_xs().text_color(p.text_secondary).child(desc)),
        )
        .child(button(id, p, "Conectar", move |_, _| {
            gdrive::connect_provider_wizard(provider_type, default_name, title);
        }))
        .into_any_element()
}

/// Build the AeroCloud settings page elements.
pub fn page(p: &Palette, cx: &mut App) -> Vec<AnyElement> {
    let snap = {
        let s = state().lock().unwrap_or_else(|e| e.into_inner());
        s.clone()
    };
    if !snap.loaded && !snap.loading && !crate::settings_view::collecting() {
        refresh_async(cx);
    }

    let mut v: Vec<AnyElement> = Vec::new();

    // 1. Motor AeroCloud (rclone + WinFsp)
    v.push(section(p, "AeroCloud · Motor multi-nube"));
    v.push(
        v_flex()
            .w_full()
            .p_4()
            .gap_3()
            .rounded(theme::RADIUS)
            .bg(p.card_bg)
            .border_1()
            .border_color(p.border)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_3()
                    .child(Icon::new(L::Cloud).size(px(22.)).text_color(p.accent).flex_shrink_0())
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Nubes montadas como unidades de Windows"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.text_secondary)
                                    .child("Conecta Google Drive, Dropbox, MEGA, OneDrive, Nextcloud o SFTP usando rclone + WinFsp sin instalar aplicaciones pesadas."),
                            ),
                    )
                    .child(button("cloud-refresh", p, if snap.loading { "Actualizando…" } else { "Actualizar estado" }, |_, cx| {
                        refresh_async(cx);
                    })),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .pt_2()
                    .border_t_1()
                    .border_color(p.divider)
                    .items_center()
                    .flex_wrap()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text).child("rclone"))
                            .child(status_pill(p, snap.has_rclone, "Instalado", "No instalado")),
                    )
                    .when(!snap.has_rclone && snap.loaded, |d| {
                        d.child(button("cloud-install-rclone", p, "Instalar rclone", |_, _| gdrive::install_rclone()))
                    })
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text).child("WinFsp"))
                            .child(status_pill(p, snap.has_winfsp, "Instalado", "No instalado")),
                    )
                    .when(!snap.has_winfsp && snap.loaded, |d| {
                        d.child(button("cloud-install-winfsp", p, "Instalar WinFsp", |_, _| gdrive::install_winfsp()))
                    }),
            )
            .into_any_element(),
    );

    // 2. Nubes conectadas
    v.push(section(p, "Tus nubes conectadas"));
    if !snap.loaded {
        v.push(card(p, L::Loader, "Comprobando nubes configuradas…", Some("Consultando rclone y unidades montadas en segundo plano."), div().into_any_element()));
    } else if snap.remotes.is_empty() {
        v.push(card(
            p,
            L::CloudOff,
            "Aún no hay nubes configuradas en rclone",
            Some("Elige un proveedor abajo para conectarlo en un paso."),
            button("cloud-empty-gdrive", p, "Conectar Google Drive", |_, _| gdrive::connect_wizard()),
        ));
    } else {
        for (idx, (remote, mounted_letter, autostart, quota)) in snap.remotes.iter().enumerate() {
            let r_name = remote.name.clone();
            let vol = remote.default_volname();
            let logo = if remote.is_google_drive() { gdrive::logo_image(32) } else { None };
            let subtitle = match mounted_letter {
                Some(l) => format!("{} · Montado en {l}:\\", remote.provider_label()),
                None => format!("{} · Remoto \"{}\" · Listo para montar", remote.provider_label(), remote.name),
            };
            let quota_line = quota.map(|q| {
                let frac = q.used_fraction();
                let pct = (frac * 100.).round() as u32;
                let bar_color = if frac > 0.9 { p.danger } else { p.accent };
                let label = format!(
                    "{} libres de {} ({}% usado)",
                    rf_core::format::size(q.free),
                    rf_core::format::size(q.total),
                    pct
                );
                v_flex()
                    .w_full()
                    .gap(px(4.))
                    .pt(px(4.))
                    .child(
                        div()
                            .h(px(4.))
                            .w_full()
                            .rounded_full()
                            .bg(p.pressed)
                            .child(div().h_full().rounded_full().bg(bar_color).w(relative(frac.max(0.01)))),
                    )
                    .child(div().text_xs().text_color(p.text_tertiary).child(label))
            });
            let mount_btn = match mounted_letter {
                Some(_) => {
                    let id = SharedString::from(format!("cloud-unmount-{idx}"));
                    button(id, p, "Desmontar", |_, cx| {
                        gdrive::unmount_rclone();
                        refresh_async(cx);
                    })
                }
                None => {
                    let id = SharedString::from(format!("cloud-mount-{idx}"));
                    let rn = r_name.clone();
                    let vl = vol.clone();
                    button(id, p, "Montar", move |_, cx| {
                        gdrive::mount_remote_with_label(rn.clone(), vl.clone());
                        refresh_async(cx);
                    })
                }
            };
            let auto_id = SharedString::from(format!("cloud-auto-{idx}"));
            let rn_auto = r_name.clone();
            let vl_auto = vol.clone();
            let auto_on = *autostart;
            let auto_switch = switch(auto_id, p, auto_on, move |_, cx| {
                gdrive::set_autostart(rn_auto.clone(), vl_auto.clone(), !auto_on);
                let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
                if let Some(item) = s.remotes.iter_mut().find(|(rr, _, _, _)| rr.name == rn_auto) {
                    item.2 = !auto_on;
                }
                drop(s);
                crate::refresh_active_window(cx);
            });
            v.push(
                h_flex()
                    .w_full()
                    .px_4()
                    .py_3()
                    .gap_3()
                    .items_center()
                    .rounded(theme::RADIUS)
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(p.divider)
                    .child(match logo {
                        Some(im) => img(im).size(px(20.)).object_fit(ObjectFit::Contain).flex_shrink_0().into_any_element(),
                        None => Icon::new(remote.icon()).size(px(18.)).text_color(p.accent).flex_shrink_0().into_any_element(),
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(p.text).child(vol.clone()))
                                    .when(mounted_letter.is_some(), |d| d.child(status_pill(p, true, "Activa", ""))),
                            )
                            .child(div().text_xs().text_color(p.text_secondary).child(subtitle))
                            .when_some(quota_line, |d, el| d.child(el)),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().text_xs().text_color(p.text_secondary).child("Auto-montar"))
                            .child(auto_switch),
                    )
                    .child(mount_btn)
                    .into_any_element(),
            );
        }
        // Aero Profile card: 1-click cloud backup & restore for settings, AeroSpaces, AeroRules & tags
        if let Some((first_remote, _, _, _)) = snap.remotes.first() {
            let r_backup = first_remote.name.clone();
            let all_remote_names: Vec<String> = snap.remotes.iter().map(|(r, _, _, _)| r.name.clone()).collect();
            let subtitle = if all_remote_names.len() == 1 {
                format!("Respalda settings.toml, AeroSpaces, AeroRules y etiquetas en {}:AeroFiles-Profile", all_remote_names[0])
            } else {
                format!(
                    "Respalda settings.toml, AeroSpaces, AeroRules y etiquetas ({} remotos disponibles · AeroFiles-Profile)",
                    all_remote_names.len()
                )
            };
            let last_bk = crate::profile_sync::last_backup_label();
            v.push(
                h_flex()
                    .w_full()
                    .px_4()
                    .py_3()
                    .gap_3()
                    .items_center()
                    .rounded(theme::RADIUS)
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(p.divider)
                    .child(Icon::new(L::CloudUpload).size(px(18.)).text_color(p.accent).flex_shrink_0())
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(p.text).child("Aero Profile (Sincronización)"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.text_secondary)
                                    .child(subtitle),
                            )
                            .when_some(last_bk, |d, lbl| {
                                d.child(div().text_xs().text_color(p.text_tertiary).child(lbl))
                            }),
                    )
                    .child(button("aero-profile-backup", p, "Respaldar", move |window, cx| {
                        let r = r_backup.clone();
                        let h = window.window_handle();
                        let task = cx.background_executor().spawn(async move {
                            let res = crate::profile_sync::backup_to_remote(&r);
                            (r, res)
                        });
                        cx.spawn(async move |cx| {
                            let (remote_name, res) = task.await;
                            let _ = h.update(cx, |_, window, cx| match res {
                                Ok(n) => {
                                    cx.refresh_windows();
                                    crate::prompt::notice(
                                        "Aero Profile",
                                        format!("Perfil respaldado ({n} archivos) en «{remote_name}»."),
                                        window,
                                        cx,
                                    );
                                }
                                Err(e) => crate::prompt::notice(
                                    "Aero Profile",
                                    format!("No se pudo respaldar el perfil en «{remote_name}»: {e}"),
                                    window,
                                    cx,
                                ),
                            });
                        })
                        .detach();
                    }))
                    .child(button("aero-profile-restore", p, "Restaurar", move |window, cx| {
                        crate::profile_sync::prompt_restore_from_remotes(all_remote_names.clone(), window, cx);
                    }))
                    .into_any_element(),
            );
        }
    }

    // 3. Conectar nueva nube
    v.push(section(p, "Conectar nueva nube"));
    v.push(provider_card(p, "cloud-add-gdrive", "Google Drive", "Cuenta personal o de trabajo vía OAuth en el navegador", "drive", "gdrive", L::Cloud, true));
    v.push(provider_card(p, "cloud-add-dropbox", "Dropbox", "Sincronización y acceso bajo demanda con rclone", "dropbox", "dropbox", L::Cloud, false));
    v.push(provider_card(p, "cloud-add-mega", "MEGA", "Almacenamiento cifrado montado como disco virtual", "mega", "mega", L::ShieldCheck, false));
    v.push(provider_card(p, "cloud-add-onedrive", "OneDrive (rclone)", "Útil para cuentas adicionales sin la app oficial", "onedrive", "onedrive", L::Cloud, false));
    v.push(provider_card(p, "cloud-add-nextcloud", "Nextcloud / WebDAV", "Servidores propios, ownCloud, Koofr y WebDAV", "webdav", "nextcloud", L::Globe, false));
    v.push(provider_card(p, "cloud-add-sftp", "SFTP", "Conecta servidores Linux o NAS por SSH como unidad", "sftp", "sftp", L::Server, false));

    v
}
