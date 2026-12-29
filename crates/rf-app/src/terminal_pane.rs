//! Integrated ConPTY terminal drawer (MVP) backed by `portable-pty`.
//! Supports PowerShell 7 (`pwsh`) with fallback to Windows PowerShell 5.1 (`powershell.exe`),
//! ConPTY DSR handshake (`CSI 6 n`), UTF-8 output decoding across chunk boundaries, basic ANSI
//! cursor/SGR handling, initial working directory from the active AeroFiles folder, and clean
//! child process termination on Drop (without injecting commands into an open shell).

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

fn clear_local_view(buffer: &Arc<Mutex<AnsiBuffer>>, cached_lines: &mut Rc<Vec<String>>) {
    if let Ok(mut b) = buffer.lock() {
        b.clear();
        *cached_lines = Rc::new(b.snapshot());
    } else {
        *cached_lines = Rc::new(vec![String::new()]);
    }
}

fn clear_shortcut_impl(
    buffer: &Arc<Mutex<AnsiBuffer>>,
    cached_lines: &mut Rc<Vec<String>>,
    _send: impl FnMut(&[u8]),
) {
    clear_local_view(buffer, cached_lines);
}

fn clear_button_impl(
    buffer: &Arc<Mutex<AnsiBuffer>>,
    cached_lines: &mut Rc<Vec<String>>,
    _send: impl FnMut(&[u8]),
) {
    clear_local_view(buffer, cached_lines);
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

/// Resolves a valid local working directory for starting a new terminal from the active tab/pane path.
/// If the active view is inside an archive, uses the archive's parent folder; for Home/remote views,
/// falls back to the user's home directory.
pub fn resolve_initial_cwd(location_path: Option<&Path>) -> PathBuf {
    if let Some(p) = location_path {
        if let Some((archive_file, _)) = crate::archive_view::split(p) {
            if let Some(parent) = archive_file.parent()
                && !parent.as_os_str().is_empty()
                && crate::ctx_menu::can_open_terminal(parent)
            {
                return parent.to_path_buf();
            }
        } else if crate::ctx_menu::can_open_terminal(p) {
            return p.to_path_buf();
        }
    }
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(r"C:\"))
}

/// Lightweight ANSI-aware line buffer for ConPTY output.
#[derive(Default)]
pub struct AnsiBuffer {
    pub lines: VecDeque<String>,
    current: String,
    col: usize,
    last_cup_row: Option<usize>,
    utf8_tail: Vec<u8>,
    state: AnsiState,
    esc_buf: String,
    replies: Vec<Vec<u8>>,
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
        self.col = 0;
        self.last_cup_row = None;
        while self.lines.len() > MAX_LINES {
            self.lines.pop_front();
        }
    }

    fn put_char(&mut self, ch: char) {
        let count = self.current.chars().count();
        if self.col == count {
            self.current.push(ch);
        } else if self.col > count {
            for _ in count..self.col {
                self.current.push(' ');
            }
            self.current.push(ch);
        } else {
            let mut rebuilt = String::with_capacity(self.current.len() + ch.len_utf8());
            for (idx, existing) in self.current.chars().enumerate() {
                rebuilt.push(if idx == self.col { ch } else { existing });
            }
            self.current = rebuilt;
        }
        self.col += 1;
    }

    fn erase_in_line(&mut self, mode: usize) {
        match mode {
            0 => {
                if let Some((byte_idx, _)) = self.current.char_indices().nth(self.col) {
                    self.current.truncate(byte_idx);
                }
            }
            1 => {
                let mut rebuilt = String::with_capacity(self.current.len());
                for (idx, existing) in self.current.chars().enumerate() {
                    rebuilt.push(if idx <= self.col { ' ' } else { existing });
                }
                self.current = rebuilt;
            }
            2 => {
                self.current.clear();
                self.col = 0;
            }
            _ => {}
        }
    }

    fn handle_csi(&mut self, final_ch: char) {
        let params = self.esc_buf.as_str();
        match final_ch {
            // ConPTY `--inheritcursor` Device Status Report query: must reply `ESC[1;1R` or child console deadlocks.
            'n' if params == "6" || params == "?6" => {
                self.replies.push(b"\x1b[1;1R".to_vec());
            }
            'n' if params == "5" => {
                self.replies.push(b"\x1b[0n".to_vec());
            }
            'c' if params.is_empty() || params == "0" => {
                self.replies.push(b"\x1b[?1;0c".to_vec());
            }
            'J' if params == "2" || params == "3" => {
                self.lines.clear();
                self.current.clear();
                self.col = 0;
                self.last_cup_row = None;
            }
            'K' => {
                let mode = params.parse::<usize>().unwrap_or(0);
                self.erase_in_line(mode);
            }
            'X' => {
                let n = params.parse::<usize>().unwrap_or(1).max(1);
                let count = self.current.chars().count();
                if self.col < count {
                    if self.col + n >= count {
                        if let Some((byte_idx, _)) = self.current.char_indices().nth(self.col) {
                            self.current.truncate(byte_idx);
                        }
                    } else {
                        let mut rebuilt = String::with_capacity(self.current.len());
                        for (idx, existing) in self.current.chars().enumerate() {
                            rebuilt.push(if idx >= self.col && idx < self.col + n { ' ' } else { existing });
                        }
                        self.current = rebuilt;
                    }
                }
            }
            'H' | 'f' => {
                let mut parts = params.split(';');
                let row1 = parts
                    .next()
                    .and_then(|s| if s.is_empty() { Some(1) } else { s.parse::<usize>().ok() })
                    .unwrap_or(1)
                    .max(1);
                let col1 = parts
                    .next()
                    .and_then(|s| if s.is_empty() { Some(1) } else { s.parse::<usize>().ok() })
                    .unwrap_or(1)
                    .max(1);
                if let Some(prev_row) = self.last_cup_row
                    && row1 > prev_row
                    && !self.current.is_empty()
                {
                    for _ in 0..(row1 - prev_row).min(32) {
                        self.commit_line();
                    }
                }
                self.last_cup_row = Some(row1);
                self.col = col1 - 1;
            }
            'C' => {
                let n = params.parse::<usize>().unwrap_or(1).max(1);
                self.col = self.col.saturating_add(n);
            }
            'D' => {
                let n = params.parse::<usize>().unwrap_or(1).max(1);
                self.col = self.col.saturating_sub(n);
            }
            'G' => {
                let col1 = params.parse::<usize>().unwrap_or(1).max(1);
                self.col = col1 - 1;
            }
            _ => {}
        }
    }

    fn push_char(&mut self, ch: char) {
        match self.state {
            AnsiState::Normal => match ch {
                '\x1b' => {
                    self.state = AnsiState::Esc;
                }
                '\n' => {
                    self.commit_line();
                }
                '\r' => {
                    self.col = 0;
                }
                '\x08' => {
                    if self.col > 0 {
                        self.col -= 1;
                        // If cursor was at the end of the line, drop trailing character immediately
                        // so raw `abc\x08` without a following `CSI K` also yields `ab`.
                        if self.col + 1 == self.current.chars().count() {
                            self.current.pop();
                        }
                    }
                }
                '\x07' => {}
                c if c.is_control() && c != '\t' => {}
                c => {
                    self.put_char(c);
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
                    self.handle_csi(ch);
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
        self.col = 0;
        self.last_cup_row = None;
    }

    pub fn take_replies(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.replies)
    }
}

struct PtyHandle {
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    master: Option<Box<dyn MasterPty + Send>>,
    child: Option<Box<dyn Child + Send + Sync>>,
}

impl Drop for PtyHandle {
    fn drop(&mut self) {
        let child = self.child.take();
        let master = self.master.take();
        if child.is_some() || master.is_some() {
            let _ = std::thread::Builder::new()
                .name("aero-pty-drop".into())
                .spawn(move || {
                    if let Some(mut c) = child {
                        let _ = c.kill();
                        let _ = c.wait();
                    }
                    drop(master);
                });
        }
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PastePlan {
    Empty,
    Immediate(Vec<u8>),
    Confirm {
        line_count: usize,
        preview: String,
        payload: Vec<u8>,
    },
}

pub(crate) fn plan_paste(text: &str) -> PastePlan {
    if text.is_empty() {
        return PastePlan::Empty;
    }
    if !text.contains('\n') && !text.contains('\r') {
        return PastePlan::Immediate(text.as_bytes().to_vec());
    }
    let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
    let trimmed = normalized.trim_end_matches('\r');
    let lines: Vec<&str> = if trimmed.is_empty() {
        Vec::new()
    } else {
        trimmed.split('\r').collect()
    };
    let line_count = lines.len().max(1);
    let mut shown: Vec<String> = lines
        .iter()
        .take(5)
        .map(|l| {
            let mut s: String = l.chars().take(80).collect();
            if l.chars().count() > 80 {
                s.push('…');
            }
            format!("  {s}")
        })
        .collect();
    if shown.is_empty() {
        shown.push("  (salto de línea)".to_string());
    } else if lines.len() > 5 {
        shown.push(format!("  … (+{} líneas más)", lines.len() - 5));
    }
    PastePlan::Confirm {
        line_count,
        preview: shown.join("\n"),
        payload: normalized.into_bytes(),
    }
}

pub(crate) fn send_writer_bytes_async(writer: Arc<Mutex<Box<dyn Write + Send>>>, payload: Vec<u8>) {
    if payload.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("aero-pty-paste".into())
        .spawn(move || {
            if let Ok(mut w) = writer.lock() {
                for chunk in payload.chunks(4096) {
                    if w.write_all(chunk).is_err() {
                        break;
                    }
                }
                let _ = w.flush();
            }
        });
}

pub(crate) fn apply_paste_confirmation(confirmed: bool, payload: &[u8], mut send: impl FnMut(&[u8])) {
    if confirmed && !payload.is_empty() {
        send(payload);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TerminalKeyAction {
    SendBytes(&'static [u8]),
    SendText(String),
    Clear,
    Paste,
    Ignore,
}

pub(crate) fn classify_keystroke(ks: &Keystroke) -> TerminalKeyAction {
    if ks.modifiers.platform {
        return TerminalKeyAction::Ignore;
    }
    if ks.modifiers.control && !ks.modifiers.alt {
        return match ks.key.as_str() {
            "c" => TerminalKeyAction::SendBytes(b"\x03"),
            "d" => TerminalKeyAction::SendBytes(b"\x04"),
            "l" => TerminalKeyAction::Clear,
            "v" => TerminalKeyAction::Paste,
            _ => TerminalKeyAction::Ignore,
        };
    }
    if ks.modifiers.alt && !ks.modifiers.control {
        return TerminalKeyAction::Ignore;
    }
    if !ks.modifiers.control && !ks.modifiers.alt {
        let seq: Option<&'static [u8]> = match ks.key.as_str() {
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
            return TerminalKeyAction::SendBytes(bytes);
        }
    }
    if let Some(ch) = &ks.key_char
        && !ch.is_empty()
        && !ch.chars().next().is_some_and(char::is_control)
    {
        return TerminalKeyAction::SendText(ch.clone());
    }
    TerminalKeyAction::Ignore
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
        let writer = match pair.master.take_writer() {
            Ok(w) => Arc::new(Mutex::new(w)),
            Err(e) => {
                self.error = Some(format!("Error creando escritor ConPTY: {e}"));
                return;
            }
        };

        let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
        let reader_buf = self.buffer.clone();
        let reader_writer = writer.clone();
        std::thread::Builder::new()
            .name("aero-pty-reader".into())
            .spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let replies = match reader_buf.lock() {
                                Ok(mut b) => {
                                    b.push_bytes(&buf[..n]);
                                    b.take_replies()
                                }
                                Err(_) => break,
                            };
                            if !replies.is_empty()
                                && let Ok(mut w) = reader_writer.lock()
                            {
                                for r in replies {
                                    let _ = w.write_all(&r);
                                }
                                let _ = w.flush();
                            }
                            if tx.unbounded_send(()).is_err() {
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
            while rx.next().await.is_some() {
                // Coalesce burst output (e.g. `cargo build`, `dir /s`) to ~60 FPS before snapshotting/notifying.
                cx.background_executor().timer(COALESCE_INTERVAL).await;
                while rx.try_recv().is_ok() {}
                let Ok(b) = buffer_ref.lock() else {
                    continue;
                };
                let snapshot = b.snapshot();
                drop(b);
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

        self.pty = Some(PtyHandle {
            writer,
            master: Some(pair.master),
            child: Some(child),
        });
        self.error = None;
    }

    pub fn send_bytes(&self, bytes: &[u8]) {
        if let Some(pty) = &self.pty
            && let Ok(mut w) = pty.writer.lock()
        {
            let _ = w.write_all(bytes);
            let _ = w.flush();
        }
    }

    fn send_bytes_async(&self, payload: Vec<u8>) {
        if let Some(pty) = &self.pty {
            send_writer_bytes_async(pty.writer.clone(), payload);
        }
    }

    fn paste_text(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        match plan_paste(text) {
            PastePlan::Empty => {}
            PastePlan::Immediate(bytes) => self.send_bytes_async(bytes),
            PastePlan::Confirm { line_count, preview, payload } => {
                let Some(writer) = self.pty.as_ref().map(|p| p.writer.clone()) else {
                    return;
                };
                let msg = if line_count == 1 {
                    format!("El texto del portapapeles incluye un salto de línea y se ejecutará al pegarse:\n\n{preview}")
                } else {
                    format!("El portapapeles contiene {line_count} líneas que podrían ejecutarse como comandos:\n\n{preview}")
                };
                crate::prompt::show(
                    "¿Pegar en la terminal?",
                    Some(msg),
                    None,
                    vec![
                        crate::prompt::Button::new("Pegar", crate::prompt::Kind::Primary, move |_, _, _| {
                            let writer = writer.clone();
                            apply_paste_confirmation(true, &payload, |bytes| {
                                send_writer_bytes_async(writer.clone(), bytes.to_vec());
                            });
                            Ok(())
                        }),
                        crate::prompt::Button::cancel(),
                    ],
                    window,
                    cx,
                );
            }
        }
    }

    pub fn resize_cols_rows(&mut self, cols: u16, rows: u16) {
        if let Some(pty) = &mut self.pty
            && let Some(master) = &pty.master
        {
            let _ = master.resize(PtySize {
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

    fn clear_from_shortcut(&mut self) {
        let pty = self.pty.as_ref().map(|p| p.writer.clone());
        clear_shortcut_impl(&self.buffer, &mut self.cached_lines, |bytes| {
            if let Some(writer) = &pty
                && let Ok(mut w) = writer.lock()
            {
                let _ = w.write_all(bytes);
                let _ = w.flush();
            }
        });
    }

    fn clear_from_button(&mut self) {
        let pty = self.pty.as_ref().map(|p| p.writer.clone());
        clear_button_impl(&self.buffer, &mut self.cached_lines, |bytes| {
            if let Some(writer) = &pty
                && let Ok(mut w) = writer.lock()
            {
                let _ = w.write_all(bytes);
                let _ = w.flush();
            }
        });
    }

    fn handle_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match classify_keystroke(&ev.keystroke) {
            TerminalKeyAction::SendBytes(bytes) => {
                self.send_bytes(bytes);
                cx.stop_propagation();
            }
            TerminalKeyAction::SendText(ch) => {
                self.send_bytes(ch.as_bytes());
                cx.stop_propagation();
            }
            TerminalKeyAction::Clear => {
                self.clear_from_shortcut();
                cx.notify();
                cx.stop_propagation();
            }
            TerminalKeyAction::Paste => {
                if let Some(txt) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    self.paste_text(&txt, window, cx);
                }
                cx.stop_propagation();
            }
            TerminalKeyAction::Ignore => {}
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
            .key_context(crate::actions::TERMINAL_CTX)
            .on_action(cx.listener(|this, _: &crate::actions::TerminalClear, _, cx| {
                this.clear_from_shortcut();
                cx.notify();
                cx.stop_propagation();
            }))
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
                                this.clear_from_button();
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
    use std::path::{Path, PathBuf};

    use super::{AnsiBuffer, resolve_initial_cwd};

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
    fn resolve_initial_cwd_handles_local_archive_and_virtual_locations() {
        let tmp = std::env::temp_dir();
        assert_eq!(resolve_initial_cwd(Some(&tmp)), tmp);

        let fake_zip = tmp.join("pack.zip");
        std::fs::write(&fake_zip, [0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
        let inside = fake_zip.join("inner").join("doc.txt");
        assert_eq!(resolve_initial_cwd(Some(&inside)), tmp);
        let _ = std::fs::remove_file(&fake_zip);

        let fallback = dirs::home_dir().unwrap_or_else(|| PathBuf::from(r"C:\"));
        assert_eq!(resolve_initial_cwd(None), fallback);
        assert_eq!(resolve_initial_cwd(Some(Path::new(r"\\server"))), fallback);
    }

    #[test]
    fn near_bottom_respects_manual_scroll_up() {
        use super::is_near_bottom;
        assert!(is_near_bottom(0.0, 0.0));
        assert!(is_near_bottom(-480.0, 500.0));
        assert!(is_near_bottom(-500.0, 500.0));
        assert!(!is_near_bottom(-200.0, 500.0));
    }

    #[test]
    fn ansi_buffer_replies_to_conpty_dsr_split_across_chunks_and_keeps_prompt() {
        let mut buf = AnsiBuffer::default();
        buf.push_bytes(b"\x1b[?9001h\x1b[?1004h\x1b[");
        assert!(buf.take_replies().is_empty());
        buf.push_bytes(b"6nPS C:\\Temp> \r\x1b[12C");
        assert_eq!(buf.take_replies(), vec![b"\x1b[1;1R".to_vec()]);
        let snap = buf.snapshot();
        assert!(
            snap.iter().any(|l| l.contains("PS C:\\Temp>")),
            "expected prompt to survive CR + cursor-forward CSI, got: {snap:?}"
        );
    }

    #[test]
    fn conpty_shell_starts_in_active_dir_and_executes_command() {
        use std::io::{Read, Write};
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};
        use portable_pty::{CommandBuilder, NativePtySystem, PtySize, PtySystem};

        let tmp = std::env::temp_dir().join(format!("aerofiles-bug08-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);

        let pty_system = NativePtySystem::default();
        let pair = pty_system
            .openpty(PtySize { rows: 14, cols: 110, pixel_width: 0, pixel_height: 0 })
            .expect("openpty");
        let mut cmd = CommandBuilder::new("powershell.exe");
        cmd.args(["-NoLogo", "-NoProfile"]);
        cmd.cwd(&tmp);
        let mut child = pair.slave.spawn_command(cmd).expect("spawn powershell");
        drop(pair.slave);

        let mut reader = pair.master.try_clone_reader().expect("clone reader");
        let writer = Arc::new(Mutex::new(pair.master.take_writer().expect("take writer")));
        let buf = Arc::new(Mutex::new(AnsiBuffer::default()));

        let buf_reader = buf.clone();
        let writer_reader = writer.clone();
        std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            while let Ok(n) = reader.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                let replies = {
                    let mut b = buf_reader.lock().unwrap();
                    b.push_bytes(&chunk[..n]);
                    b.take_replies()
                };
                if !replies.is_empty()
                    && let Ok(mut w) = writer_reader.lock()
                {
                    for r in replies {
                        let _ = w.write_all(&r);
                    }
                    let _ = w.flush();
                }
            }
        });

        // Wait briefly for handshake, then ask PowerShell to print CWD + marker.
        std::thread::sleep(Duration::from_millis(300));
        {
            let mut w = writer.lock().unwrap();
            let _ = w.write_all(b"Write-Output \"CWD=$($PWD.Path)|AERO_BUG08_OK\"\r");
            let _ = w.flush();
        }

        let canonical_tmp = std::fs::canonicalize(&tmp)
            .map(|c| {
                let s = c.to_string_lossy();
                PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s))
            })
            .unwrap_or_else(|_| tmp.clone());
        let deadline = Instant::now() + Duration::from_secs(8);
        let expected_cwd = format!("cwd={}|aero_bug08_ok", canonical_tmp.display()).to_lowercase();
        let mut matched = false;
        while Instant::now() < deadline {
            let snap = buf.lock().unwrap().snapshot();
            if snap.iter().any(|l| l.to_lowercase().contains(&expected_cwd)) {
                matched = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }

        let final_snap = buf.lock().unwrap().snapshot();
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&tmp);

        assert!(
            matched,
            "ConPTY shell did not produce expected CWD marker `{expected_cwd}`; buffer lines: {final_snap:?}"
        );
    }

    #[test]
    fn altgr_sends_composed_characters_without_triggering_ctrl_chords() {
        use gpui_kit::{Keystroke, Modifiers};
        use super::{TerminalKeyAction, classify_keystroke};

        let altgr = Modifiers { control: true, alt: true, ..Modifiers::default() };
        // Spanish (Spain & LatAm) AltGr characters:
        for (key, ch) in [
            ("º", "\\"),
            ("1", "|"),
            ("2", "@"),
            ("q", "@"),
            ("3", "#"),
            ("4", "~"),
            ("´", "{"),
            ("ç", "}"),
            ("`", "["),
            ("+", "]"),
        ] {
            let ks = Keystroke {
                modifiers: altgr,
                key: key.to_string(),
                key_char: Some(ch.to_string()),
            };
            assert_eq!(
                classify_keystroke(&ks),
                TerminalKeyAction::SendText(ch.to_string()),
                "AltGr+{key} should send `{ch}`"
            );
        }

        // AltGr+V / C / D / L on international layouts must NOT trigger Paste / SIGINT / EOF / Clear:
        for (key, ch) in [("v", "@"), ("c", "ć"), ("d", "đ"), ("l", "ł")] {
            let ks = Keystroke {
                modifiers: altgr,
                key: key.to_string(),
                key_char: Some(ch.to_string()),
            };
            assert_eq!(
                classify_keystroke(&ks),
                TerminalKeyAction::SendText(ch.to_string()),
                "AltGr+{key} must emit `{ch}`, not a Ctrl chord"
            );
        }

        // Real Ctrl chords (without Alt) must keep working:
        let ctrl = Modifiers { control: true, ..Modifiers::default() };
        assert_eq!(
            classify_keystroke(&Keystroke { modifiers: ctrl, key: "c".into(), key_char: None }),
            TerminalKeyAction::SendBytes(b"\x03")
        );
        assert_eq!(
            classify_keystroke(&Keystroke { modifiers: ctrl, key: "d".into(), key_char: None }),
            TerminalKeyAction::SendBytes(b"\x04")
        );
        assert_eq!(
            classify_keystroke(&Keystroke { modifiers: ctrl, key: "l".into(), key_char: None }),
            TerminalKeyAction::Clear
        );
        assert_eq!(
            classify_keystroke(&Keystroke { modifiers: ctrl, key: "v".into(), key_char: None }),
            TerminalKeyAction::Paste
        );

        // Non-character Ctrl+Alt shortcuts (e.g. Ctrl+Alt+T) and pure Alt shortcuts must bubble:
        assert_eq!(
            classify_keystroke(&Keystroke { modifiers: altgr, key: "t".into(), key_char: None }),
            TerminalKeyAction::Ignore
        );
        let pure_alt = Modifiers { alt: true, ..Modifiers::default() };
        assert_eq!(
            classify_keystroke(&Keystroke { modifiers: pure_alt, key: "f".into(), key_char: Some("f".into()) }),
            TerminalKeyAction::Ignore
        );
    }

    #[test]
    fn clear_button_and_ctrl_l_reset_cached_lines_without_injecting_stdin() {
        use std::rc::Rc;
        use std::sync::{Arc, Mutex};
        use super::{AnsiBuffer, clear_button_impl, clear_shortcut_impl};

        // 1. Button "Limpiar" must clear buffer + cached_lines and inject ZERO bytes into stdin.
        let buffer = Arc::new(Mutex::new(AnsiBuffer::default()));
        buffer.lock().unwrap().push_bytes(b"salida vieja\r\ncomando_parcial");
        let mut cached = Rc::new(buffer.lock().unwrap().snapshot());
        let mut sent_btn = Vec::<u8>::new();
        clear_button_impl(&buffer, &mut cached, |bytes| sent_btn.extend_from_slice(bytes));
        assert!(
            sent_btn.is_empty(),
            "Limpiar must not inject Clear-Host or newlines into stdin, got: {:?}",
            String::from_utf8_lossy(&sent_btn)
        );
        assert_eq!(*cached, vec![String::new()]);
        assert_eq!(buffer.lock().unwrap().snapshot(), vec![String::new()]);

        // 2. Ctrl+L must ALSO reset cached_lines immediately and inject ZERO bytes into stdin.
        buffer.lock().unwrap().push_bytes(b"otra linea\r\nprompt> ");
        let mut cached_ctrl_l = Rc::new(buffer.lock().unwrap().snapshot());
        let mut sent_key = Vec::<u8>::new();
        clear_shortcut_impl(&buffer, &mut cached_ctrl_l, |bytes| sent_key.extend_from_slice(bytes));
        assert!(
            sent_key.is_empty(),
            "Ctrl+L must not inject bytes into stdin, got: {sent_key:?}"
        );
        assert_eq!(
            *cached_ctrl_l,
            vec![String::new()],
            "Ctrl+L must reset cached_lines so stale output disappears immediately"
        );

        // 3. Real ConPTY session: a partial unsubmitted command must NOT be executed by Limpiar / Ctrl+L.
        use std::io::{Read, Write};
        use std::time::Duration;
        use portable_pty::{CommandBuilder, NativePtySystem, PtySize, PtySystem};

        let tmp = std::env::temp_dir().join(format!("aerofiles-bug03-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let canary = tmp.join("partial_must_not_run.txt");
        let _ = std::fs::remove_file(&canary);

        let pair = NativePtySystem::default()
            .openpty(PtySize { rows: 14, cols: 110, pixel_width: 0, pixel_height: 0 })
            .expect("openpty");
        let mut cmd = CommandBuilder::new("powershell.exe");
        cmd.args(["-NoLogo", "-NoProfile"]);
        cmd.cwd(&tmp);
        let mut child = pair.slave.spawn_command(cmd).expect("spawn powershell");
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().expect("clone reader");
        let writer = Arc::new(Mutex::new(pair.master.take_writer().expect("take writer")));
        let live_buf = Arc::new(Mutex::new(AnsiBuffer::default()));
        let b2 = live_buf.clone();
        let w2 = writer.clone();
        std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            while let Ok(n) = reader.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                let replies = {
                    let mut b = b2.lock().unwrap();
                    b.push_bytes(&chunk[..n]);
                    b.take_replies()
                };
                if !replies.is_empty()
                    && let Ok(mut w) = w2.lock()
                {
                    for r in replies {
                        let _ = w.write_all(&r);
                    }
                    let _ = w.flush();
                }
            }
        });

        std::thread::sleep(Duration::from_millis(350));
        {
            let mut w = writer.lock().unwrap();
            // Partial command WITHOUT trailing \r or \n:
            let _ = w.write_all(b"Set-Content -LiteralPath 'partial_must_not_run.txt' -Value '1' ");
            let _ = w.flush();
        }
        std::thread::sleep(Duration::from_millis(150));
        let mut live_cached = Rc::new(live_buf.lock().unwrap().snapshot());
        clear_button_impl(&live_buf, &mut live_cached, |bytes| {
            let mut w = writer.lock().unwrap();
            let _ = w.write_all(bytes);
            let _ = w.flush();
        });
        std::thread::sleep(Duration::from_millis(250));

        let _ = child.kill();
        let _ = child.wait();
        let created = canary.exists();
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(!created, "Limpiar executed a partial unsubmitted command in PowerShell");
    }

    #[test]
    fn multiline_paste_requires_confirmation_and_cancel_sends_nothing() {
        use super::{PastePlan, apply_paste_confirmation, plan_paste};

        assert_eq!(plan_paste(""), PastePlan::Empty);
        assert_eq!(
            plan_paste("cargo test -p rf-app --lib"),
            PastePlan::Immediate(b"cargo test -p rf-app --lib".to_vec())
        );

        // Multi-line text must require confirmation instead of immediately executing lines:
        let multi = "echo uno\r\necho dos\necho tres";
        match plan_paste(multi) {
            PastePlan::Confirm { line_count, preview, payload } => {
                assert_eq!(line_count, 3);
                assert!(preview.contains("echo uno") && preview.contains("echo dos"));
                // Cancelling must send ZERO bytes:
                let mut cancelled_sent = Vec::new();
                apply_paste_confirmation(false, &payload, |b| cancelled_sent.extend_from_slice(b));
                assert!(cancelled_sent.is_empty(), "cancel must not send anything to PTY");

                // Confirming sends the normalized payload:
                let mut confirmed_sent = Vec::new();
                apply_paste_confirmation(true, &payload, |b| confirmed_sent.extend_from_slice(b));
                assert_eq!(confirmed_sent, b"echo uno\recho dos\recho tres");
            }
            other => panic!("expected PastePlan::Confirm for multiline paste, got {other:?}"),
        }

        // Single line WITH a trailing newline would execute immediately, so it must also confirm:
        match plan_paste("Remove-Item peligro.txt\r\n") {
            PastePlan::Confirm { line_count, payload, .. } => {
                assert_eq!(line_count, 1);
                assert_eq!(payload, b"Remove-Item peligro.txt\r");
            }
            other => panic!("expected PastePlan::Confirm for newline-terminated paste, got {other:?}"),
        }
    }

    #[test]
    fn psreadline_cup_cursor_repositioning_overwrites_in_place_without_duplicating_prefix() {
        let mut buf = AnsiBuffer::default();
        // ConPTY startup screen + PSReadLine incremental token repainting via `ESC[row;colH`:
        buf.push_bytes(b"\x1b[2J\x1b[m\x1b[HPS C:\\Temp> ");
        buf.push_bytes(b"\x1b[?25l\x1b[1;13H\x1b[93ms\x1b[?25h");
        buf.push_bytes(b"\x1b[?25l\x1b[1;13H\x1b[93msc\x1b[?25h");
        buf.push_bytes(b"\x1b[?25l\x1b[1;13H\x1b[93msc\x1b[0m a\x1b[?25h");
        buf.push_bytes(b"\x1b[?25l\x1b[1;13H\x1b[93msc\x1b[0m altgr.txt\x1b[?25h\r\n");
        let snap = buf.snapshot();
        assert_eq!(snap[0], "PS C:\\Temp> sc altgr.txt");
    }
}
