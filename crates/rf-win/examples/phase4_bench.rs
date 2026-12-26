//! Reproducible Phase 4 benchmark harness (100% isolated under `%TEMP%`).
//!
//! Measures:
//! 1. Opening an empty folder (`aerobench-empty`, 0 files), a 10,000-file folder
//!    (`aerobench-10k`), and a 50,000-file folder (`aerobench-50k`), plus settled
//!    memory and CPU time, using `rf_win::bench::measure_open` (`1200x800`,
//!    `PrintWindow`, `QUIET = 500 ms`):
//!    - AeroFiles (cold start, `RUSTYFILES_MULTI_INSTANCE=1`)
//!    - AeroFiles (background / warm copy, `RUSTYFILES_INSTANCE=...`)
//!    - Windows File Explorer (`C:\Windows\explorer.exe`)
//! 2. Searching `aerobench-10k` and `aerobench-50k`:
//!    - Filename search (`rf_win::search::search`)
//!    - Deep content search (`rf_core::deep_search::search`, thread count tuned by `seek_penalty`)
//!
//! Every temporary file and isolated config directory lives inside a unique
//! `%TEMP%\aerofiles-phase4-bench-<pid>` folder and is always removed on exit.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use rf_core::deep_search::{DeepSearchQuery, recommended_threads, search as deep_search};
use rf_win::bench::{App, AppKind, Machine, OpenResult, end_process, machine, measure_in_process, measure_open};
use rf_win::drives::seek_penalty;
use rf_win::search::{SearchQuery, search as name_search};
use serde::Serialize;

const OPEN_TIMEOUT: Duration = Duration::from_secs(45);
const EXTS: [&str; 10] = ["txt", "rs", "md", "json", "csv", "log", "pdf", "docx", "zip", "mp3"];
const NEEDLE: &str = "AEROBENCH_NEEDLE_7742";
const NEEDLE_EVERY: usize = 200;
const COUNT_10K: usize = 10_000;
const COUNT_50K: usize = 50_000;

struct BenchGuard {
    root: PathBuf,
    warm_pid: u32,
    warm_exe: PathBuf,
}

impl BenchGuard {
    fn new(root: PathBuf, warm_exe: PathBuf) -> Self {
        Self { root, warm_pid: 0, warm_exe }
    }

    fn stop_warm(&mut self) {
        if self.warm_pid != 0 {
            if end_process(self.warm_pid, &self.warm_exe) {
                std::thread::sleep(Duration::from_millis(350));
            }
            self.warm_pid = 0;
        }
    }
}

