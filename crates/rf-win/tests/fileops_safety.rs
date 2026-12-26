//! Phase 2 safety & reliability integration test suite.
//!
//! Strict isolation guarantees:
//! - Every test operates strictly inside its own unique RAII `TempDir` under `%TEMP%`.
//! - Never touches user files, real drives, the real Recycle Bin, cloud accounts, or Startup shortcuts.
//! - Temporary ACL denials are unconditionally restored in `Drop` before deletion.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};

use rf_win::fastcopy::{self, Resolve};
use rf_win::fastdelete;
use rf_win::fileops::{self, Tracker, Transfer};

static SEQ: AtomicUsize = AtomicUsize::new(0);

struct TempDir {
    root: PathBuf,
    junctions: Vec<PathBuf>,
    symlinks: Vec<PathBuf>,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("aerofiles-safety-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self { root, junctions: Vec::new(), symlinks: Vec::new() }
    }

    fn path(&self) -> &Path {
        &self.root
    }

    fn make_junction(&mut self, link: PathBuf, target: &Path) -> bool {
        let ok = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(target)
            .output()
            .is_ok_and(|o| o.status.success());
        if ok {
            self.junctions.push(link);
        }
        ok
    }

    fn track_file_symlink(&mut self, link: PathBuf) {
        self.symlinks.push(link);
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        for s in self.symlinks.drain(..) {
            let _ = std::fs::remove_file(&s);
        }
        for j in self.junctions.drain(..) {
            let _ = std::fs::remove_dir(&j);
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

struct AclGuard {
    dir: PathBuf,
    sid: String,
    active: bool,
}

impl AclGuard {
    fn deny_write(dir: &Path) -> Option<Self> {
        let out = std::process::Command::new("whoami").args(["/user", "/fo", "csv", "/nh"]).output().ok()?;
        if !out.status.success() {
            return None;
        }
        let line = String::from_utf8_lossy(&out.stdout);
        // CSV format: "DOMAIN\User","S-1-5-21-..."
        let sid = line.trim().rsplit(',').next()?.trim().trim_matches('"').to_string();
        if !sid.starts_with("S-1-") {
            return None;
        }
        let grant = format!("*{sid}:(OI)(CI)(W,D,WD,AD)");
        let st = std::process::Command::new("icacls")
            .arg(dir)
            .args(["/deny", &grant])
            .output()
            .ok()?;
        if !st.status.success() {
            return None;
        }
        Some(Self { dir: dir.to_path_buf(), sid, active: true })
    }
}

impl Drop for AclGuard {
    fn drop(&mut self) {
        if self.active {
            let sid_arg = format!("*{sid}", sid = self.sid);
            let _ = std::process::Command::new("icacls")
                .arg(&self.dir)
                .args(["/remove:d", &sid_arg])
                .output();
            self.active = false;
        }
    }
}

fn plain_tracker() -> Tracker {
    Tracker::new(Box::new(|_, _, _| {}), Arc::new(AtomicBool::new(false)))
}

fn answering_tracker(resolve: Resolve) -> Tracker {
    let mut t = plain_tracker();
    t.ask = Some(Box::new(move |conflicts| Some(vec![resolve.clone(); conflicts.len()])));
    t
}

fn write_large_file(path: &Path, size_bytes: usize, byte: u8) {
    use std::io::Write;
    let mut f = std::fs::File::create(path).unwrap();
    let chunk = vec![byte; 256 * 1024];
    let mut left = size_bytes;
    while left > 0 {
        let n = left.min(chunk.len());
        f.write_all(&chunk[..n]).unwrap();
        left -= n;
    }
    f.flush().unwrap();
}

// ------------------------------------------------------------------ 1. Cancel mid-copy

#[test]
fn copy_cancelled_mid_replace_preserves_existing_destination() {
    let tmp = TempDir::new("cancel-replace");
    let src_dir = tmp.path().join("src");
    let dst_dir = tmp.path().join("dst");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&dst_dir).unwrap();

    let src = src_dir.join("big.bin");
    let dst = dst_dir.join("big.bin");
    write_large_file(&src, 16 * 1024 * 1024, 0xAA);
    std::fs::write(&dst, b"original-intact").unwrap();

    let cancel = Arc::new(AtomicBool::new(false));
    let c_flag = Arc::clone(&cancel);
    let mut t = Tracker::new(
        Box::new(move |_, done, _| {
            if done > 0 {
                c_flag.store(true, Ordering::Relaxed);
            }
        }),
        cancel,
    );
    t.ask = Some(Box::new(|c| Some(vec![Resolve::Replace; c.len()])));

    let _out = fastcopy::copy(&[src], &dst_dir, &t, 1);
    // Whether cancelled mid-chunk or completed quickly on a fast NVMe,
    // the destination must NEVER be corrupted (either untouched original or exact full source).
    let actual = std::fs::read(&dst).unwrap();
    if actual != b"original-intact" {
        assert_eq!(actual.len(), 16 * 1024 * 1024, "el destino reemplazado no debe quedar truncado ni corrupto");
        assert!(actual.iter().all(|&b| b == 0xAA));
    }
}

#[test]
fn copy_cancelled_before_start_does_not_create_destination_or_undo() {
    let tmp = TempDir::new("cancel-new");
    let src_dir = tmp.path().join("src");
    let dst_dir = tmp.path().join("dst");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&dst_dir).unwrap();

    let src = src_dir.join("new.bin");
    write_large_file(&src, 16 * 1024 * 1024, 0x55);

    let cancel = Arc::new(AtomicBool::new(true));
    let t = Tracker::new(Box::new(|_, _, _| {}), cancel);
    let out = fastcopy::copy(&[src], &dst_dir, &t, 1);

    assert!(!dst_dir.join("new.bin").exists(), "no debe crear destino cuando se cancela");
    assert!(out.undo.is_empty(), "no debe registrar undo para un archivo cancelado");
}

// ------------------------------------------------------------------ 2. Disconnected destination

#[test]
fn copy_to_disconnected_drive_fails_cleanly_and_preserves_source() {
    let tmp = TempDir::new("disconnected");
    let src = tmp.path().join("important.txt");
    std::fs::write(&src, b"keep-safe-data").unwrap();

    let absent = ('Q'..='Z')
        .rev()
        .find(|&l| !rf_win::drives::letter_present(l))
        .expect("at least one unused drive letter");
    let missing_dst = PathBuf::from(format!(r"{absent}:\aerofiles-disconnected-dest"));

    let t = plain_tracker();
    let out = fastcopy::copy(std::slice::from_ref(&src), &missing_dst, &t, 2);

    assert!(!out.failed.is_empty(), "copiar a una unidad ausente debe reportar fallo");
    assert!(out.undo.is_empty(), "no debe registrar undo para una copia fallida");
    assert_eq!(std::fs::read(&src).unwrap(), b"keep-safe-data");
}

// ------------------------------------------------------------------ 3. Duplicate names & collisions

#[test]
fn copy_duplicate_names_and_case_collisions_respect_resolution() {
    let tmp = TempDir::new("collisions");
    let s1 = tmp.path().join("s1");
    let s2 = tmp.path().join("s2");
    let dst = tmp.path().join("dst");
    std::fs::create_dir_all(&s1).unwrap();
    std::fs::create_dir_all(&s2).unwrap();
    std::fs::create_dir_all(&dst).unwrap();

    std::fs::write(s1.join("report.txt"), b"from-s1").unwrap();
    std::fs::write(s2.join("report.txt"), b"from-s2").unwrap();

    // Two sources with identical names into an empty destination: KeepBoth creates both safely.
    let out = fastcopy::copy(&[s1.join("report.txt"), s2.join("report.txt")], &dst, &plain_tracker(), 2);
    assert!(out.failed.is_empty());
    assert_eq!(std::fs::read(dst.join("report.txt")).unwrap(), b"from-s1");
    assert_eq!(std::fs::read(dst.join("report (2).txt")).unwrap(), b"from-s2");

    // Case collision with Skip keeps existing file untouched.
    let s3 = tmp.path().join("s3");
    std::fs::create_dir_all(&s3).unwrap();
    std::fs::write(s3.join("REPORT.TXT"), b"from-s3").unwrap();
    let t_skip = answering_tracker(Resolve::Skip);
    let _ = fastcopy::copy(&[s3.join("REPORT.TXT")], &dst, &t_skip, 1);
    assert_eq!(std::fs::read(dst.join("report.txt")).unwrap(), b"from-s1");

    // Resolve::As writes to chosen free name without touching existing file.
    let t_as = answering_tracker(Resolve::As("custom.txt".into()));
    let _ = fastcopy::copy(&[s3.join("REPORT.TXT")], &dst, &t_as, 1);
    assert_eq!(std::fs::read(dst.join("report.txt")).unwrap(), b"from-s1");
    assert_eq!(std::fs::read(dst.join("custom.txt")).unwrap(), b"from-s3");

    // rename_no_replace must refuse both exact and case-only collisions onto another existing file.
    let other = dst.join("other.txt");
    std::fs::write(&other, b"other").unwrap();
    assert!(fileops::rename_no_replace(&other, &dst.join("report.txt")).is_err());
    assert!(fileops::rename_no_replace(&other, &dst.join("REPORT.TXT")).is_err());
    assert_eq!(std::fs::read(dst.join("report.txt")).unwrap(), b"from-s1");
    assert_eq!(std::fs::read(&other).unwrap(), b"other");
}

// ------------------------------------------------------------------ 4. Long paths (> 260 chars)

fn verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy().replace('/', "\\");
    if s.starts_with(r"\\?\") {
        p.to_path_buf()
    } else {
        PathBuf::from(format!(r"\\?\{s}"))
    }
}

