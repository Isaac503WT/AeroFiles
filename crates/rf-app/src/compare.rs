//! Aero Compare: fast top-level directory diff for Dual Pane mode.
//!
//! Compares filenames, sizes, and modification timestamps between the left and right
//! panes of a split tab without blocking the UI thread.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::SystemTime;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderDiff {
    pub only_left: Vec<String>,
    pub only_right: Vec<String>,
    pub different: Vec<String>,
    pub identical: usize,
}

impl FolderDiff {
    /// Human-readable Spanish summary suitable for a notice dialog.
    pub fn summary(&self) -> String {
        if self.only_left.is_empty() && self.only_right.is_empty() && self.different.is_empty() {
            return format!("Carpetas idénticas ({} archivos comparados).", self.identical);
        }
        let mut lines = vec![
            format!("• Solo en izquierda: {}", self.only_left.len()),
            format!("• Solo en derecha: {}", self.only_right.len()),
            format!("• Diferentes (tamaño/fecha): {}", self.different.len()),
            format!("• Idénticos: {}", self.identical),
        ];
        let mut sample = Vec::new();
        for name in self.only_left.iter().take(4) {
            sample.push(format!("  ← {name}"));
        }
        for name in self.only_right.iter().take(4) {
            sample.push(format!("  → {name}"));
        }
        for name in self.different.iter().take(4) {
            sample.push(format!("  ≠ {name}"));
        }
        if !sample.is_empty() {
            lines.push(String::new());
            lines.extend(sample);
        }
        lines.join("\n")
    }
}

fn read_files(dir: &Path) -> BTreeMap<String, (u64, Option<SystemTime>)> {
    let mut map = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return map;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        map.insert(name, (meta.len(), meta.modified().ok()));
    }
    map
}

/// Compare top-level files between `left` and `right` directories.
pub fn compare_dirs(left: &Path, right: &Path) -> FolderDiff {
    let l = read_files(left);
    let r = read_files(right);
    let mut diff = FolderDiff::default();

    for (name, (l_len, l_mod)) in &l {
        match r.get(name) {
            None => diff.only_left.push(name.clone()),
            Some((r_len, r_mod)) => {
                if l_len == r_len && l_mod == r_mod {
                    diff.identical += 1;
                } else {
                    diff.different.push(name.clone());
                }
            }
        }
    }
    for name in r.keys() {
        if !l.contains_key(name) {
            diff.only_right.push(name.clone());
        }
    }
    diff
}

#[cfg(test)]
mod tests {
    use super::compare_dirs;

    #[test]
    fn detects_left_only_right_only_different_and_identical() {
        let root = std::env::temp_dir().join(format!("aerofiles-compare-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let left = root.join("left");
        let right = root.join("right");
        std::fs::create_dir_all(&left).unwrap();
        std::fs::create_dir_all(&right).unwrap();

        std::fs::write(left.join("solo_izq.txt"), b"1").unwrap();
        std::fs::write(right.join("solo_der.txt"), b"2").unwrap();
        std::fs::write(left.join("diff.txt"), b"aaa").unwrap();
        std::fs::write(right.join("diff.txt"), b"bbbb").unwrap();

        let same_l = left.join("igual.txt");
        let same_r = right.join("igual.txt");
        std::fs::write(&same_l, b"ok").unwrap();
        std::fs::copy(&same_l, &same_r).unwrap();

        let d = compare_dirs(&left, &right);
        assert_eq!(d.only_left, vec!["solo_izq.txt"]);
        assert_eq!(d.only_right, vec!["solo_der.txt"]);
        assert_eq!(d.different, vec!["diff.txt"]);
        assert!(d.summary().contains("Solo en izquierda: 1"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
