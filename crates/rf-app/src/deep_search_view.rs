//! Aero Deep Search modal (`Ctrl+Alt+F` / Command Palette):
//! streaming content + natural filter search (`ext:rs`, `size:>100MB`, `modified:<7d`, `content:"texto"`)
//! backed by `rf_core::deep_search` (`ignore` + `grep-searcher`) with live cancellation.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::deep_search::{self, ContentMatch, DeepSearchQuery};

use crate::theme::{self, Palette};

pub enum DeepSearchEvent {
    Close,
    Reveal(PathBuf),
}

pub struct DeepSearchView {
    root: PathBuf,
    query: Entity<InputState>,
    results: Vec<ContentMatch>,
    searching: bool,
    status: String,
    error: Option<String>,
    use_regex: bool,
    respect_gitignore: bool,
    cancel: Arc<AtomicBool>,
    generation: u64,
    _sub: Subscription,
    _debounce: Option<Task<()>>,
}

impl Drop for DeepSearchView {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl EventEmitter<DeepSearchEvent> for DeepSearchView {}

impl DeepSearchView {
    pub fn new(root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("ej: ext:rs size:<1MB content:\"async fn\" o modified:<7d")
        });
        let sub = cx.subscribe_in(&query, window, |this, _, ev: &InputEvent, _, cx| {
            match ev {
                InputEvent::Change => this.schedule_search(cx),
                InputEvent::PressEnter { .. } => this.run_search(cx),
                _ => {}
            }
        });
        query.update(cx, |s, cx| s.focus(window, cx));
        Self {
            root,
            query,
            results: Vec::new(),
            searching: false,
            status: "Escribe filtros naturales (ext:, size:>, modified:<7d, content:\"...\").".to_string(),
            error: None,
            use_regex: false,
            respect_gitignore: true,
            cancel: Arc::new(AtomicBool::new(false)),
            generation: 0,
            _sub: sub,
            _debounce: None,
        }
    }

    fn schedule_search(&mut self, cx: &mut Context<Self>) {
        self._debounce = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(220)).await;
            let _ = this.update(cx, |view, cx| view.run_search(cx));
        }));
    }

    fn run_search(&mut self, cx: &mut Context<Self>) {
        self.cancel.store(true, Ordering::Relaxed);
        self.generation = self.generation.wrapping_add(1);
        let search_gen = self.generation;

        let raw = self.query.read(cx).value().to_string();
        if raw.trim().is_empty() {
            self.results.clear();
            self.searching = false;
            self.error = None;
            self.status = "Escribe un filtro o texto para buscar.".to_string();
            cx.notify();
            return;
        }

        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        self.results.clear();
        self.error = None;
        self.searching = true;
        self.status = "Buscando…".to_string();
        cx.notify();

        let mut q = DeepSearchQuery::new(self.root.clone(), &raw);
        q.use_regex = self.use_regex;
        q.respect_gitignore = self.respect_gitignore;

        let (tx, mut rx) = futures::channel::mpsc::unbounded::<Vec<ContentMatch>>();
        let (err_tx, err_rx) = futures::channel::oneshot::channel::<Result<usize, String>>();
        let cancel_worker = cancel.clone();

        std::thread::Builder::new()
            .name("aero-deep-search".into())
            .spawn(move || {
                // Detect SSD vs spinning disk off the UI thread so HDDs stay single-threaded.
                let cpus = std::thread::available_parallelism().map_or(4, |n| n.get());
                #[cfg(windows)]
                let penalty = rf_win::drives::seek_penalty(&q.root);
                #[cfg(not(windows))]
                let penalty: Option<bool> = None;
                q.threads = deep_search::recommended_threads(penalty, cpus);

                let (hit_tx, hit_rx) = std::sync::mpsc::sync_channel::<ContentMatch>(512);
                let res = std::thread::scope(|scope| {
                    let cancel_s = cancel_worker.clone();
                    let worker = scope.spawn(move || deep_search::search_stream(&q, cancel_s, hit_tx));
                    let mut batch = Vec::with_capacity(24);
                    let mut last_flush = Instant::now();
                    for m in hit_rx {
                        batch.push(m);
                        if batch.len() >= 24 || last_flush.elapsed() >= Duration::from_millis(60) {
                            let _ = tx.unbounded_send(std::mem::take(&mut batch));
                            last_flush = Instant::now();
                        }
                    }
                    if !batch.is_empty() {
                        let _ = tx.unbounded_send(batch);
                    }
                    worker.join().unwrap_or_else(|_| Err("Error interno en búsqueda paralela".to_string()))
                });
                let _ = err_tx.send(res);
            })
            .ok();

        cx.spawn(async move |this, cx| {
            use futures::StreamExt;
            while let Some(chunk) = rx.next().await {
                if this
                    .update(cx, |v, cx| {
                        if v.generation != search_gen {
                            return;
                        }
                        v.results.extend(chunk);
                        v.status = format!("{} coincidencia(s)…", v.results.len());
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            if let Ok(res) = err_rx.await {
                let _ = this.update(cx, |v, cx| {
                    if v.generation != search_gen {
                        return;
                    }
                    v.searching = false;
                    match res {
                        Ok(total) => {
                            v.status = if total == 0 {
                                "Sin coincidencias.".to_string()
                            } else if total >= 1000 {
                                format!("{total} coincidencias (límite alcanzado).")
                            } else {
                                format!("{total} coincidencia(s) encontradas.")
                            };
                        }
                        Err(e) => {
                            v.error = Some(e);
                            v.status = "Revisa la expresión de búsqueda.".to_string();
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn apply_chip(&mut self, snippet: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |s, cx| {
            let cur = s.value().to_string();
            let next = if cur.trim().is_empty() {
                snippet.to_string()
            } else {
                format!("{} {snippet}", cur.trim_end())
            };
            s.set_value(next, window, cx);
            s.focus(window, cx);
        });
        self.run_search(cx);
    }
}

impl Render for DeepSearchView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let root_label = self.root.display().to_string();
        let n = self.results.len();

        let chip = |id: &'static str, label: &'static str, active: bool, on_click: Box<dyn Fn(&mut DeepSearchView, &mut Window, &mut Context<DeepSearchView>)>| {
            div()
                .id(id)
                .px_2p5()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .text_xs()
                .cursor_pointer()
                .border_1()
                .border_color(if active { p.accent } else { p.divider })
                .bg(if active { p.accent.opacity(0.16) } else { p.tile_bg })
                .text_color(if active { p.accent } else { p.text_secondary })
                .hover(|s| s.text_color(p.text).border_color(p.accent.opacity(0.6)))
                .on_click(cx.listener(move |this, _, window, cx| on_click(this, window, cx)))
                .child(label)
        };

        let header = h_flex()
            .px_4()
            .py_3()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(p.divider)
            .child(Icon::new(L::Search).size(px(16.)).text_color(p.accent))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Búsqueda profunda AeroFiles"))
                    .child(div().text_xs().text_color(p.text_secondary).truncate().child(root_label)),
            )
            .child(
                div()
                    .id("ds-close")
                    .size(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme::RADIUS_SM)
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .child(Icon::new(L::X).size(px(14.)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.cancel.store(true, Ordering::Relaxed);
                        cx.emit(DeepSearchEvent::Close);
                    })),
            );

        let controls = v_flex()
            .px_4()
            .py_3()
            .gap_2()
            .border_b_1()
            .border_color(p.divider)
            .child(crate::text_menu::input(&self.query))
            .child(
                h_flex()
                    .gap_1p5()
                    .flex_wrap()
                    .items_center()
                    .child(chip("ds-c-rs", "ext:rs", false, Box::new(|this, w, cx| this.apply_chip("ext:rs", w, cx))))
                    .child(chip("ds-c-big", "size:>100MB", false, Box::new(|this, w, cx| this.apply_chip("size:>100MB", w, cx))))
                    .child(chip("ds-c-mod", "modified:<7d", false, Box::new(|this, w, cx| this.apply_chip("modified:<7d", w, cx))))
                    .child(chip("ds-c-txt", "content:\"\"", false, Box::new(|this, w, cx| this.apply_chip("content:\"TODO\"", w, cx))))
                    .child(div().flex_1())
                    .child(chip(
                        "ds-regex",
                        "Regex",
                        self.use_regex,
                        Box::new(|this, _, cx| {
                            this.use_regex = !this.use_regex;
                            this.run_search(cx);
                        }),
                    ))
                    .child(chip(
                        "ds-git",
                        "Respetar .gitignore",
                        self.respect_gitignore,
                        Box::new(|this, _, cx| {
                            this.respect_gitignore = !this.respect_gitignore;
                            this.run_search(cx);
                        }),
                    )),
            );

        let root_for_rel = self.root.clone();
        let list = uniform_list(
            "ds-results",
            n,
            cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                let p = Palette::for_window(window);
                range
                    .map(|i| {
                        let m = this.results[i].clone();
                        let rel = m
                            .path
                            .strip_prefix(&root_for_rel)
                            .unwrap_or(&m.path)
                            .display()
                            .to_string();
                        let line_badge = m.line_number.map(|l| format!(":{l}")).unwrap_or_default();
                        let size_str = rf_core::format::size(m.file_size);
                        let reveal_path = m.path.clone();
                        v_flex()
                            .id(("ds-row", i))
                            .w_full()
                            .px_3()
                            .py_1p5()
                            .gap_0p5()
                            .rounded(theme::RADIUS_SM)
                            .cursor_pointer()
                            .hover(|s| s.bg(p.hover))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(DeepSearchEvent::Reveal(reveal_path.clone()));
                            }))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(p.text)
                                            .child(format!("{rel}{line_badge}")),
                                    )
                                    .child(div().text_xs().text_color(p.text_tertiary).child(size_str)),
                            )
                            .when(!m.snippet.is_empty(), |d| {
                                d.child(
                                    div()
                                        .w_full()
                                        .truncate()
                                        .text_xs()
                                        .font_family("Cascadia Mono")
                                        .text_color(p.text_secondary)
                                        .child(m.snippet),
                                )
                            })
                            .into_any_element()
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .p_1p5();

        let footer = h_flex()
            .px_4()
            .py_2p5()
            .gap_2()
            .items_center()
            .border_t_1()
            .border_color(p.divider)
            .text_xs()
            .child(
                div()
                    .flex_1()
                    .text_color(if self.error.is_some() { p.danger } else { p.text_secondary })
                    .child(self.error.clone().unwrap_or_else(|| self.status.clone())),
            )
            .when(self.searching, |d| {
                d.child(
                    div()
                        .id("ds-stop")
                        .px_2p5()
                        .py_1()
                        .rounded(theme::RADIUS_SM)
                        .bg(p.hover)
                        .cursor_pointer()
                        .text_color(p.text)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cancel.store(true, Ordering::Relaxed);
                            this.searching = false;
                            this.status = format!("Búsqueda detenida ({} resultados).", this.results.len());
                            cx.notify();
                        }))
                        .child("Detener"),
                )
            });

        v_flex()
            .w(px(760.))
            .h(px(540.))
            .rounded(px(12.))
            .overflow_hidden()
            .bg(p.card_bg)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .text_color(p.text)
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" && !ev.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    this.cancel.store(true, Ordering::Relaxed);
                    cx.emit(DeepSearchEvent::Close);
                }
            }))
            .child(header)
            .child(controls)
            .child(list)
            .child(footer)
    }
}