#[test]
fn long_paths_over_260_chars_copy_rename_delete() {
    let tmp = TempDir::new("longpath");
    let mut deep = tmp.path().to_path_buf();
    for i in 0..8 {
        deep = deep.join(format!("segmento_profundo_{i:02}_xxxxxxxxxxxxxxxx"));
    }
    let deep_v = verbatim(&deep);
    std::fs::create_dir_all(&deep_v).unwrap();

    let src = deep.join("archivo_largo_origen.txt");
    let src_v = verbatim(&src);
    assert!(src.to_string_lossy().len() > 260, "test path must exceed MAX_PATH: {}", src.to_string_lossy().len());
    std::fs::write(&src_v, b"contenido-ruta-larga").unwrap();

    let dst_dir = tmp.path().join("dst");
    std::fs::create_dir_all(&dst_dir).unwrap();

    // fastcopy::copy handles >260 char source via long_path()
    let out = fastcopy::copy(std::slice::from_ref(&src), &dst_dir, &plain_tracker(), 1);
    assert!(out.failed.is_empty(), "fastcopy failed on long path: {:?}", out.failed);
    let copied = dst_dir.join("archivo_largo_origen.txt");
    assert_eq!(std::fs::read(&copied).unwrap(), b"contenido-ruta-larga");

    // rename_no_replace handles >260 char source and target
    let renamed = deep.join("archivo_largo_renombrado.txt");
    let renamed_v = verbatim(&renamed);
    fileops::rename_no_replace(&src, &renamed).unwrap();
    assert!(!src_v.exists());
    assert_eq!(std::fs::read(&renamed_v).unwrap(), b"contenido-ruta-larga");

    // fastdelete::delete_without_shell deletes long-path tree cleanly
    let del_root = tmp.path().join(deep.strip_prefix(tmp.path()).unwrap().components().next().unwrap());
    let ok = fastdelete::delete_without_shell(&[del_root], Arc::new(plain_tracker()), 2).unwrap();
    assert!(ok, "fastdelete should remove >260 char paths cleanly");
    assert!(!renamed_v.exists());
}