impl Drop for BenchGuard {
    fn drop(&mut self) {
        self.stop_warm();
        for attempt in 0..5 {
            if !self.root.exists() {
                return;
            }
            if std::fs::remove_dir_all(&self.root).is_ok() {
                return;
            }
            if attempt < 4 {
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        eprintln!("WARNING: could not completely remove temp dir {}", self.root.display());
    }
}

#[derive(Debug, Clone, Serialize)]
struct Stats {
    median: f64,
    min: f64,
    max: f64,
}

impl Stats {
    fn from_values(mut vals: Vec<f64>) -> Option<Self> {
        if vals.is_empty() {
            return None;
        }
        vals.sort_by(|a, b| a.total_cmp(b));
        let min = vals[0];
        let max = vals[vals.len() - 1];
        let mid = vals.len() / 2;
        let median = if vals.len() % 2 == 1 { vals[mid] } else { (vals[mid - 1] + vals[mid]) / 2.0 };
        Some(Self { median, min, max })
    }
}

#[derive(Debug, Clone, Serialize)]
struct OpenRunSummary {
    settled_ms: f64,
    window_ms: f64,
    cpu_ms: f64,
    private_ws_mib: f64,
    working_set_mib: f64,
    private_mib: f64,
    shared: bool,
    timed_out: bool,
    processes: u32,
}

impl From<&OpenResult> for OpenRunSummary {
    fn from(r: &OpenResult) -> Self {
        const MIB: f64 = 1_048_576.0;
        Self {
            settled_ms: r.settled_ms,
            window_ms: r.window_ms,
            cpu_ms: r.cpu_ms,
            private_ws_mib: r.private_ws as f64 / MIB,
            working_set_mib: r.ram as f64 / MIB,
            private_mib: r.private as f64 / MIB,
            shared: r.shared,
            timed_out: r.timed_out,
            processes: r.processes,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
struct OpenAppSummary {
    label: String,
    runs: Vec<OpenRunSummary>,
    settled_ms: Option<Stats>,
    window_ms: Option<Stats>,
    cpu_ms: Option<Stats>,
    private_ws_mib: Option<Stats>,
    working_set_mib: Option<Stats>,
    private_mib: Option<Stats>,
    shared_any: bool,
    timed_out_count: usize,
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct OpenFolderSummary {
    folder: String,
    file_count: usize,
    apps: Vec<OpenAppSummary>,
}

#[derive(Debug, Clone, Serialize)]
struct SearchRunSummary {
    ms: f64,
    cpu_ms: f64,
    extra_mib: f64,
    entries_scanned: usize,
    hits: usize,
}

#[derive(Debug, Clone, Serialize)]
struct SearchSummary {
    folder: String,
    file_count: usize,
    label: String,
    threads: usize,
    runs: Vec<SearchRunSummary>,
    ms: Option<Stats>,
    cpu_ms: Option<Stats>,
    extra_mib: Option<Stats>,
    hits: usize,
}

#[derive(Debug, Clone, Serialize)]
struct BenchmarkReport {
    runs: usize,
    warmup_runs: usize,
    quiet_ms: u64,
    window_size: (i32, i32),
    temp_root: String,
    machine: Machine,
    seek_penalty: Option<bool>,
    open: Vec<OpenFolderSummary>,
    search: Vec<SearchSummary>,
}

struct CliArgs {
    exe: PathBuf,
    runs: usize,
    json_out: Option<PathBuf>,
}

fn parse_args() -> anyhow::Result<CliArgs> {
    let mut exe: Option<PathBuf> = None;
    let mut runs: usize = 5;
    let mut json_out: Option<PathBuf> = None;
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--exe" => {
                let v = it.next().ok_or_else(|| anyhow::anyhow!("missing value for --exe"))?;
                exe = Some(PathBuf::from(v));
            }
            "--runs" => {
                let v = it.next().ok_or_else(|| anyhow::anyhow!("missing value for --runs"))?;
                runs = v.parse()?;
                anyhow::ensure!(runs >= 1, "--runs must be >= 1");
            }
            "--json-out" => {
                let v = it.next().ok_or_else(|| anyhow::anyhow!("missing value for --json-out"))?;
                json_out = Some(PathBuf::from(v));
            }
            other => anyhow::bail!("unknown argument: {other}"),
        }
    }
    let exe = exe.ok_or_else(|| anyhow::anyhow!("usage: phase4_bench --exe <path-to-rustyfiles.exe> [--runs N] [--json-out <file>]"))?;
    anyhow::ensure!(exe.is_file(), "executable not found: {}", exe.display());
    Ok(CliArgs { exe, runs, json_out })
}

fn write_settings(dir: &Path, run_in_background: bool) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)?;
    let content = format!(
        "restore_session = false\n\
         run_in_background = {run_in_background}\n\
         auto_update = false\n\
         star_asked = true\n\
         starts = 1\n\
         first_start_ms = 1798000000000\n\
         dock_enabled = false\n\
         catch_explorer_windows = false\n\
         search_index = false\n\
         name_index = false\n\
         directlook_enabled = false\n\
         tips_off = true\n"
    );
    std::fs::write(dir.join("settings.toml"), content)?;
    Ok(())
}

fn populate_files(dir: &Path, count: usize, needle_every: usize) -> anyhow::Result<usize> {
    anyhow::ensure!(needle_every > 0, "needle_every must be > 0");
    std::fs::create_dir_all(dir)?;
    let padding = "abcdefghijklmnopqrstuvwxyz 0123456789 aero benchmark sample line.\n".repeat(10);
    let mut needle_count = 0usize;
    for i in 0..count {
        let ext = EXTS[i % EXTS.len()];
        let path = dir.join(format!("file {i:06}.{ext}"));
        let base_len = 200 + ((i * 37) % 401);
        let mut body = padding[..base_len.min(padding.len())].to_string();
        if i % needle_every == 0 {
            body.push_str("\nmarker=");
            body.push_str(NEEDLE);
            body.push('\n');
            needle_count += 1;
        }
        std::fs::write(path, body)?;
    }
    let expected = count.div_ceil(needle_every);
    anyhow::ensure!(needle_count == expected, "expected {expected} needles, wrote {needle_count}");
    Ok(needle_count)
}

fn aero_env(cfg_dir: &Path, work_dir: &Path, appdata: &Path, localappdata: &Path, rclone_conf: &Path) -> Vec<(String, String)> {
    vec![
        ("RUSTYFILES_CONFIG_DIR".into(), cfg_dir.to_string_lossy().into_owned()),
        ("RUSTYFILES_INDEX_ROOTS".into(), work_dir.to_string_lossy().into_owned()),
        ("RUSTYFILES_MUTE".into(), "1".into()),
        ("APPDATA".into(), appdata.to_string_lossy().into_owned()),
        ("LOCALAPPDATA".into(), localappdata.to_string_lossy().into_owned()),
        ("RCLONE_CONFIG".into(), rclone_conf.to_string_lossy().into_owned()),
    ]
}

fn fmt_stats(s: &Option<Stats>, unit: &str) -> String {
    match s {
        Some(v) => format!("{:.1} {unit} (rango {:.1}–{:.1})", v.median, v.min, v.max),
        None => "n/a".into(),
    }
}

fn main() -> anyhow::Result<()> {
    let args = parse_args()?;
    let pid = std::process::id();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let temp_root = std::env::temp_dir().join(format!("aerofiles-phase4-bench-{pid}-{stamp}"));
    let mut guard = BenchGuard::new(temp_root.clone(), args.exe.clone());

    let cfg_cold = temp_root.join("cfg-cold");
    let cfg_warm = temp_root.join("cfg-warm");
    let appdata = temp_root.join("appdata");
    let localappdata = temp_root.join("localappdata");
    let rclone_conf = temp_root.join("rclone-empty.conf");
    let work_dir = temp_root.join("work");
    let empty_dir = work_dir.join("aerobench-empty");
    let dir_10k = work_dir.join("aerobench-10k");
    let dir_50k = work_dir.join("aerobench-50k");

    std::fs::create_dir_all(&appdata)?;
    std::fs::create_dir_all(&localappdata)?;
    std::fs::create_dir_all(&empty_dir)?;
    std::fs::write(&rclone_conf, "")?;
    write_settings(&cfg_cold, false)?;
    write_settings(&cfg_warm, true)?;

    println!("Generando {} archivos de prueba en {} ...", COUNT_10K, dir_10k.display());
    let needles_10k = populate_files(&dir_10k, COUNT_10K, NEEDLE_EVERY)?;
    println!("Generando {} archivos de prueba en {} ...", COUNT_50K, dir_50k.display());
    let needles_50k = populate_files(&dir_50k, COUNT_50K, NEEDLE_EVERY)?;

    let mach = machine(&dir_10k);
    let penalty = seek_penalty(&dir_10k);
    println!(
        "Máquina: {} ({} hilos, {} GiB RAM, {}, disco: {})",
        mach.cpu, mach.cores, mach.ram_gb, mach.windows, if mach.disk.is_empty() { "desconocido" } else { &mach.disk }
    );
    println!("Configuración aislada: {}", temp_root.display());

    let mut cold_env = aero_env(&cfg_cold, &work_dir, &appdata, &localappdata, &rclone_conf);
    cold_env.push(("RUSTYFILES_MULTI_INSTANCE".into(), "1".into()));

    let mut warm_env = aero_env(&cfg_warm, &work_dir, &appdata, &localappdata, &rclone_conf);
    warm_env.push(("RUSTYFILES_INSTANCE".into(), format!("aerobench{pid}")));

    let windir = std::env::var_os("WINDIR").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let apps: Vec<(&str, App, bool)> = vec![
        ("AeroFiles (inicio en frío)", App { kind: AppKind::Rustyfiles, exe: args.exe.clone(), env: cold_env }, false),
        ("AeroFiles (en segundo plano)", App { kind: AppKind::Rustyfiles, exe: args.exe.clone(), env: warm_env }, true),
        ("Explorador de Windows", App { kind: AppKind::Explorer, exe: windir.join("explorer.exe"), env: Vec::new() }, false),
    ];

    let folders: Vec<(&str, &Path, usize)> = vec![
        ("aerobench-empty", &empty_dir, 0),
        ("aerobench-10k", &dir_10k, COUNT_10K),
        ("aerobench-50k", &dir_50k, COUNT_50K),
    ];

    let cancel = AtomicBool::new(false);
    let mut open_reports = Vec::new();

    for (folder_name, folder_path, count) in folders {
        println!("\n=== Apertura de carpeta: {folder_name} ({count} archivos) ===");
        let mut collected: Vec<Vec<OpenRunSummary>> = vec![Vec::new(); apps.len()];
        let mut errors: Vec<Option<String>> = vec![None; apps.len()];

        for round in 0..=args.runs {
            let phase = if round == 0 { "warm-up".to_string() } else { format!("corrida {round}/{}", args.runs) };
            for (idx, (label, app, is_warm)) in apps.iter().enumerate() {
                if errors[idx].is_some() {
                    continue;
                }
                print!("  [{phase}] {label} ... ");
                match measure_open(app, folder_path, OPEN_TIMEOUT, &cancel) {
                    Ok(res) => {
                        if *is_warm {
                            guard.warm_pid = res.pid;
                        }
                        let sum = OpenRunSummary::from(&res);
                        println!(
                            "settled={:.1} ms, window={:.1} ms, private_ws={:.1} MiB, ws={:.1} MiB, cpu={:.1} ms, shared={}, timed_out={}, procs={}",
                            sum.settled_ms, sum.window_ms, sum.private_ws_mib, sum.working_set_mib, sum.cpu_ms, sum.shared, sum.timed_out, sum.processes
                        );
                        if round > 0 {
                            collected[idx].push(sum);
                        }
                    }
                    Err(e) => {
                        let msg = format!("{e:#}");
                        println!("ERROR: {msg}");
                        errors[idx] = Some(msg);
                    }
                }
                std::thread::sleep(Duration::from_millis(400));
            }
        }

        let mut app_summaries = Vec::new();
        for (idx, (label, _, _)) in apps.iter().enumerate() {
            let runs = std::mem::take(&mut collected[idx]);
            let summary = OpenAppSummary {
                label: (*label).to_string(),
                settled_ms: Stats::from_values(runs.iter().map(|r| r.settled_ms).collect()),
                window_ms: Stats::from_values(runs.iter().map(|r| r.window_ms).collect()),
                cpu_ms: Stats::from_values(runs.iter().map(|r| r.cpu_ms).collect()),
                private_ws_mib: Stats::from_values(runs.iter().map(|r| r.private_ws_mib).collect()),
                working_set_mib: Stats::from_values(runs.iter().map(|r| r.working_set_mib).collect()),
                private_mib: Stats::from_values(runs.iter().map(|r| r.private_mib).collect()),
                shared_any: runs.iter().any(|r| r.shared),
                timed_out_count: runs.iter().filter(|r| r.timed_out).count(),
                error: errors[idx].clone(),
                runs,
            };
            println!(
                "  -> {label}: settled={}, private_ws={}, ws={}, private={}, cpu={}, shared={}, timed_out={}",
                fmt_stats(&summary.settled_ms, "ms"),
                fmt_stats(&summary.private_ws_mib, "MiB"),
                fmt_stats(&summary.working_set_mib, "MiB"),
                fmt_stats(&summary.private_mib, "MiB"),
                fmt_stats(&summary.cpu_ms, "ms"),
                summary.shared_any,
                summary.timed_out_count
            );
            app_summaries.push(summary);
        }

        open_reports.push(OpenFolderSummary {
            folder: folder_name.to_string(),
            file_count: count,
            apps: app_summaries,
        });
    }

    guard.stop_warm();

    let mut search_reports = Vec::new();
    let cpus = std::thread::available_parallelism().map_or(1, |n| n.get());
    let deep_threads = recommended_threads(penalty, cpus);
    let search_targets: Vec<(&str, &Path, usize, usize)> = vec![
        ("aerobench-10k", &dir_10k, COUNT_10K, needles_10k),
        ("aerobench-50k", &dir_50k, COUNT_50K, needles_50k),
    ];

    for (folder_name, target_dir, file_count, expected_needles) in search_targets {
        println!("\n=== Búsqueda en {folder_name} ({file_count} archivos) ===");

        // 1. Filename search (`rf_win::search::search`)
        let mut name_runs = Vec::new();
        for round in 0..=args.runs {
            let q = SearchQuery {
                root: target_dir.to_path_buf(),
                pattern: "file 0042".into(),
                include_hidden: false,
                max_results: 50_000,
            };
            let mut hits = 0usize;
            let (res, cost) = measure_in_process(|| name_search(&q, &|| false, &mut |batch| hits += batch.len()));
            let stats = res?;
            if round > 0 {
                name_runs.push(SearchRunSummary {
                    ms: cost.ms,
                    cpu_ms: cost.cpu_ms,
                    extra_mib: cost.extra_mb,
                    entries_scanned: stats.entries_scanned,
                    hits,
                });
            }
            let tag = if round == 0 { "warm-up".to_string() } else { format!("corrida {round}/{}", args.runs) };
            println!("  [{tag}] nombre: {:.2} ms, cpu={:.2} ms, extra={:.2} MiB, scanned={}, hits={hits}", cost.ms, cost.cpu_ms, cost.extra_mb, stats.entries_scanned);
        }
        let name_summary = SearchSummary {
            folder: folder_name.to_string(),
            file_count,
            label: "Búsqueda por nombre (rf_win::search)".into(),
            threads: 0,
            ms: Stats::from_values(name_runs.iter().map(|r| r.ms).collect()),
            cpu_ms: Stats::from_values(name_runs.iter().map(|r| r.cpu_ms).collect()),
            extra_mib: Stats::from_values(name_runs.iter().map(|r| r.extra_mib).collect()),
            hits: name_runs.last().map_or(0, |r| r.hits),
            runs: name_runs,
        };
        println!("  -> {}: {}, cpu={}, extra={}", name_summary.label, fmt_stats(&name_summary.ms, "ms"), fmt_stats(&name_summary.cpu_ms, "ms"), fmt_stats(&name_summary.extra_mib, "MiB"));
        search_reports.push(name_summary);

        // 2. Deep content search (`rf_core::deep_search::search`)
        let mut deep_runs = Vec::new();
        for round in 0..=args.runs {
            let mut q = DeepSearchQuery::new(target_dir.to_path_buf(), &format!(r#"ext:rs,txt content:"{NEEDLE}""#));
            q.respect_gitignore = false;
            q.threads = deep_threads;
            let mut hits = 0usize;
            let (res, cost) = measure_in_process(|| deep_search(&q, Arc::new(AtomicBool::new(false)), |_| hits += 1));
            let total = res.map_err(|e| anyhow::anyhow!("{e}"))?;
            anyhow::ensure!(total == expected_needles && hits == expected_needles, "deep search in {folder_name} found {hits}/{total}, expected {expected_needles}");
            if round > 0 {
                deep_runs.push(SearchRunSummary {
                    ms: cost.ms,
                    cpu_ms: cost.cpu_ms,
                    extra_mib: cost.extra_mb,
                    entries_scanned: file_count,
                    hits,
                });
            }
            let tag = if round == 0 { "warm-up".to_string() } else { format!("corrida {round}/{}", args.runs) };
            println!("  [{tag}] contenido ({deep_threads} hilos): {:.2} ms, cpu={:.2} ms, extra={:.2} MiB, hits={hits}", cost.ms, cost.cpu_ms, cost.extra_mb);
        }
        let deep_summary = SearchSummary {
            folder: folder_name.to_string(),
            file_count,
            label: "Búsqueda profunda por contenido (rf_core::deep_search)".into(),
            threads: deep_threads,
            ms: Stats::from_values(deep_runs.iter().map(|r| r.ms).collect()),
            cpu_ms: Stats::from_values(deep_runs.iter().map(|r| r.cpu_ms).collect()),
            extra_mib: Stats::from_values(deep_runs.iter().map(|r| r.extra_mib).collect()),
            hits: deep_runs.last().map_or(0, |r| r.hits),
            runs: deep_runs,
        };
        println!("  -> {}: {}, cpu={}, extra={}", deep_summary.label, fmt_stats(&deep_summary.ms, "ms"), fmt_stats(&deep_summary.cpu_ms, "ms"), fmt_stats(&deep_summary.extra_mib, "MiB"));
        search_reports.push(deep_summary);
    }

    let report = BenchmarkReport {
        runs: args.runs,
        warmup_runs: 1,
        quiet_ms: rf_win::bench::QUIET.as_millis() as u64,
        window_size: rf_win::bench::SIZE,
        temp_root: temp_root.to_string_lossy().into_owned(),
        machine: mach,
        seek_penalty: penalty,
        open: open_reports,
        search: search_reports,
    };

    if let Some(out) = args.json_out {
        if let Some(parent) = out.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        std::fs::write(&out, serde_json::to_vec_pretty(&report)?)?;
        println!("\nJSON guardado en {}", out.display());
    }

    Ok(())
}
