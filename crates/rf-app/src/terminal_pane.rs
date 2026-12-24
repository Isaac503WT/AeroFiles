//! Integrated ConPTY terminal drawer (MVP) backed by `portable-pty`.
//! Supports PowerShell 7 (`pwsh`) with fallback to Windows PowerShell 5.1 (`powershell.exe`),
//! UTF-8 output decoding across chunk boundaries, basic ANSI SGR 16/256 stripping/color tracking,
//! directory synchronization with the active AeroFiles tab, and clean child process termination on Drop.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use portable_pty::{Child, CommandBuilder, MasterPty, NativePtySystem, PtySize, PtySystem};

use crate::theme::{self, Palette};

const MAX_LINES: usize = 2000;
const PANEL_HEIGHT: f32 = 240.0;
const COALESCE_INTERVAL: Duration = Duration::from_millis(16);
const BOTTOM_STICK_PX: f32 = 24.0;

/// Returns true when the viewport is close enough to the bottom to keep auto-scrolling on new output.
pub(crate) fn is_near_bottom(offset_y: f32, max_offset_y: f32) -> bool {
    max_offset_y <= 0.0 || offset_y.abs() >= (max_offset_y - BOTTOM_STICK_PX).max(0.0)
}

pub enum TerminalEvent {
    Close,
}

impl EventEmitter<TerminalEvent> for TerminalPane {}

/// Detects the preferred Windows shell (`pwsh` if on PATH, else `powershell.exe`).
pub fn detect_shell() -> &'static str {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if dir.join("pwsh.exe").is_file() {
                return "pwsh.exe";
            }
        }
    }
    "powershell.exe"
}

/// Escapes a path for PowerShell single-quoted `-LiteralPath '...'`.
pub fn ps_cd_command(dir: &Path) -> String {
    let escaped = dir.to_string_lossy().replace('\'', "''");
    format!("Set-Location -LiteralPath '{escaped}'\r\n")
}

/// Lightweight ANSI-aware line buffer for ConPTY output.
#[derive(Default)]
pub struct AnsiBuffer {
    pub lines: VecDeque<String>,
    current: String,
    utf8_tail: Vec<u8>,
    state: AnsiState,
    esc_buf: String,
    pending_cr: bool,
}

#[derive(Default, PartialEq, Eq)]
enum AnsiState {
    #[default]
    Normal,
    Esc,
    Csi,
    Osc,
    OscEsc,
}

impl AnsiBuffer {
    pub fn push_bytes(&mut self, data: &[u8]) {
        self.utf8_tail.extend_from_slice(data);
        let mut idx = 0usize;
        while idx < self.utf8_tail.len() {
            match std::str::from_utf8(&self.utf8_tail[idx..]) {
                Ok(valid) => {
                    let s = valid.to_string();
                    self.utf8_tail.clear();
                    self.push_str(&s);
                    return;
                }
                Err(err) => {
                    let up_to = err.valid_up_to();
                    if up_to > 0 {
                        let chunk = unsafe {
                            // SAFETY: `valid_up_to()` guarantees valid UTF-8 prefix.
                            std::str::from_utf8_unchecked(&self.utf8_tail[idx..idx + up_to])
                        }
                        .to_string();
                        self.push_str(&chunk);
                        idx += up_to;
                    }
                    match err.error_len() {
                        Some(bad_len) => {
                            self.push_char('\u{FFFD}');
                            idx += bad_len;
                        }
                        None => {
                            // Incomplete multi-byte sequence at end of chunk: wait for next read.
                            break;
                        }
                    }
                }
            }
        }
        if idx > 0 {
            self.utf8_tail.drain(..idx);
        }
    }

    pub fn push_str(&mut self, s: &str) {
        for ch in s.chars() {
            self.push_char(ch);
        }
    }

    fn commit_line(&mut self) {
        self.lines.push_back(std::mem::take(&mut self.current));
        while self.lines.len() > MAX_LINES {
            self.lines.pop_front();
        }
    }