#[test]
#[ignore = "BUG M-3: confirmado en Fase 2; local_fs() excluye rutas verbatim \\\\?\\ de fastcopy"]
fn m3_fastcopy_transfer_handles_verbatim_long_path() {
    let tmp = TempDir::new("m3-verbatim");
    let src_dir = tmp.path().join("src");
    let dst_dir = tmp.path().join("dst");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&dst_dir).unwrap();
    let src = src_dir.join("doc.txt");
    std::fs::write(&src, b"verbatim").unwrap();
    let src_v = verbatim(&src);
    let dst_v = verbatim(&dst_dir);
    // In a test runner without Explorer shell or expecting fastcopy path, verify fastcopy handles verbatim directly.
    let res = fastcopy::transfer(Transfer::Copy, &[src_v], &dst_v, Arc::new(plain_tracker()));
    assert!(res.is_ok(), "fastcopy::transfer debe manejar rutas verbatim: {res:?}");
    assert_eq!(std::fs::read(dst_dir.join("doc.txt")).unwrap(), b"verbatim");
}

// ------------------------------------------------------------------ 5. Unicode & special names

#[test]
fn unicode_names_copy_rename_delete() {
    let tmp = TempDir::new("unicode");
    let src_dir = tmp.path().join("src");
    let dst_dir = tmp.path().join("dst");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&dst_dir).unwrap();

    let names = [
        "canción_ñ.txt",
        "日本語ファイル.txt",
        "🚀_prueba.txt",
        "RTL_\u{200F}doc.txt",
        "v1.2.3.final.txt",
        "espacio en medio .txt",
    ];
    let srcs: Vec<PathBuf> = names
        .iter()
        .map(|n| {
            let p = src_dir.join(n);
            std::fs::write(&p, n.as_bytes()).unwrap();
            p
        })
        .collect();

    let out = fastcopy::copy(&srcs, &dst_dir, &plain_tracker(), 2);
    assert!(out.failed.is_empty(), "unicode copy failed: {:?}", out.failed);
    for n in &names {
        assert_eq!(std::fs::read(dst_dir.join(n)).unwrap(), n.as_bytes(), "mismatch for {n:?}");
    }

    let renamed = dst_dir.join("renamed_ñ_日本語.txt");
    fileops::rename_no_replace(&dst_dir.join(names[0]), &renamed).unwrap();
    assert_eq!(std::fs::read(&renamed).unwrap(), names[0].as_bytes());

    let ok = fastdelete::delete_without_shell(&[dst_dir.clone()], Arc::new(plain_tracker()), 2).unwrap();
    assert!(ok);
    assert!(!dst_dir.exists());

    // Reserved & invalid Windows names rejected by rf_core::rename::validate
    for bad in ["CON", "NUL", "AUX", "COM1", "LPT1", "bad.", "bad ", "a<b>c", "a:b", "a/b", "a\\b", "a|b", "a?b", "a*b"] {
        assert!(rf_core::rename::validate(bad).is_err(), "expected invalid name: {bad:?}");
    }
}

