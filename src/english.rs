//! Flint is in English only. This test reads the sources, the scripts and the docs, and fails on a Vietnamese letter.

use std::path::{Path, PathBuf};

/// Accented Latin letters (not × and ÷), the Vietnamese letters with a horn, a breve or a bar, and the combining marks.
fn is_vietnamese(c: char) -> bool {
    match c {
        '\u{d7}' | '\u{f7}' => false,
        '\u{c0}'..='\u{ff}' | '\u{1ea0}'..='\u{1ef9}' => true,
        '\u{102}' | '\u{103}' | '\u{110}' | '\u{111}' | '\u{128}' | '\u{129}' | '\u{168}' | '\u{169}' => true,
        '\u{1a0}' | '\u{1a1}' | '\u{1af}' | '\u{1b0}' => true,
        '\u{300}' | '\u{301}' | '\u{303}' | '\u{309}' | '\u{323}' => true,
        _ => false,
    }
}

fn files(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_dir() {
        for entry in std::fs::read_dir(path).unwrap() {
            files(&entry.unwrap().path(), out);
        }
    } else {
        out.push(path.to_path_buf());
    }
}

#[test]
fn every_text_is_in_english() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut all = Vec::new();
    for name in ["src", "scripts", ".github", "README.md", "CHANGELOG.md", "CLAUDE.md", "Cargo.toml"] {
        files(&root.join(name), &mut all);
    }
    assert!(all.len() > 20, "only {} files were read", all.len());
    let mut found = Vec::new();
    for file in &all {
        let text = String::from_utf8_lossy(&std::fs::read(file).unwrap()).into_owned();
        for (i, line) in text.lines().enumerate() {
            if line.chars().any(is_vietnamese) {
                found.push(format!("{}:{}: {}", file.display(), i + 1, line.trim()));
            }
        }
    }
    assert!(found.is_empty(), "Vietnamese letters in:\n{}", found.join("\n"));
}

#[test]
fn vietnamese_letters_are_told_from_symbols() {
    // "Cai dat" with its marks, whole and split into letter + mark.
    assert!("C\u{e0}i \u{111}\u{1eb7}t".chars().any(is_vietnamese));
    assert!("a\u{300}".chars().any(is_vietnamese));
    assert!(!"2 × 3 ÷ 4 · ⌘⇧↵ … © – • Flint".chars().any(is_vietnamese));
}