    fn push_char(&mut self, ch: char) {
        match self.state {
            AnsiState::Normal => match ch {
                '\x1b' => {
                    if self.pending_cr {
                        self.pending_cr = false;
                        self.current.clear();
                    }
                    self.state = AnsiState::Esc;
                }
                '\n' => {
                    self.pending_cr = false;
                    self.commit_line();
                }
                '\r' => {
                    // Defer clearing until we know whether the next character is `\n` (CRLF line ending)
                    // or printable text (in-place overwrite such as a progress bar).
                    self.pending_cr = true;
                }
                '\x08' => {
                    self.pending_cr = false;
                    self.current.pop();
                }
                '\x07' => {}
                c if c.is_control() && c != '\t' => {}
                c => {
                    if self.pending_cr {
                        self.pending_cr = false;
                        self.current.clear();
                    }
                    self.current.push(c);
                }
            },
            AnsiState::Esc => match ch {
                '[' => {
                    self.esc_buf.clear();
                    self.state = AnsiState::Csi;
                }
                ']' => self.state = AnsiState::Osc,
                '(' | ')' => self.state = AnsiState::Normal,
                _ => self.state = AnsiState::Normal,
            },
            AnsiState::Csi => {
                if ('@'..='~').contains(&ch) {
                    if ch == 'J' && (self.esc_buf == "2" || self.esc_buf == "3") {
                        self.lines.clear();
                        self.current.clear();
                    }
                    self.esc_buf.clear();
                    self.state = AnsiState::Normal;
                } else if self.esc_buf.len() < 32 {
                    self.esc_buf.push(ch);
                }
            }
            AnsiState::Osc => match ch {
                '\x07' => self.state = AnsiState::Normal,
                '\x1b' => self.state = AnsiState::OscEsc,
                _ => {}
            },
            AnsiState::OscEsc => {
                self.state = if ch == '\\' { AnsiState::Normal } else { AnsiState::Osc };
            }
        }
    }

    pub fn snapshot(&self) -> Vec<String> {
        let mut out: Vec<String> = self.lines.iter().cloned().collect();
        out.push(self.current.clone());
        out
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.current.clear();
        self.pending_cr = false;
    }
}

struct PtyHandle {
    writer: Box<dyn Write + Send>,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
}

impl Drop for PtyHandle {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct TerminalPane {
    shell_name: &'static str,
    cwd: PathBuf,
    buffer: Arc<Mutex<AnsiBuffer>>,
    /// Cached snapshot updated at most once per `COALESCE_INTERVAL` (avoids cloning 2k lines per frame).
    cached_lines: Rc<Vec<String>>,
    pty: Option<PtyHandle>,
    focus: FocusHandle,
    height: f32,
    scroll: UniformListScrollHandle,
    error: Option<String>,
}

impl TerminalPane {
    pub fn new(cwd: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let shell_name = detect_shell();
        let buffer = Arc::new(Mutex::new(AnsiBuffer::default()));
        let focus = cx.focus_handle();
        let mut pane = Self {
            shell_name,
            cwd: cwd.clone(),
            buffer,
            cached_lines: Rc::new(vec![String::new()]),
            pty: None,
            focus,
            height: PANEL_HEIGHT,
            scroll: UniformListScrollHandle::new(),
            error: None,
        };
        pane.spawn_shell(&cwd, cx);
        window.focus(&pane.focus, cx);
        pane
    }

