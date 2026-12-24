//! Deep file & content search decoupled from GPUI.
//! Combines `namefilter` (`ext:`, `-ext:`, glob/substring), natural size/date filters
//! (`size:>100MB`, `size:<50KB`, `modified:<7d`, `modified:>30d`), and streaming regex content
//! search (`content:"texto"`) backed by `ignore` + `grep-searcher` + `grep-regex`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime};

use grep_regex::RegexMatcherBuilder;
use grep_searcher::sinks::UTF8;
use grep_searcher::{BinaryDetection, SearcherBuilder};
use ignore::WalkBuilder;

use crate::namefilter::{self, NameFilter};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeepFilter {
    pub name: NameFilter,
    pub size_min: Option<u64>,
    pub size_max: Option<u64>,
    /// Keep files whose age is `<= duration` (e.g. `modified:<7d`).
    pub modified_within: Option<Duration>,
    /// Keep files whose age is `>= duration` (e.g. `modified:>30d`).
    pub modified_older_than: Option<Duration>,
    /// Optional content query (literal or regex depending on `content_regex`).
    pub content: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DeepSearchQuery {
    pub root: PathBuf,
    pub filter: DeepFilter,
    /// When true, `filter.content` is compiled as regex; otherwise escaped as literal text.
    pub use_regex: bool,
    pub case_insensitive: bool,
    pub respect_gitignore: bool,
    pub max_results: usize,
    pub max_file_bytes: u64,
    /// Worker count (`1` for spinning/unknown drives; `2..=6` on SSDs).
    pub threads: usize,
}

impl DeepSearchQuery {
    pub fn new(root: PathBuf, raw_query: &str) -> Self {
        Self {
            root,
            filter: parse_deep_filter(raw_query),
            use_regex: false,
            case_insensitive: true,
            respect_gitignore: true,
            max_results: 1000,
            max_file_bytes: 10 << 20, // 10 MiB cap per file for content scans
            threads: 1,
        }
    }
}

/// Chooses a safe worker count from disk seek penalty (`Some(false)` = SSD; spinning/unknown = 1).
pub fn recommended_threads(seek_penalty: Option<bool>, available_cpus: usize) -> usize {
    if seek_penalty == Some(false) {
        available_cpus.clamp(2, 6)
    } else {
        1
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentMatch {
    pub path: PathBuf,
    /// `None` for metadata-only matches (no `content:` filter specified).
    pub line_number: Option<u64>,
    pub snippet: String,
    pub file_size: u64,
}

/// Tokenizes respecting double-quoted values such as `content:"hello world"`.
fn split_tokens(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            '\\' if in_quotes && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Parses a human size like `100MB`, `1.5GB`, `512KB`, `2MiB`, `4096B`.
pub fn parse_size_bytes(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let split = s.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(s.len());
    let num: f64 = s[..split].parse().ok()?;
    if !num.is_finite() || num < 0.0 {
        return None;
    }
    let unit = s[split..].trim().to_ascii_lowercase();
    let mult: f64 = match unit.as_str() {
        "" | "b" => 1.0,
        "k" | "kb" => 1_000.0,
        "kib" => 1_024.0,
        "m" | "mb" => 1_000_000.0,
        "mib" => 1_048_576.0,
        "g" | "gb" => 1_000_000_000.0,
        "gib" => 1_073_741_824.0,
        "t" | "tb" => 1_000_000_000_000.0,
        "tib" => 1_099_511_627_776.0,
        _ => return None,
    };
    Some((num * mult) as u64)
}

/// Parses a relative duration like `7d`, `24h`, `30m`, `2w`.
pub fn parse_age_duration(raw: &str) -> Option<Duration> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let split = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let n: u64 = s[..split].parse().ok()?;
    let unit = s[split..].trim().to_ascii_lowercase();
    let secs = match unit.as_str() {
        "s" => n,
        "m" => n.checked_mul(60)?,
        "h" => n.checked_mul(3_600)?,
        "" | "d" => n.checked_mul(86_400)?,
        "w" => n.checked_mul(7 * 86_400)?,
        _ => return None,
    };
    Some(Duration::from_secs(secs))
}

fn strip_cmp(rest: &str) -> (Option<char>, &str) {
    let r = rest.trim();
    if let Some(after) = r.strip_prefix(">=") {
        (Some('>'), after.trim())
    } else if let Some(after) = r.strip_prefix("<=") {
        (Some('<'), after.trim())
    } else if let Some(after) = r.strip_prefix('>') {
        (Some('>'), after.trim())
    } else if let Some(after) = r.strip_prefix('<') {
        (Some('<'), after.trim())
    } else if let Some(after) = r.strip_prefix('=') {
        (Some('='), after.trim())
    } else {
        (None, r)
    }
}

pub fn parse_deep_filter(raw: &str) -> DeepFilter {
    let mut size_min = None;
    let mut size_max = None;
    let mut modified_within = None;
    let mut modified_older_than = None;
    let mut content = None;
    let mut remaining = Vec::new();

    for tok in split_tokens(raw) {
        let lower = tok.to_ascii_lowercase();
        if let Some(val) = lower.strip_prefix("size:") {
            let (op, num_s) = strip_cmp(&tok[5..]);
            if let Some(bytes) = parse_size_bytes(num_s) {
                match op {
                    Some('>') => size_min = Some(size_min.map_or(bytes, |m: u64| m.max(bytes))),
                    Some('<') => size_max = Some(size_max.map_or(bytes, |m: u64| m.min(bytes))),
                    _ => {
                        size_min = Some(bytes);
                        size_max = Some(bytes);
                    }
                }
                let _ = val;
                continue;
            }
        } else if lower.starts_with("modified:") || lower.starts_with("mod:") {
            let off = if lower.starts_with("modified:") { 9 } else { 4 };
            let (op, dur_s) = strip_cmp(&tok[off..]);
            if let Some(dur) = parse_age_duration(dur_s) {
                match op {
                    Some('<') => modified_within = Some(dur),
                    Some('>') => modified_older_than = Some(dur),
                    _ => modified_within = Some(dur),
                }
                continue;
            }
        } else if lower.starts_with("content:") || lower.starts_with("in:") {
            let off = if lower.starts_with("content:") { 8 } else { 3 };
            let val = tok[off..].trim();
            if !val.is_empty() {
                content = Some(val.to_string());
                continue;
            }
        }
        remaining.push(tok);
    }

    DeepFilter {
        name: namefilter::parse(&remaining.join(" ")),
        size_min,
        size_max,
        modified_within,
        modified_older_than,
        content,
    }
}

fn name_matches(filter: &NameFilter, file_name: &str) -> bool {
    if !filter.ext_ok(file_name) {
        return false;
    }
    if filter.name.is_empty() {
        return true;
    }
    let q = filter.name.to_lowercase();
    let n = file_name.to_lowercase();
    if q.contains('*') || q.contains('?') {
        glob_match(&q, &n)
    } else {
        n.contains(&q)
    }
}

fn glob_match(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut match_ti = 0usize;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            match_ti = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            match_ti += 1;
            ti = match_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn snippet_of(line: &str) -> String {
    let trimmed = line.trim();
    let mut s: String = trimmed.chars().take(160).collect();
    if trimmed.chars().count() > 160 {
        s.push('…');
    }
    s
}

fn check_meta(meta: &std::fs::Metadata, filter: &DeepFilter, now: SystemTime) -> bool {
    let len = meta.len();
    if let Some(min) = filter.size_min && len < min {
        return false;
    }
    if let Some(max) = filter.size_max && len > max {
        return false;
    }
    if filter.modified_within.is_some() || filter.modified_older_than.is_some() {
        let age = meta.modified().ok().and_then(|t| now.duration_since(t).ok()).unwrap_or(Duration::MAX);
        if let Some(w) = filter.modified_within && age > w {
            return false;
        }
        if let Some(o) = filter.modified_older_than && age < o {
            return false;
        }
    }
    true
}

/// Evaluates one directory entry using a caller-owned `Searcher` (zero shared mutexes).
fn visit_entry(
    dent: &ignore::DirEntry,
    filter: &DeepFilter,
    matcher: Option<&grep_regex::RegexMatcher>,
    searcher: &mut grep_searcher::Searcher,
    now: SystemTime,
    max_results: usize,
    max_file_bytes: u64,
    cancel: &AtomicBool,
    count: &AtomicUsize,
    tx: &mpsc::SyncSender<ContentMatch>,
) -> bool {
    if cancel.load(Ordering::Relaxed) || count.load(Ordering::Relaxed) >= max_results {
        return false;
    }
    if !dent.file_type().is_some_and(|ft| ft.is_file()) {
        return true;
    }
    let path: &Path = dent.path();
    let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
        return true;
    };
    if !name_matches(&filter.name, file_name) {
        return true;
    }
    let Ok(meta) = dent.metadata() else {
        return true;
    };
    if !check_meta(&meta, filter, now) {
        return true;
    }
    let file_size = meta.len();
    if let Some(m) = matcher {
        if file_size > max_file_bytes {
            return true;
        }
        // Lazy PathBuf allocation: only allocated when the file actually has at least one hit.
        let mut lazy_path: Option<PathBuf> = None;
        let mut file_hits = 0usize;
        let _ = searcher.search_path(
            m,
            path,
            UTF8(|lnum, line| {
                if cancel.load(Ordering::Relaxed) || count.load(Ordering::Relaxed) >= max_results {
                    return Ok(false);
                }
                file_hits += 1;
                if file_hits > 10 {
                    return Ok(false);
                }
                let p = lazy_path.get_or_insert_with(|| path.to_path_buf()).clone();
                count.fetch_add(1, Ordering::Relaxed);
                if tx
                    .send(ContentMatch {
                        path: p,
                        line_number: Some(lnum),
                        snippet: snippet_of(line),
                        file_size,
                    })
                    .is_err()
                {
                    return Ok(false);
                }
                Ok(true)
            }),
        );
    } else {
        count.fetch_add(1, Ordering::Relaxed);
        if tx
            .send(ContentMatch {
                path: path.to_path_buf(),
                line_number: None,
                snippet: String::new(),
                file_size,
            })
            .is_err()
        {
            return false;
        }
    }
    true
}

/// Runs a cancellable deep search streaming hits into a bounded channel (`tx`).
/// Uses `WalkBuilder::build_parallel()` with thread-local `Searcher` instances when `query.threads > 1`.
pub fn search_stream(
    query: &DeepSearchQuery,
    cancel: Arc<AtomicBool>,
    tx: mpsc::SyncSender<ContentMatch>,
) -> Result<usize, String> {
    let matcher = if let Some(ref text) = query.filter.content {
        let pat = if query.use_regex { text.clone() } else { regex::escape(text) };
        let m = RegexMatcherBuilder::new()
            .case_insensitive(query.case_insensitive)
            .build(&pat)
            .map_err(|e| format!("Regex inválida: {e}"))?;
        Some(Arc::new(m))
    } else {
        None
    };

    let now = SystemTime::now();
    let count = Arc::new(AtomicUsize::new(0));
    let threads = query.threads.max(1);
    let max_results = query.max_results;
    let max_file_bytes = query.max_file_bytes;
    let filter = Arc::new(query.filter.clone());

    let mut builder = WalkBuilder::new(&query.root);
    builder
        .hidden(false)
        .follow_links(false)
        .git_ignore(query.respect_gitignore)
        .git_global(false)
        .git_exclude(query.respect_gitignore)
        .ignore(query.respect_gitignore)
        .threads(threads);

    if threads > 1 {
        builder.build_parallel().run(|| {
            let filter = Arc::clone(&filter);
            let matcher = matcher.clone();
            let cancel = Arc::clone(&cancel);
            let count = Arc::clone(&count);
            let tx = tx.clone();
            let mut searcher = SearcherBuilder::new()
                .binary_detection(BinaryDetection::quit(b'\x00'))
                .line_number(true)
                .build();
            Box::new(move |dent_res| {
                if cancel.load(Ordering::Relaxed) || count.load(Ordering::Relaxed) >= max_results {
                    return ignore::WalkState::Quit;
                }
                let Ok(dent) = dent_res else {
                    return ignore::WalkState::Continue;
                };
                if visit_entry(
                    &dent,
                    &filter,
                    matcher.as_deref(),
                    &mut searcher,
                    now,
                    max_results,
                    max_file_bytes,
                    &cancel,
                    &count,
                    &tx,
                ) {
                    ignore::WalkState::Continue
                } else {
                    ignore::WalkState::Quit
                }
            })
        });
    } else {
        let mut searcher = SearcherBuilder::new()
            .binary_detection(BinaryDetection::quit(b'\x00'))
            .line_number(true)
            .build();
        for dent_res in builder.build() {
            if cancel.load(Ordering::Relaxed) || count.load(Ordering::Relaxed) >= max_results {
                break;
            }
            let Ok(dent) = dent_res else {
                continue;
            };
            if !visit_entry(
                &dent,
                &filter,
                matcher.as_deref(),
                &mut searcher,
                now,
                max_results,
                max_file_bytes,
                &cancel,
                &count,
                &tx,
            ) {
                break;
            }
        }
    }

    Ok(count.load(Ordering::Relaxed))
}

/// Runs a cancellable deep search over `query.root`, invoking `on_match` for every hit.
/// Returns `Ok(total_matches)` or `Err(message)` when the content regex is invalid.
pub fn search(
    query: &DeepSearchQuery,
    cancel: Arc<AtomicBool>,
    mut on_match: impl FnMut(ContentMatch) + Send,
) -> Result<usize, String> {
    let (tx, rx) = mpsc::sync_channel::<ContentMatch>(256);
    std::thread::scope(|scope| {
        let handle = scope.spawn(|| {
            let res = search_stream(query, cancel, tx);
            res
        });
        for m in rx {
            on_match(m);
        }
        handle.join().unwrap_or_else(|_| Err("Worker panic during search".to_string()))
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    use super::{DeepSearchQuery, parse_age_duration, parse_deep_filter, parse_size_bytes, search};

    #[test]
    fn parses_natural_size_date_ext_and_content_filters() {
        assert_eq!(parse_size_bytes("100MB"), Some(100_000_000));
        assert_eq!(parse_size_bytes("2KiB"), Some(2_048));
        assert_eq!(parse_age_duration("7d"), Some(Duration::from_secs(7 * 86_400)));
        assert_eq!(parse_age_duration("12h"), Some(Duration::from_secs(12 * 3_600)));

        let f = parse_deep_filter(r#"report size:>100KB ext:rs,md modified:<7d content:"async fn""#);
        assert_eq!(f.name.name, "report");
        assert_eq!(f.name.exts, vec!["rs", "md"]);
        assert_eq!(f.size_min, Some(100_000));
        assert_eq!(f.modified_within, Some(Duration::from_secs(7 * 86_400)));
        assert_eq!(f.content.as_deref(), Some("async fn"));
    }

    #[test]
    fn searches_content_and_skips_binary_files() {
        let dir = std::env::temp_dir().join(format!("aerofiles-deepsearch-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.rs"), "fn main() {\n    let aero_magic = 42;\n}\n").unwrap();
        std::fs::write(dir.join("notes.md"), "No match here\n").unwrap();
        std::fs::write(dir.join("blob.bin"), b"aero_magic\x00\x01\x02").unwrap();

        let q = DeepSearchQuery::new(dir.clone(), r#"ext:rs,bin content:"aero_magic""#);
        let mut hits = Vec::new();
        let total = search(&q, Arc::new(AtomicBool::new(false)), |m| hits.push(m)).unwrap();
        assert_eq!(total, 1);
        assert_eq!(hits[0].line_number, Some(2));
        assert!(hits[0].path.ends_with("main.rs"));
        assert!(hits[0].snippet.contains("aero_magic"));

        let q2 = DeepSearchQuery::new(dir.clone(), "ext:md size:<1KB");
        let mut meta_hits = Vec::new();
        let t2 = search(&q2, Arc::new(AtomicBool::new(false)), |m| meta_hits.push(m)).unwrap();
        assert_eq!(t2, 1);
        assert!(meta_hits[0].path.ends_with("notes.md"));

        // Parallel mode produces identical match count without mutex contention.
        let mut qp = DeepSearchQuery::new(dir.clone(), r#"ext:rs content:"aero_magic""#);
        qp.threads = super::recommended_threads(Some(false), 8);
        assert_eq!(qp.threads, 6);
        assert_eq!(super::recommended_threads(Some(true), 8), 1);
        assert_eq!(super::recommended_threads(None, 8), 1);
        let mut p_hits = Vec::new();
        let tp = search(&qp, Arc::new(AtomicBool::new(false)), |m| p_hits.push(m)).unwrap();
        assert_eq!(tp, 1);
        assert_eq!(p_hits[0].line_number, Some(2));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
