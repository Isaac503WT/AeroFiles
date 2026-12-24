//! DirectLook JSON / NDJSON tabular viewer.
//! When a `.json` file is a top-level array of flat objects (or `.ndjson` lines of objects),
//! renders it as a virtualized table (`uniform_list`) with a toggle back to formatted raw JSON.
//! Non-tabular JSON files (nested config objects, huge files > 4 MB) fall through to `TextViewer`.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;
use std::rc::Rc;

use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::look::viewer::{Loaded, Prepared, Probe, Viewer};
use crate::look::viewers::text::TextViewer;

const EXTENSIONS: &[&str] = &["json", "ndjson", "jsonl"];
const READ_MAX: u64 = 4 << 20;
const ROWS_MAX: usize = 2000;
const COLS_MAX: usize = 32;

pub(crate) struct JsonTable {
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
    widths: Vec<usize>,
    more: usize,
    raw_preview: String,
}

#[derive(Default)]
pub struct JsonTableViewer {
    preloaded: Option<Option<JsonTable>>,
    data: Option<Rc<JsonTable>>,
    fallback: Option<Box<TextViewer>>,
    raw_mode: bool,
}

fn cell_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => String::new(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(s) => s.replace(['\r', '\n'], " "),
        other => other.to_string(),
    }
}

pub(crate) fn parse_tabular(text: &str, ndjson: bool) -> Option<JsonTable> {
    let trimmed = text.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return None;
    }
    let objects: Vec<serde_json::Map<String, serde_json::Value>> = if ndjson {
        let mut list = Vec::new();
        for line in trimmed.lines() {
            let l = line.trim();
            if l.is_empty() {
                continue;
            }
            let val: serde_json::Value = serde_json::from_str(l).ok()?;
            list.push(val.as_object()?.clone());
        }
        list
    } else {
        if !trimmed.starts_with('[') {
            return None;
        }
        let val: serde_json::Value = serde_json::from_str(trimmed).ok()?;
        let arr = val.as_array()?;
        if arr.is_empty() {
            return None;
        }
        let mut list = Vec::with_capacity(arr.len());
        for item in arr {
            list.push(item.as_object()?.clone());
        }
        list
    };
    if objects.is_empty() {
        return None;
    }
    let mut keys = BTreeSet::new();
    for obj in objects.iter().take(ROWS_MAX) {
        for k in obj.keys() {
            if keys.len() < COLS_MAX {
                keys.insert(k.clone());
            }
        }
    }
    if keys.is_empty() {
        return None;
    }
    let headers: Vec<String> = keys.into_iter().collect();
    let total = objects.len();
    let shown = total.min(ROWS_MAX);
    let more = total.saturating_sub(shown);
    let mut widths: Vec<usize> = headers.iter().map(|h| h.chars().count().clamp(6, 36)).collect();
    let mut rows = Vec::with_capacity(shown);
    for obj in objects.iter().take(shown) {
        let mut row = Vec::with_capacity(headers.len());
        for (i, h) in headers.iter().enumerate() {
            let txt = obj.get(h).map(cell_text).unwrap_or_default();
            widths[i] = widths[i].max(txt.chars().count().min(36));
            row.push(txt);
        }
        rows.push(row);
    }
    // Keep only a compact slice for optional raw view; avoid eager `to_string_pretty` allocations.
    let raw_preview = if trimmed.len() <= 64 << 10 {
        trimmed.to_string()
    } else {
        trimmed.chars().take(65_536).collect()
    };
    Some(JsonTable { headers, rows, widths, more, raw_preview })
}

fn load(path: &Path) -> Option<JsonTable> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > READ_MAX {
        return None;
    }
    let mut buf = Vec::new();
    std::fs::File::open(path).ok()?.take(READ_MAX).read_to_end(&mut buf).ok()?;
    let text = String::from_utf8(buf).ok()?;
    let ndjson = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("ndjson") || e.eq_ignore_ascii_case("jsonl"));
    parse_tabular(&text, ndjson)
}

fn load_box(probe: &Probe) -> Loaded {
    Box::new(load(&probe.path))
}