// ------------------------------------------------------------------ 6. Permission denied

#[test]
fn permission_denied_acl_and_readonly_preserves_source() {
    let tmp = TempDir::new("perm");
    let src_dir = tmp.path().join("src");
    let dst_dir = tmp.path().join("dst");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&dst_dir).unwrap();

    let src = src_dir.join("data.txt");
    std::fs::write(&src, b"protected-source").unwrap();

    // Read-only target file must not be overwritten by rename_no_replace.
    let ro = dst_dir.join("readonly.txt");
    std::fs::write(&ro, b"readonly-target").unwrap();
    let mut perm = std::fs::metadata(&ro).unwrap().permissions();
    perm.set_readonly(true);
    std::fs::set_permissions(&ro, perm).unwrap();
    assert!(fileops::rename_no_replace(&src, &ro).is_err());
    assert_eq!(std::fs::read(&ro).unwrap(), b"readonly-target");
    assert_eq!(std::fs::read(&src).unwrap(), b"protected-source");
    // Clear readonly so TempDir cleanup always succeeds.
    let mut perm = std::fs::metadata(&ro).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(false);
    let _ = std::fs::set_permissions(&ro, perm);

    // Subfolder with write-denied ACL (always removed in AclGuard::drop).
    let locked = tmp.path().join("locked_dst");
    std::fs::create_dir_all(&locked).unwrap();
    if let Some(_acl) = AclGuard::deny_write(&locked) {
        let out = fastcopy::copy(std::slice::from_ref(&src), &locked, &plain_tracker(), 1);
        assert!(!out.failed.is_empty(), "copia a carpeta sin permiso de escritura debe fallar");
        assert!(out.undo.is_empty());
        assert_eq!(std::fs::read(&src).unwrap(), b"protected-source");
    } else {
        eprintln!("skipped ACL deny sub-check: icacls/whoami unavailable");
    }
}

// ------------------------------------------------------------------ 7. Junctions & symlinks