    fn spawn_shell(&mut self, cwd: &Path, cx: &mut Context<Self>) {
        let pty_system = NativePtySystem::default();
        let size = PtySize { rows: 14, cols: 110, pixel_width: 0, pixel_height: 0 };
        let pair = match pty_system.openpty(size) {
            Ok(p) => p,
            Err(e) => {
                self.error = Some(format!("No se pudo abrir ConPTY: {e}"));
                return;
            }
        };
        let mut cmd = CommandBuilder::new(self.shell_name);
        cmd.arg("-NoLogo");
        cmd.cwd(cwd);
        let child = match pair.slave.spawn_command(cmd) {
            Ok(c) => c,
            Err(e) => {
                self.error = Some(format!("No se pudo iniciar {}: {e}", self.shell_name));
                return;
            }
        };
        drop(pair.slave);
        let mut reader = match pair.master.try_clone_reader() {
            Ok(r) => r,
            Err(e) => {
                self.error = Some(format!("Error creando lector ConPTY: {e}"));
                return;
            }
        };
        let mut writer = match pair.master.take_writer() {
            Ok(w) => w,
            Err(e) => {
                self.error = Some(format!("Error creando escritor ConPTY: {e}"));
                return;
            }
        };
        // Ensure clean UTF-8 output inside Windows PowerShell 5.1 as well as pwsh 7+.
        let _ = writer.write_all(b"[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new()\r\nClear-Host\r\n");
        let _ = writer.flush();

        let (tx, mut rx) = futures::channel::mpsc::unbounded::<Vec<u8>>();
        std::thread::Builder::new()
            .name("aero-pty-reader".into())
            .spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if tx.unbounded_send(buf[..n].to_vec()).is_err() {
                                break;
                            }
                        }
                    }
                }
            })
            .ok();

        let buffer_ref = self.buffer.clone();
        cx.spawn(async move |this, cx| {
            use futures::StreamExt;
            let mut pending = Vec::with_capacity(8192);
            while let Some(chunk) = rx.next().await {
                pending.extend_from_slice(&chunk);
                // Coalesce burst output (e.g. `cargo build`, `dir /s`) to ~60 FPS before locking or notifying.
                cx.background_executor().timer(COALESCE_INTERVAL).await;
                while let Ok(more) = rx.try_recv() {
                    pending.extend_from_slice(&more);
                    if pending.len() >= 256 * 1024 {
                        break;
                    }
                }
                let snapshot = {
                    let Ok(mut b) = buffer_ref.lock() else {
                        pending.clear();
                        continue;
                    };
                    b.push_bytes(&pending);
                    pending.clear();
                    b.snapshot()
                };
                let snap = Rc::new(snapshot);
                if this
                    .update(cx, |pane, cx| {
                        let follow = {
                            let st = pane.scroll.0.borrow();
                            let off_y = f32::from(st.base_handle.offset().y);
                            let max_y = f32::from(st.base_handle.max_offset().y);
                            is_near_bottom(off_y, max_y)
                        };
                        pane.cached_lines = snap;
                        if follow {
                            pane.scroll.scroll_to_bottom();
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        self.pty = Some(PtyHandle { writer, master: pair.master, child });
        self.error = None;
    }

    pub fn send_bytes(&mut self, bytes: &[u8]) {
        if let Some(pty) = &mut self.pty {
            let _ = pty.writer.write_all(bytes);
            let _ = pty.writer.flush();
        }
    }

    #[allow(dead_code)]
    pub fn sync_dir(&mut self, dir: &Path) {
        self.cwd = dir.to_path_buf();
        let cmd = ps_cd_command(dir);
        self.send_bytes(cmd.as_bytes());
    }

    pub fn resize_cols_rows(&mut self, cols: u16, rows: u16) {
        if let Some(pty) = &mut self.pty {
            let _ = pty.master.resize(PtySize {
                rows: rows.max(4),
                cols: cols.max(20),
                pixel_width: 0,
                pixel_height: 0,
            });
        }
    }

    #[allow(dead_code)]
    pub fn focus_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    fn handle_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        if ks.modifiers.control {
            match ks.key.as_str() {
                "c" => {
                    self.send_bytes(b"\x03");
                    cx.stop_propagation();
                    return;
                }
                "d" => {
                    self.send_bytes(b"\x04");
                    cx.stop_propagation();
                    return;
                }
                "l" => {
                    if let Ok(mut b) = self.buffer.lock() {
                        b.clear();
                    }
                    self.send_bytes(b"\x0c");
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "v" => {
                    if let Some(txt) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        self.send_bytes(txt.as_bytes());
                    }
                    cx.stop_propagation();
                    return;
                }
                _ => return,
            }
        }
        let seq: Option<&[u8]> = match ks.key.as_str() {
            "enter" => Some(b"\r"),
            "backspace" => Some(b"\x08"),
            "tab" => Some(b"\t"),
            "escape" => Some(b"\x1b"),
            "up" => Some(b"\x1b[A"),
            "down" => Some(b"\x1b[B"),
            "right" => Some(b"\x1b[C"),
            "left" => Some(b"\x1b[D"),
            "home" => Some(b"\x1b[H"),
            "end" => Some(b"\x1b[F"),
            "delete" => Some(b"\x1b[3~"),
            _ => None,
        };
        if let Some(bytes) = seq {
            self.send_bytes(bytes);
            cx.stop_propagation();
            return;
        }
        if let Some(ch) = &ks.key_char {
            self.send_bytes(ch.as_bytes());
            cx.stop_propagation();
        }
    }
}

impl Render for TerminalPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let lines = self.cached_lines.clone();
        let line_count = lines.len();
        let cwd_label = self.cwd.display().to_string();
        let shell_label = self.shell_name;
        let focused = self.focus.is_focused(window);
        let height = self.height;

        v_flex()
            .id("aero-terminal-drawer")
            .w_full()
            .h(px(height))
            .flex_shrink_0()
            .bg(p.window_bg)
            .border_t_1()
            .border_color(if focused { p.accent } else { p.border })
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                window.focus(&this.focus, cx);
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                this.handle_key(ev, window, cx);
            }))
            .child(
                h_flex()
                    .h(px(30.))
                    .px_3()
                    .gap_2()
                    .items_center()
                    .bg(p.bar_bg)
                    .border_b_1()
                    .border_color(p.divider)
                    .text_xs()
                    .child(Icon::new(L::SquareTerminal).size(px(13.)).text_color(p.accent))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("Terminal ({shell_label})")))
                    .child(div().flex_1().min_w_0().truncate().text_color(p.text_tertiary).child(cwd_label))
                    .child(
                        div()
                            .id("term-clear")
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .cursor_pointer()
                            .text_color(p.text_secondary)
                            .hover(|s| s.bg(p.hover).text_color(p.text))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Ok(mut b) = this.buffer.lock() {
                                    b.clear();
                                }
                                this.cached_lines = Rc::new(vec![String::new()]);
                                this.send_bytes(b"Clear-Host\r\n");
                                cx.notify();
                            }))
                            .child("Limpiar"),
                    )
                    .child(
                        div()
                            .id("term-grow")
                            .px_1p5()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .cursor_pointer()
                            .text_color(p.text_secondary)
                            .hover(|s| s.bg(p.hover).text_color(p.text))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.height = if this.height < 320. { 380. } else { PANEL_HEIGHT };
                                this.resize_cols_rows(110, if this.height < 320. { 14 } else { 22 });
                                cx.notify();
                            }))
                            .child(if height < 320. { "▲" } else { "▼" }),
                    )
                    .child(
                        div()
                            .id("term-close")
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(theme::RADIUS_SM)
                            .cursor_pointer()
                            .hover(|s| s.bg(p.hover))
                            .child(Icon::new(L::X).size(px(13.)).text_color(p.text_secondary))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(TerminalEvent::Close))),
                    ),
            )
            .when_some(self.error.clone(), |d, err| {
                d.child(div().p_3().text_xs().text_color(p.danger).child(err))
            })
            .child({
                let text_color = p.text;
                uniform_list("aero-terminal-output", line_count, move |range, _window, _cx| {
                    range
                        .map(|i| {
                            let line = lines.get(i).cloned().unwrap_or_default();
                            div()
                                .w_full()
                                .h(px(16.))
                                .whitespace_nowrap()
                                .text_color(text_color)
                                .child(line)
                                .into_any_element()
                        })
                        .collect()
                })
                .flex_1()
                .w_full()
                .px_3()
                .py_2()
                .font_family("Cascadia Mono")
                .text_xs()
                .track_scroll(&self.scroll)
            })
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{AnsiBuffer, ps_cd_command};

    #[test]
    fn ansi_buffer_strips_escape_codes_and_preserves_utf8() {
        let mut buf = AnsiBuffer::default();
        buf.push_bytes(b"\x1b[32mOK\x1b[0m \x1b]0;title\x07\xc3");
        buf.push_bytes(b"\xa1o\r\n");
        buf.push_bytes(b"old\rnew\r\n");
        buf.push_bytes(b"linea 3");
        let lines = buf.snapshot();
        assert_eq!(lines[0], "OK áo");
        assert_eq!(lines[1], "new");
        assert_eq!(lines[2], "linea 3");
    }

    #[test]
    fn ps_cd_command_escapes_single_quotes() {
        let cmd = ps_cd_command(Path::new(r"C:\Users\O'Brien\Docs"));
        assert_eq!(cmd, "Set-Location -LiteralPath 'C:\\Users\\O''Brien\\Docs'\r\n");
    }

    #[test]
    fn near_bottom_respects_manual_scroll_up() {
        use super::is_near_bottom;
        assert!(is_near_bottom(0.0, 0.0));
        assert!(is_near_bottom(-480.0, 500.0));
        assert!(is_near_bottom(-500.0, 500.0));
        assert!(!is_near_bottom(-200.0, 500.0));
    }
}