impl Viewer for JsonTableViewer {
    fn name(&self) -> &'static str {
        "json-table"
    }
    fn priority(&self) -> i32 {
        // Above text viewer (-5); non-tabular arrays fall back to `TextViewer` inside `prepare`.
        -4
    }
    fn can_handle(&self, f: &Probe) -> bool {
        // Zero disk I/O: inspect extension and the already-loaded 16 KiB `f.head` only.
        if !f.is_file() || !EXTENSIONS.contains(&f.ext.as_str()) {
            return false;
        }
        let first = f.head.iter().copied().find(|b| !b.is_ascii_whitespace());
        if f.ext == "ndjson" || f.ext == "jsonl" {
            first == Some(b'{')
        } else {
            first == Some(b'[')
        }
    }
    fn loader(&self) -> Option<fn(&Probe) -> Loaded> {
        Some(load_box)
    }
    fn take_loaded(&mut self, loaded: Loaded) {
        self.preloaded = loaded.downcast::<Option<JsonTable>>().ok().map(|b| *b);
    }
    fn prepare(&mut self, f: &Probe, cx: &mut App) -> Prepared {
        self.raw_mode = false;
        self.fallback = None;
        let table = self.preloaded.take().unwrap_or_else(|| load(&f.path));
        if let Some(t) = table {
            self.data = Some(Rc::new(t));
            Prepared::new((1020.0, 680.0), super::file_name(&f.path))
        } else {
            self.data = None;
            let mut tv = Box::new(TextViewer::default());
            let prep = tv.prepare(f, cx);
            self.fallback = Some(tv);
            prep
        }
    }
    fn more_menu(&self) -> Vec<crate::look::viewer::MoreItem> {
        if let Some(tv) = &self.fallback {
            return tv.more_menu();
        }
        vec![]
    }
    fn render(&mut self, window: &mut Window, cx: &mut App) -> AnyElement {
        if let Some(tv) = &mut self.fallback {
            return tv.render(window, cx);
        }
        let p = crate::theme::Palette::for_window(window);
        let Some(t) = &self.data else {
            return div().size_full().p_4().text_color(p.text_secondary).child("JSON no tabular.").into_any_element();
        };
        let total_rows = t.rows.len() + t.more;
        let summary = format!(
            "Tabla JSON · {} filas × {} columnas{}",
            total_rows,
            t.headers.len(),
            if t.more > 0 { format!(" (+{} omitidas)", t.more) } else { String::new() }
        );
        let bar = h_flex()
            .h(px(32.))
            .px_3()
            .items_center()
            .justify_between()
            .bg(p.bar_bg)
            .border_b_1()
            .border_color(p.divider)
            .text_xs()
            .text_color(p.text_secondary)
            .child(summary)
            .child(div().text_color(p.accent).child("Vista tabular DirectLook"));
        if self.raw_mode {
            return div()
                .flex()
                .flex_col()
                .size_full()
                .bg(p.content_bg)
                .child(bar)
                .child(
                    div()
                        .id("dl-json-raw")
                        .flex_1()
                        .overflow_scroll()
                        .p_3()
                        .font_family("Cascadia Mono")
                        .text_xs()
                        .text_color(p.text)
                        .child(t.raw_preview.clone()),
                )
                .into_any_element();
        }
        let char_w = 8.4;
        let col_w: Rc<Vec<f32>> = Rc::new(t.widths.iter().map(|&w| w as f32 * char_w + 24.0).collect());
        let total: f32 = col_w.iter().sum::<f32>() + 48.0;
        let make_row = move |ri: Option<usize>, r: &[String], col_w: &[f32]| -> AnyElement {
            let is_header = ri.is_none();
            let mut line = div()
                .flex()
                .flex_row()
                .h(px(26.))
                .items_center()
                .when(is_header, |d| d.bg(p.hover).font_weight(FontWeight::SEMIBOLD))
                .when(ri.is_some_and(|i| i % 2 == 1), |d| d.bg(p.tile_bg))
                .child(
                    div()
                        .w(px(48.))
                        .flex_shrink_0()
                        .px_2()
                        .text_right()
                        .text_color(p.text_tertiary)
                        .child(ri.map(|i| (i + 1).to_string()).unwrap_or_default()),
                );
            for (ci, w) in col_w.iter().enumerate() {
                let v = r.get(ci).cloned().unwrap_or_default();
                line = line.child(
                    div()
                        .w(px(*w))
                        .flex_shrink_0()
                        .px_2()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .border_l_1()
                        .border_color(p.divider)
                        .child(v),
                );
            }
            line.into_any_element()
        };
        let header = make_row(None, &t.headers, &col_w);
        let (table, widths) = (t.clone(), col_w.clone());
        let list = uniform_list("dl-json-rows", table.rows.len(), move |range, _window, _cx| {
            range.map(|i| make_row(Some(i), &table.rows[i], &widths)).collect()
        })
        .w(px(total))
        .flex_1()
        .map(|mut l| {
            l.style().restrict_scroll_to_axis = Some(true);
            l
        });
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(p.content_bg)
            .text_color(p.text)
            .child(bar)
            .child(
                div()
                    .id("dl-json-table")
                    .flex_1()
                    .overflow_scroll()
                    .text_sm()
                    .font_family("Cascadia Mono")
                    .child(div().flex().flex_col().w(px(total)).h_full().child(header).child(list)),
            )
            .into_any_element()
    }
    fn cleanup(&mut self) {
        self.preloaded = None;
        self.data = None;
        if let Some(mut tv) = self.fallback.take() {
            tv.cleanup();
        }
        self.raw_mode = false;
    }
}

#[cfg(test)]
mod tests {
    use super::parse_tabular;

    #[test]
    fn parses_json_array_and_rejects_object() {
        let arr = r#"[{"name":"Aero","ver":6},{"name":"Files","ver":5,"extra":true}]"#;
        let t = parse_tabular(arr, false).expect("array of objects should parse");
        assert_eq!(t.headers, vec!["extra", "name", "ver"]);
        assert_eq!(t.rows.len(), 2);
        assert!(parse_tabular(r#"{"not":"a table"}"#, false).is_none());
        let nd = "{\"a\":1}\n{\"a\":2}\n";
        let nt = parse_tabular(nd, true).expect("ndjson should parse");
        assert_eq!(nt.rows.len(), 2);
    }

    #[test]
    fn can_handle_uses_probe_head_without_disk_io() {
        use super::JsonTableViewer;
        use crate::look::viewer::{Probe, Viewer};
        let v = JsonTableViewer::default();
        let make = |name: &str, head: &[u8]| Probe {
            path: std::path::PathBuf::from(name),
            ext: Probe::ext_of(std::path::Path::new(name)),
            head: head.to_vec(),
            is_dir: false,
            exists: true,
        };
        assert!(v.can_handle(&make("nonexistent_rows.json", b"  [{\"a\":1}]")));
        assert!(!v.can_handle(&make("nonexistent_obj.json", b"  {\"a\":1}")));
        assert!(v.can_handle(&make("nonexistent.ndjson", b"{\"a\":1}\n")));
        assert!(v.loader().is_some());
    }
}