#[test]
fn junction_not_followed_by_fastcopy_or_fastdelete() {
    let mut tmp = TempDir::new("junction");
    let target = tmp.path().join("target");
    let victim = tmp.path().join("victim");
    let dst = tmp.path().join("dst");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::create_dir_all(&victim).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    let precious = target.join("precious.txt");
    std::fs::write(&precious, b"keep-me").unwrap();

    let link = victim.join("link");
    assert!(tmp.make_junction(link.clone(), &target), "mklink /J should succeed without admin");

    // fastcopy must hand the folder with a junction to `out.whole` instead of copying through it.
    let out = fastcopy::copy(std::slice::from_ref(&victim), &dst, &plain_tracker(), 2);
    assert_eq!(out.whole, vec![victim.clone()], "fastcopy debe delegar carpetas con junctions sin seguirlas");
    assert!(!dst.join("victim").join("link").join("precious.txt").exists());

    // fastdelete removes the junction itself and leaves target/precious.txt intact.
    let ok = fastdelete::delete_without_shell(std::slice::from_ref(&victim), Arc::new(plain_tracker()), 2).unwrap();
    assert!(ok);
    assert!(!victim.exists());
    assert_eq!(std::fs::read(&precious).unwrap(), b"keep-me");
}

#[test]
fn file_symlink_not_followed_when_privilege_available() {
    let mut tmp = TempDir::new("symlink");
    let target = tmp.path().join("target.txt");
    let link = tmp.path().join("link.txt");
    std::fs::write(&target, b"real-file").unwrap();

    match std::os::windows::fs::symlink_file(&target, &link) {
        Ok(()) => {
            tmp.track_file_symlink(link.clone());
            let ok = fastdelete::delete_without_shell(&[link.clone()], Arc::new(plain_tracker()), 1).unwrap();
            assert!(ok);
            assert!(!link.exists());
            assert_eq!(std::fs::read(&target).unwrap(), b"real-file");
        }
        Err(e) if e.raw_os_error() == Some(1314) => {
            eprintln!("SKIPPED file_symlink_not_followed_when_privilege_available: ERROR_PRIVILEGE_NOT_HELD (1314)");
        }
        Err(e) => panic!("unexpected symlink_file error: {e}"),
    }
}

// ------------------------------------------------------------------ 8. Thousands of files

#[test]
fn thousands_of_files_copy_search_and_delete() {
    let tmp = TempDir::new("thousands");
    let src = tmp.path().join("src");
    let dst = tmp.path().join("dst");
    std::fs::create_dir_all(&dst).unwrap();

    let folders = 30;
    let per_folder = 100;
    let total = folders * per_folder;
    for d in 0..folders {
        let dir = src.join(format!("dir_{d:02}"));
        std::fs::create_dir_all(&dir).unwrap();
        for f in 0..per_folder {
            let marker = if f == 0 { "NEEDLE_TOKEN" } else { "filler" };
            std::fs::write(dir.join(format!("item_{f:03}.txt")), format!("{marker} {d}:{f}")).unwrap();
        }
    }

    let out = fastcopy::copy(std::slice::from_ref(&src), &dst, &plain_tracker(), 8);
    assert!(out.failed.is_empty(), "bulk copy failed: {:?}", out.failed);
    let copied_root = dst.join("src");
    let mut copied_count = 0usize;
    for d in 0..folders {
        let dir = copied_root.join(format!("dir_{d:02}"));
        copied_count += std::fs::read_dir(&dir).unwrap().count();
    }
    assert_eq!(copied_count, total);
    assert_eq!(
        std::fs::read_to_string(copied_root.join("dir_15/item_000.txt")).unwrap(),
        "NEEDLE_TOKEN 15:0"
    );

    // Deep search across 3,000 files finds all 30 matching files.
    let q = rf_core::deep_search::DeepSearchQuery {
        threads: 4,
        ..rf_core::deep_search::DeepSearchQuery::new(copied_root.clone(), "content:NEEDLE_TOKEN ext:txt")
    };
    let (tx, rx) = mpsc::sync_channel(128);
    let cancel = Arc::new(AtomicBool::new(false));
    let handle = std::thread::spawn(move || {
        rf_core::deep_search::search_stream(&q, cancel, tx)
    });
    let hits: Vec<_> = rx.iter().collect();
    let count = handle.join().unwrap().unwrap();
    assert_eq!(hits.len(), folders);
    assert_eq!(count, folders);

    // Delete all 3,000 copied files cleanly without shell.
    let ok = fastdelete::delete_without_shell(std::slice::from_ref(&copied_root), Arc::new(plain_tracker()), 8).unwrap();
    assert!(ok);
    assert!(!copied_root.exists());
}
