//! Bulk rename dialog card (Files' "Bulk rename", improved): find & replace (plain/regex),
//! pattern with counter, case change, prefix/suffix. Live preview with conflict highlighting;
//! Apply is disabled while any conflict exists. Renames run on a background thread using a
//! swap-safe two-phase scheme (`rf_core::rename::plan`).
//!
//! Embed: `cx.new(|cx| BulkRename::new(paths, window, cx))`, subscribe to [`BulkRenameEvent::Close`].
//! The view renders only the 720x520 card; the caller positions it as an overlay.
#![allow(dead_code)]

use crate::t;
use std::collections::HashSet;
use std::path::PathBuf;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::rename::{self, CaseKind, CleanOptions, Mode, RenameError, RenameItem, RenameSpec, SpaceReplace};

use crate::theme::{self, Palette};

pub enum BulkRenameEvent {
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Find,
    Pattern,
    Case,
    Affix,
    Clean,
}

pub struct BulkRename {
    dir: PathBuf,
    names: Vec<String>,
    items: Vec<RenameItem>,
    siblings: Vec<String>,
    tab: Tab,
    find: Entity<InputState>,
    replace: Entity<InputState>,
    pattern: Entity<InputState>,
    start: Entity<InputState>,
    step: Entity<InputState>,
    prefix: Entity<InputState>,
    suffix: Entity<InputState>,
    case_insensitive: bool,
    regex: bool,
    include_ext: bool,
    case_kind: CaseKind,
    clean: CleanOptions,
    excluded: HashSet<usize>,
    results: Vec<Result<String, RenameError>>,
    meta_ready: bool,
    applying: bool,
    errors: Vec<String>,
    _subs: Vec<Subscription>,
    _task: Option<Task<()>>,
}

impl EventEmitter<BulkRenameEvent> for BulkRename {}

pub(crate) fn can_bulk_rename(paths: &[PathBuf]) -> bool {
    let Some(dir) = paths.first().and_then(|p| p.parent()).filter(|d| !d.as_os_str().is_empty()) else {
        return false;
    };
    paths.len() >= 2
        && !rf_win::ftp::is_remote(dir)
        && !crate::archive_view::is_browsable_path_by_name(dir)
        && paths.iter().all(|p| p.parent() == Some(dir))
}

pub fn new(paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<BulkRename>) -> BulkRename {
    BulkRename::new(paths, window, cx)
}

impl BulkRename {
    pub fn new(paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dir = paths.first().and_then(|p| p.parent()).map(|p| p.to_path_buf()).unwrap_or_default();
        // Names are known immediately; metadata (dates) and siblings (conflict checks) are read
        // in the background so opening the dialog never touches the disk on the UI thread.
        let names: Vec<String> =
            paths.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
        let items: Vec<RenameItem> = names.iter().map(|n| RenameItem::new(n.clone(), false, 0)).collect();
        let siblings: Vec<String> = Vec::new();
        let (paths2, dir2, names2) = (paths.clone(), dir.clone(), names.clone());
        let meta = cx.background_spawn(async move {
            let items: Vec<RenameItem> = paths2
                .iter()
                .zip(&names2)
                .map(|(p, name)| {
                    let ms_of = |t: std::io::Result<std::time::SystemTime>| {
                        t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0)
                    };
                    let (is_dir, ms, created) = std::fs::metadata(p).map(|m| (m.is_dir(), ms_of(m.modified()), ms_of(m.created()))).unwrap_or((false, 0, 0));
                    RenameItem::new(name.clone(), is_dir, ms).with_created(created)
                })
                .collect();
            let batch: HashSet<String> = names2.iter().map(|n| n.to_lowercase()).collect();
            let siblings: Vec<String> = std::fs::read_dir(&dir2)
                .map(|rd| {
                    rd.flatten()
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .filter(|n| !batch.contains(&n.to_lowercase()))
                        .collect()
                })
                .unwrap_or_default();
            (items, siblings)
        });
        cx.spawn(async move |this, cx| {
            let (items, siblings) = meta.await;
            let _ = this.update(cx, |b, cx| {
                b.items = items;
                b.siblings = siblings;
                b.meta_ready = true;
                b.recompute(cx);
            });
        })
        .detach();

        let mk = |window: &mut Window, cx: &mut Context<Self>, ph: &'static str, val: &'static str| {
            cx.new(|cx| InputState::new(window, cx).placeholder(ph).default_value(val))
        };
        let find = mk(window, cx, t!("Aranacak metin"), "");
        let replace = mk(window, cx, t!("Yerine yazılacak"), "");
        let pattern = mk(window, cx, t!("Tatil_{n:03}"), "{name}_{n:02}");
        let start = mk(window, cx, "1", "1");
        let step = mk(window, cx, "1", "1");
        let prefix = mk(window, cx, t!("Önek"), "");
        let suffix = mk(window, cx, t!("Sonek"), "");

        let mut subs = Vec::new();
        for input in [&find, &replace, &pattern, &start, &step, &prefix, &suffix] {
            subs.push(cx.subscribe_in(input, window, |this, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.recompute(cx);
                }
            }));
        }
        find.update(cx, |s, cx| s.focus(window, cx));

        let mut this = Self {
            dir,
            names,
            items,
            siblings,
            tab: Tab::Find,
            find,
            replace,
            pattern,
            start,
            step,
            prefix,
            suffix,
            case_insensitive: true,
            regex: false,
            include_ext: false,
            case_kind: CaseKind::Lower,
            clean: CleanOptions::default(),
            excluded: HashSet::new(),
            results: Vec::new(),
            meta_ready: false,
            applying: false,
            errors: Vec::new(),
            _subs: subs,
            _task: None,
        };
        this.recompute(cx);
        this
    }

    fn spec(&self, cx: &App) -> RenameSpec {
        let text = |e: &Entity<InputState>| e.read(cx).value().to_string();
        let num = |e: &Entity<InputState>| text(e).trim().parse::<i64>().unwrap_or(1);
        let mode = match self.tab {
            Tab::Find => Mode::FindReplace {
                find: text(&self.find),
                replace: text(&self.replace),
                case_insensitive: self.case_insensitive,
                regex: self.regex,
            },
            Tab::Pattern => Mode::Pattern { pattern: text(&self.pattern), start: num(&self.start), step: num(&self.step) },
            Tab::Case => Mode::Case(self.case_kind),
            Tab::Affix => Mode::PrefixSuffix { prefix: text(&self.prefix), suffix: text(&self.suffix) },
            Tab::Clean => Mode::Clean(self.clean),
        };
        RenameSpec { mode, include_ext: self.include_ext, existing: self.siblings.clone() }
    }

    fn recompute(&mut self, cx: &mut Context<Self>) {
        let spec = self.spec(cx);
        self.results = compute_with_exclusions(&self.items, &self.names, &spec, &self.excluded);
        cx.notify();
    }

    fn conflicts(&self) -> usize {
        self.results.iter().filter(|r| r.is_err()).count()
    }

    fn changed(&self) -> usize {
        self.results.iter().zip(&self.names).filter(|(r, n)| matches!(r, Ok(new) if new != *n)).count()
    }

    fn can_apply(&self) -> bool {
        self.meta_ready && !self.applying && self.errors.is_empty() && self.conflicts() == 0 && self.changed() > 0
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        if !self.can_apply() {
            return;
        }
        let pairs: Vec<(String, String)> = self
            .names
            .iter()
            .zip(&self.results)
            .filter_map(|(o, r)| r.as_ref().ok().map(|n| (o.clone(), n.clone())))
            .collect();
        let dir = self.dir.clone();
        self.applying = true;
        let work = cx.background_spawn(async move { run_plan(&dir, &pairs) });
        self._task = Some(cx.spawn(async move |this, cx| {
            let errors = work.await;
            let _ = this.update(cx, |v, cx| {
                v.applying = false;
                if errors.is_empty() {
                    cx.emit(BulkRenameEvent::Close);
                } else {
                    v.errors = errors;
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}

/// Computes preview results for active rows while treating excluded rows as existing siblings
/// so collisions against kept (excluded) files are always detected.
fn compute_with_exclusions(
    items: &[RenameItem],
    names: &[String],
    spec: &RenameSpec,
    excluded: &HashSet<usize>,
) -> Vec<Result<String, RenameError>> {
    if excluded.is_empty() {
        return rename::compute(items, spec);
    }
    let mut active_indices = Vec::with_capacity(items.len());
    let mut active_items = Vec::with_capacity(items.len());
    let mut active_spec = spec.clone();
    for (idx, it) in items.iter().enumerate() {
        if excluded.contains(&idx) {
            if let Some(name) = names.get(idx) {
                active_spec.existing.push(name.clone());
            }
        } else {
            active_indices.push(idx);
            active_items.push(it.clone());
        }
    }
    let active_results = rename::compute(&active_items, &active_spec);
    let mut full: Vec<Result<String, RenameError>> = names.iter().cloned().map(Ok).collect();
    for (idx, res) in active_indices.into_iter().zip(active_results) {
        if let Some(slot) = full.get_mut(idx) {
            *slot = res;
        }
    }
    full
}

/// Executes the swap-safe plan and records a single atomic `UndoOp::BulkRenamed`.
pub(crate) fn run_plan(dir: &std::path::Path, pairs: &[(String, String)]) -> Vec<String> {
    run_plan_inner(dir, pairs, true)
}

/// Executes the swap-safe plan without pushing to the undo stack (used by undo/redo).
pub(crate) fn run_plan_no_undo(dir: &std::path::Path, pairs: &[(String, String)]) -> Vec<String> {
    run_plan_inner(dir, pairs, false)
}

fn run_plan_inner(dir: &std::path::Path, pairs: &[(String, String)], record_undo: bool) -> Vec<String> {
    // Revalidate on disk right before executing so a file created after opening the modal
    // cannot collide mid-batch.
    let olds: HashSet<String> = pairs.iter().map(|(o, _)| o.to_lowercase()).collect();
    for (old, new) in pairs {
        if old == new {
            continue;
        }
        if !olds.contains(&new.to_lowercase()) && std::fs::symlink_metadata(dir.join(new)).is_ok() {
            return vec![format!("{old} → {new}: {}", crate::i18n::td(&RenameError::Exists.to_string()))];
        }
    }

    let pid = std::process::id();
    let tmp = |i: usize| {
        let mut n = 0;
        loop {
            let name = format!("~rf{pid}_{i}_{n}.tmp");
            if std::fs::symlink_metadata(dir.join(&name)).is_err() {
                return name;
            }
            n += 1;
        }
    };
    let temps = std::cell::RefCell::new(std::collections::HashMap::<usize, String>::new());
    let steps = rename::plan(pairs, |i| temps.borrow_mut().entry(i).or_insert_with(|| tmp(i)).clone());
    let temp_names: HashSet<String> = temps.borrow().values().cloned().collect();
    let mut orig_of_tmp = std::collections::HashMap::<String, String>::new();
    for s in &steps {
        if temp_names.contains(&s.to) {
            orig_of_tmp.insert(s.to.clone(), s.from.clone());
        }
    }
    let mut errors = Vec::new();
    let mut succeeded: Vec<(String, String)> = Vec::new();
    let mut dead: HashSet<String> = HashSet::new(); // temp names that never got created
    for s in steps {
        if dead.contains(&s.from) {
            continue;
        }
        if let Err(e) = rf_win::fileops::rename_no_replace(&dir.join(&s.from), &dir.join(&s.to)) {
            let shown = orig_of_tmp.get(&s.from).unwrap_or(&s.from);
            errors.push(format!("{shown} → {}: {e}", s.to));
            if orig_of_tmp.contains_key(&s.to) {
                dead.insert(s.to.clone());
            } else if let Some(orig) = orig_of_tmp.get(&s.from) {
                // moving back in failed: put the file back under its original name without replacing anything
                if let Err(re) = rf_win::fileops::rename_no_replace(&dir.join(&s.from), &dir.join(orig)) {
                    errors.push(format!("{orig} (kept as {}): {re}", s.from));
                }
            }
        } else if !temp_names.contains(&s.to) {
            let from = orig_of_tmp.get(&s.from).cloned().unwrap_or_else(|| s.from.clone());
            succeeded.push((from, s.to));
        }
    }
    if record_undo && !succeeded.is_empty() {
        crate::undo::push(crate::undo::UndoOp::BulkRenamed { dir: dir.to_path_buf(), pairs: succeeded });
    }
    errors
}

fn checkbox(id: &'static str, label: &'static str, on: bool, p: &Palette) -> Stateful<Div> {
    h_flex()
        .id(id)
        .gap_2()
        .items_center()
        .cursor_pointer()
        .text_sm()
        .child(
            div()
                .size(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .border_1()
                .border_color(if on { p.accent } else { p.text_tertiary })
                .when(on, |d| d.bg(p.accent))
                .when(on, |d| d.child(Icon::new(L::Check).size(px(12.)).text_color(p.accent_text))),
        )
        .child(label)
}

fn chip(id: impl Into<ElementId>, label: &'static str, on: bool, p: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .px_3()
        .py_1()
        .rounded(theme::RADIUS_SM)
        .text_sm()
        .cursor_pointer()
        .when(on, |d| d.bg(p.card_bg).text_color(p.text).shadow_sm())
        .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.text_color(p.text)))
        .child(label)
}

fn button(id: &'static str, label: &'static str, primary: bool, enabled: bool, p: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(32.))
        .px_4()
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::RADIUS_SM)
        .text_sm()
        .when(primary, |d| d.bg(p.accent).text_color(p.accent_text).border_2().border_color(transparent_black()))
        .when(!primary, |d| d.bg(p.hover))
        .when(enabled && primary, |d| d.cursor_pointer().hover(|s| p.dialog_primary_hover(s)).active(|s| s.bg(p.dialog_colored_button(p.accent, true))))
        .when(enabled && !primary, |d| d.cursor_pointer().hover(|s| s.bg(p.dialog_button_hover())).active(|s| s.bg(p.dialog_button_pressed())))
        .when(!enabled, |d| d.opacity(0.45))
        .child(label)
}

fn field(label: &'static str, input: &Entity<InputState>, p: &Palette) -> Div {
    v_flex()
        .gap_1()
        .flex_1()
        .min_w_0()
        .child(div().text_xs().text_color(p.text_secondary).child(label))
        .child(crate::text_menu::input(input))
}

impl Render for BulkRename {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let conflicts = self.conflicts();
        let changed = self.changed();
        let can_apply = self.can_apply();
        let has_errors = !self.errors.is_empty();

        let header = h_flex()
            .px_4()
            .py_3()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(p.divider)
            .child(Icon::new(L::List).size(px(18.)).text_color(p.text_secondary))
            .child(
                v_flex()
                    .flex_1()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Aero Rename"))
                    .child(div().text_xs().text_color(p.text_secondary).child(crate::i18n::items(self.names.len().saturating_sub(self.excluded.len())))),
            )
            .child(
                div()
                    .id("br-close")
                    .size(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme::RADIUS_SM)
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .child(Icon::new(L::X).size(px(14.)))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(BulkRenameEvent::Close))),
            );

        // Mode segmented control
        let tabs = [
            (Tab::Find, t!("Bul ve değiştir")),
            (Tab::Pattern, t!("Desen")),
            (Tab::Case, t!("Büyük/küçük harf")),
            (Tab::Affix, t!("Önek/sonek")),
            (Tab::Clean, "Limpiar"),
        ];
        let mut seg = h_flex().p_0p5().gap_0p5().rounded(theme::RADIUS).bg(p.hover);
        for (i, (t, label)) in tabs.into_iter().enumerate() {
            seg = seg.child(chip(("br-tab", i), label, self.tab == t, &p).on_click(cx.listener(move |this, _, _, cx| {
                this.tab = t;
                this.recompute(cx);
            })));
        }

        let controls: AnyElement = match self.tab {
            Tab::Find => v_flex()
                .gap_2()
                .child(h_flex().gap_3().child(field(t!("Bul"), &self.find, &p)).child(field(t!("Değiştir"), &self.replace, &p)))
                .child(
                    h_flex()
                        .gap_4()
                        .child(checkbox("br-ci", t!("Büyük/küçük harfe duyarsız"), self.case_insensitive, &p).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.case_insensitive = !this.case_insensitive;
                                this.recompute(cx);
                            }),
                        ))
                        .child(checkbox("br-re", t!("Düzenli ifade (regex, $1 grupları)"), self.regex, &p).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.regex = !this.regex;
                                this.recompute(cx);
                            },
                        ))),
                )
                .into_any_element(),
            Tab::Pattern => v_flex()
                .gap_2()
                .child(
                    h_flex()
                        .gap_3()
                        .child(field(t!("Desen"), &self.pattern, &p))
                        .child(div().w(px(80.)).child(field(t!("Başlangıç"), &self.start, &p)))
                        .child(div().w(px(80.)).child(field(t!("Adım"), &self.step, &p))),
                )
                // the parts a pattern is made of, one click each (issue 435: a number, today's date, the dates of the file)
                .child({
                    let mut row = h_flex().gap_1().flex_wrap().items_center().child(div().text_xs().text_color(p.text_secondary).mr_1().child(t!("Ekle:")));
                    for (i, (label, token)) in [
                        (t!("Sıra numarası"), "{n:02}"),
                        (t!("Özgün ad"), "{name}"),
                        (t!("Bugünün tarihi"), "{today}"),
                        (t!("Oluşturma tarihi"), "{created}"),
                        (t!("Değiştirme tarihi"), "{date}"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        row = row.child(chip(("br-ins", i), label, false, &p).on_click(cx.listener(move |this, _, window, cx| {
                            this.pattern.update(cx, |s, cx| {
                                // (after something, with a "_" between unless it already ends with a separator)
                                let now = s.value().to_string();
                                let sep = if now.is_empty() || now.ends_with(['_', '-', ' ', '.', '(', '[']) { "" } else { "_" };
                                let v = format!("{now}{sep}{token}");
                                s.set_value(v, window, cx);
                            });
                            this.recompute(cx);
                        })));
                    }
                    row
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_secondary)
                        .child(t!("{n} sayaç ({n:03} sıfırla doldurur) · {name} özgün ad · {ext} uzantı · {date} değiştirme, {created} oluşturma, {today} bugünün tarihi (YYYY-AA-GG)")),
                )
                .into_any_element(),
            Tab::Case => {
                let mut row = h_flex().p_0p5().gap_0p5().rounded(theme::RADIUS).bg(p.hover).w_auto();
                for (i, (k, label)) in [(CaseKind::Lower, t!("küçük harf")), (CaseKind::Upper, t!("BÜYÜK HARF")), (CaseKind::Title, t!("Başlık Düzeni"))]
                    .into_iter()
                    .enumerate()
                {
                    row = row.child(chip(("br-case", i), label, self.case_kind == k, &p).on_click(cx.listener(move |this, _, _, cx| {
                        this.case_kind = k;
                        this.recompute(cx);
                    })));
                }
                h_flex().child(row).into_any_element()
            }
            Tab::Affix => h_flex()
                .gap_3()
                .child(field(t!("Önek"), &self.prefix, &p))
                .child(field(t!("Sonek (uzantıdan önce)"), &self.suffix, &p))
                .into_any_element(),
            Tab::Clean => {
                let mut sp_row = h_flex().p_0p5().gap_0p5().rounded(theme::RADIUS).bg(p.hover).w_auto();
                for (i, (sp, label)) in [
                    (SpaceReplace::Keep, "Mantener espacios"),
                    (SpaceReplace::Underscore, "Espacios → _"),
                    (SpaceReplace::Dash, "Espacios → -"),
                    (SpaceReplace::Remove, "Quitar espacios"),
                ]
                .into_iter()
                .enumerate()
                {
                    sp_row = sp_row.child(chip(("br-sp", i), label, self.clean.spaces == sp, &p).on_click(cx.listener(move |this, _, _, cx| {
                        this.clean.spaces = sp;
                        this.recompute(cx);
                    })));
                }
                v_flex()
                    .gap_2()
                    .child(h_flex().child(sp_row))
                    .child(
                        h_flex()
                            .gap_4()
                            .flex_wrap()
                            .child(checkbox("br-acc", "Quitar acentos / ñ", self.clean.strip_accents, &p).on_click(cx.listener(|this, _, _, cx| {
                                this.clean.strip_accents = !this.clean.strip_accents;
                                this.recompute(cx);
                            })))
                            .child(checkbox("br-sym", "Quitar símbolos (% # & !)", self.clean.strip_special, &p).on_click(cx.listener(|this, _, _, cx| {
                                this.clean.strip_special = !this.clean.strip_special;
                                this.recompute(cx);
                            })))
                            .child(checkbox("br-col", "Colapsar separadores", self.clean.collapse_separators, &p).on_click(cx.listener(|this, _, _, cx| {
                                this.clean.collapse_separators = !this.clean.collapse_separators;
                                this.recompute(cx);
                            }))),
                    )
                    .into_any_element()
            }
        };

        let options = h_flex().items_center().child(
            checkbox("br-ext", t!("Uzantıyı da değiştir"), self.include_ext, &p).on_click(cx.listener(|this, _, _, cx| {
                this.include_ext = !this.include_ext;
                this.recompute(cx);
            })),
        );

        let top = v_flex().px_4().py_3().gap_3().child(h_flex().child(seg)).child(controls).child(options);

        let list_head = h_flex()
            .px_4()
            .py_1()
            .gap_2()
            .text_xs()
            .text_color(p.text_secondary)
            .border_t_1()
            .border_b_1()
            .border_color(p.divider)
            .child(div().flex_1().child(t!("Eski ad")))
            .child(div().w(px(16.)))
            .child(div().flex_1().child(t!("Yeni ad")));

        let n = self.names.len();
        let list = uniform_list(
            "br-rows",
            n,
            cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                let p = Palette::for_window(window);
                range
                    .map(|i| {
                        let old = this.names[i].clone();
                        let included = !this.excluded.contains(&i);
                        let (new_text, err, changed) = match &this.results[i] {
                            Ok(nn) => (nn.clone(), None, included && *nn != old),
                            Err(e) => (String::new(), Some(crate::i18n::td(&e.to_string())), false),
                        };
                        let bad = included && err.is_some();
                        h_flex()
                            .id(("br-row", i))
                            .w_full()
                            .h(px(28.))
                            .px_3()
                            .gap_2()
                            .items_center()
                            .rounded(theme::RADIUS_SM)
                            .text_sm()
                            .when(!included, |d| d.opacity(0.45))
                            .when(bad, |d| d.bg(p.danger.opacity(0.10)))
                            .child(
                                div()
                                    .id(("br-inc", i))
                                    .size(px(15.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(if included { p.accent } else { p.text_tertiary })
                                    .when(included, |d| d.bg(p.accent))
                                    .cursor_pointer()
                                    .when(included, |d| d.child(Icon::new(L::Check).size(px(11.)).text_color(p.accent_text)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if !this.excluded.remove(&i) {
                                            this.excluded.insert(i);
                                        }
                                        this.recompute(cx);
                                    })),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_color(p.text_secondary)
                                    .child(old),
                            )
                            .child(Icon::new(L::ArrowRight).size(px(14.)).text_color(p.text_tertiary))
                            .child(match err {
                                Some(e) => h_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1()
                                    .items_center()
                                    .text_color(p.danger)
                                    .child(Icon::new(L::TriangleAlert).size(px(13.)))
                                    .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(e))
                                    .into_any_element(),
                                None => div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .when(changed, |d| d.text_color(p.text).font_weight(FontWeight::MEDIUM))
                                    .when(!changed, |d| d.text_color(p.text_tertiary))
                                    .child(new_text)
                                    .into_any_element(),
                            })
                            .into_any_element()
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .p_1p5();

        let status = if has_errors {
            format!("{} {}", crate::i18n::items(self.errors.len()), t!("yeniden adlandırılamadı"))
        } else if self.applying {
            t!("Uygulanıyor…").to_string()
        } else if conflicts > 0 {
            format!("{conflicts} {}", t!("çakışma var, düzeltmeden uygulanamaz"))
        } else {
            format!("{} {}", crate::i18n::items(changed), t!("değişecek"))
        };

        let footer = h_flex()
            .px_4()
            .py_3()
            .gap_2()
            .items_center()
            .border_t_1()
            .border_color(p.divider)
            .child(
                div()
                    .flex_1()
                    .text_sm()
                    .text_color(if conflicts > 0 || has_errors { p.danger } else { p.text_secondary })
                    .child(status),
            )
            .child(
                button("br-cancel", if has_errors { t!("Kapat") } else { t!("İptal") }, false, true, &p)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(BulkRenameEvent::Close))),
            )
            .child(button("br-apply", t!("Uygula"), true, can_apply, &p).on_click(cx.listener(|this, _, _, cx| this.apply(cx))));

        let errors_box = has_errors.then(|| {
            v_flex()
                .max_h(px(90.))
                .overflow_hidden()
                .px_4()
                .py_2()
                .gap_0p5()
                .bg(p.danger.opacity(0.10))
                .text_xs()
                .text_color(p.danger)
                .children(self.errors.iter().take(6).map(|e| div().child(crate::i18n::td(e))))
        });

        v_flex()
            .w(px(720.))
            .h(px(520.))
            .rounded(px(12.))
            .overflow_hidden()
            .bg(p.card_bg)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .text_color(p.text)
            // Escape leaves, as in every other dialog (the inputs keep their other keys; a text
            // menu open over an input takes the first Escape for itself)
            .capture_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" && !ev.keystroke.modifiers.modified() && !crate::fluent_menu::is_open(cx) {
                    cx.stop_propagation();
                    cx.emit(BulkRenameEvent::Close);
                }
            }))
            .child(header)
            .child(top)
            .child(list_head)
            .child(list)
            .children(errors_box)
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{can_bulk_rename, run_plan};

    #[test]
    fn can_bulk_rename_requires_at_least_two_same_plain_parent_items() {
        assert!(!can_bulk_rename(&[]));
        assert!(!can_bulk_rename(&[PathBuf::from(r"C:\a\one.txt")]));
        assert!(can_bulk_rename(&[PathBuf::from(r"C:\a\one.txt"), PathBuf::from(r"C:\a\two.txt")]));
        assert!(!can_bulk_rename(&[PathBuf::from(r"C:\a\one.txt"), PathBuf::from(r"C:\b\two.txt")]));
        assert!(!can_bulk_rename(&[PathBuf::from("ftp://host/a/one.txt"), PathBuf::from("ftp://host/a/two.txt")]));
        assert!(!can_bulk_rename(&[PathBuf::from(r"C:\a\pack.zip\one.txt"), PathBuf::from(r"C:\a\pack.zip\two.txt")]));
    }

    #[test]
    fn run_plan_rollback_preserves_files_when_swap_step_fails() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("rf-bulkrename-rollback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), b"alpha").unwrap();
        std::fs::write(dir.join("b.txt"), b"beta").unwrap();
        // Hold a.txt exclusively so moving a.txt -> b.txt (and tmp -> a.txt) fails;
        // rollback must restore b.txt from its temp file without replacing a.txt.
        let _lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(dir.join("a.txt")).unwrap();
        let errs = run_plan(&dir, &[("a.txt".into(), "b.txt".into()), ("b.txt".into(), "a.txt".into())]);
        drop(_lock);
        assert!(!errs.is_empty(), "locked swap must report errors");
        assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"alpha");
        assert_eq!(std::fs::read(dir.join("b.txt")).unwrap(), b"beta");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a4_bulk_rename_55_files_must_push_single_atomic_undo_entry() {
        let _guard = crate::undo::UNDO_TEST_LOCK.lock();
        crate::undo::clear_for_test();
        let dir = std::env::temp_dir().join(format!("rf-bulkrename-a4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut pairs = Vec::with_capacity(55);
        for i in 0..55 {
            let old = format!("f{i:02}.txt");
            let new = format!("g{i:02}.txt");
            std::fs::write(dir.join(&old), b"x").unwrap();
            pairs.push((old, new));
        }
        let errs = run_plan(&dir, &pairs);
        let undo_entries = crate::undo::stack_len_for_test();
        crate::undo::clear_for_test();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(errs.is_empty(), "unexpected errors: {errs:?}");
        assert_eq!(
            undo_entries, 1,
            "un renombrado masivo de 55 archivos debe registrarse como 1 sola entrada atomica de undo (actualmente {undo_entries})"
        );
    }

    #[test]
    fn a4_excluded_row_collision_must_be_detected() {
        use std::collections::HashSet;
        use rf_core::rename::{Mode, RenameItem, RenameSpec};

        // FindReplace "fo" -> "f":
        //   "foo.txt"  -> "fo.txt"
        //   "fooo.txt" -> "foo.txt"
        // When both are included, rename::compute sees 0 conflicts.
        // When row 0 ("foo.txt") is excluded, row 1 ("fooo.txt" -> "foo.txt") collides with kept "foo.txt".
        let items = vec![
            RenameItem::new("foo.txt", false, 0),
            RenameItem::new("fooo.txt", false, 0),
        ];
        let names = vec!["foo.txt".to_string(), "fooo.txt".to_string()];
        let spec = RenameSpec::new(Mode::FindReplace {
            find: "fo".to_string(),
            replace: "f".to_string(),
            case_insensitive: true,
            regex: false,
        });
        let mut excluded = HashSet::new();
        excluded.insert(0usize);
        let res = super::compute_with_exclusions(&items, &names, &spec, &excluded);
        assert!(
            res[1].is_err(),
            "al excluir foo.txt, fooo.txt -> foo.txt debe marcarse como conflicto (resultado actual: {:?})",
            res[1]
        );
    }

    #[test]
    fn a4_bulk_rename_swap_cycle_can_be_undone_atomically() {
        let _guard = crate::undo::UNDO_TEST_LOCK.lock();
        crate::undo::clear_for_test();
        let dir = std::env::temp_dir().join(format!("rf-bulkrename-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), b"alpha").unwrap();
        std::fs::write(dir.join("b.txt"), b"beta").unwrap();

        let pairs = vec![("a.txt".to_string(), "b.txt".to_string()), ("b.txt".to_string(), "a.txt".to_string())];
        assert!(run_plan(&dir, &pairs).is_empty());
        assert_eq!(crate::undo::stack_len_for_test(), 1);
        assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"beta");
        assert_eq!(std::fs::read(dir.join("b.txt")).unwrap(), b"alpha");

        let reversed: Vec<(String, String)> = pairs.into_iter().map(|(a, b)| (b, a)).collect();
        assert!(super::run_plan_no_undo(&dir, &reversed).is_empty());
        assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"alpha");
        assert_eq!(std::fs::read(dir.join("b.txt")).unwrap(), b"beta");

        crate::undo::clear_for_test();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
