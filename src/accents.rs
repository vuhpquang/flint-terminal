//! Letters whose accents are characters of their own: an "e" followed by U+0323 and U+0302. macOS keeps many file names
//! that way, so `ls` prints them so. egui draws one glyph per character and places no accents, so a letter and its
//! accents are put together here, for drawing only: the grid keeps what the program printed.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::{canonical_combining_class, is_combining_mark};

/// A program can put any number of characters into one cell. No real letter has more than this.
const MAX_PARTS: usize = 8;
const MAX_MARKS: usize = 3;

/// A letter as it is drawn: one character, and the marks that no character has in it, to be drawn over it.
#[derive(Clone, Debug, PartialEq)]
pub struct Letter {
    pub c: char,
    pub marks: Vec<char>,
}

/// Where a mark goes: over its letter, under it, or where the font draws it (through the letter, or joined to it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Above,
    Below,
    Through,
}

pub fn place(mark: char) -> Place {
    match canonical_combining_class(mark) {
        230 => Place::Above,
        220 => Place::Below,
        _ => Place::Through,
    }
}

/// Puts a letter and the zero-width characters after it together. `has` tells whether the font has a character.
pub fn letter(c: char, zero_width: &[char], mut has: impl FnMut(char) -> bool) -> Letter {
    let parts: Vec<char> = zero_width.iter().copied().filter(|z| is_part(*z)).take(MAX_PARTS).collect();
    if parts.is_empty() {
        return Letter { c, marks: Vec::new() };
    }
    let whole = || std::iter::once(c).chain(parts.iter().copied());
    let mut all: Vec<char> = whole().nfc().collect();
    if all.len() > 1 {
        // A tone before the circumflex, breve or horn: for Unicode another letter, for a reader the same one.
        let mut apart: Vec<char> = whole().nfd().collect();
        apart[1..].sort_by_key(|m| !matches!(m, '\u{302}' | '\u{306}' | '\u{31b}'));
        let other: Vec<char> = apart.into_iter().nfc().collect();
        if other.len() < all.len() {
            all = other;
        }
    }
    if !has(all[0]) {
        // No box where the letter with a mark over it can be read.
        all = whole().collect();
    }
    let marks = all[1..].iter().copied().filter(|m| canonical_combining_class(*m) != 0).take(MAX_MARKS).collect();
    Letter { c: all[0], marks }
}

/// Text as the interface shows it, its accents put together. A mark that is in no letter of the font is left out.
pub fn text(text: String, mut has: impl FnMut(char) -> bool) -> String {
    if text.is_ascii() {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let mut parts = Vec::new();
        while let Some(part) = chars.next_if(|next| is_part(*next)) {
            parts.push(part);
        }
        out.push(letter(c, &parts, &mut has).c);
    }
    out
}

/// Whether a zero-width character is a piece of the letter before it: an accent, or the later parts of a Korean
/// syllable. Joiners, variation selectors and the like are not.
fn is_part(c: char) -> bool {
    let selects = matches!(c, '\u{34f}' | '\u{180b}'..='\u{180f}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}');
    (is_combining_mark(c) && !selects) || ('\u{1160}'..='\u{11ff}').contains(&c)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TONES: [char; 5] = ['\u{300}', '\u{301}', '\u{303}', '\u{309}', '\u{323}'];

    fn all(_: char) -> bool {
        true
    }

    fn one(c: char) -> Letter {
        Letter { c, marks: Vec::new() }
    }

    #[test]
    fn every_vietnamese_letter_is_one_character_in_any_order() {
        let mut count = 0;
        // a, e, i, o, u, y and the letters with a mark of their own: breve, circumflex, horn.
        for base in "a\u{103}\u{e2}e\u{ea}io\u{f4}\u{1a1}u\u{1b0}y".chars().flat_map(|c| [c, c.to_uppercase().next().unwrap()]) {
            let apart: Vec<char> = base.to_string().nfd().collect();
            if let [plain, mark] = apart[..] {
                assert_eq!(letter(plain, &[mark], all), one(base));
            }
            for tone in TONES {
                let whole: Vec<char> = [base, tone].into_iter().nfc().collect();
                assert_eq!(whole.len(), 1, "{base} with U+{:04X}", tone as u32);
                let mut marks = apart[1..].to_vec();
                marks.push(tone);
                assert_eq!(letter(apart[0], &marks, all), one(whole[0]));
                marks.reverse();
                assert_eq!(letter(apart[0], &marks, all), one(whole[0]), "{base}, the tone first");
                // Half of it already one character: the tone on the plain letter, then the other mark.
                if let [plain, mark] = apart[..] {
                    let toned: Vec<char> = [plain, tone].into_iter().nfc().collect();
                    assert_eq!(letter(toned[0], &[mark], all), one(whole[0]));
                }
                count += 1;
            }
        }
        assert_eq!(count, 120);
    }

    #[test]
    fn letters_known_by_their_numbers() {
        for (c, marks, whole) in [
            ('e', ['\u{323}', '\u{302}'], '\u{1ec7}'),
            ('e', ['\u{302}', '\u{323}'], '\u{1ec7}'),
            ('u', ['\u{31b}', '\u{303}'], '\u{1eef}'),
            ('u', ['\u{303}', '\u{31b}'], '\u{1eef}'),
            ('a', ['\u{302}', '\u{309}'], '\u{1ea9}'),
            ('a', ['\u{309}', '\u{302}'], '\u{1ea9}'),
            ('A', ['\u{323}', '\u{306}'], '\u{1eb6}'),
        ] {
            assert_eq!(letter(c, &marks, all), one(whole));
        }
        // The d with a bar is a letter of its own, in every form of a file name.
        for d in ['\u{111}', '\u{110}'] {
            assert_eq!(d.to_string().nfd().collect::<String>(), d.to_string());
            assert_eq!(letter(d, &[], all), one(d));
        }
        // Japanese and Korean names come apart on a Mac too.
        assert_eq!(letter('\u{304b}', &['\u{3099}'], all), one('\u{304c}'));
        assert_eq!(letter('\u{1112}', &['\u{1161}', '\u{11ab}'], all), one('\u{d55c}'));
    }

    #[test]
    fn a_mark_no_letter_has_is_kept_to_be_drawn() {
        let with = |c, marks: &[char]| Letter { c, marks: marks.to_vec() };
        assert_eq!(letter('x', &['\u{301}'], all), with('x', &['\u{301}']));
        assert_eq!(letter('e', &['\u{301}', '\u{323}'], all), with('\u{1eb9}', &['\u{301}']));
        // The letter exists, but not in this font.
        assert_eq!(letter('h', &['\u{323}'], all), one('\u{1e25}'));
        assert_eq!(letter('h', &['\u{323}'], |c| c != '\u{1e25}'), with('h', &['\u{323}']));
        // A cell full of marks.
        assert_eq!(letter('x', &['\u{301}'; 500], all).marks.len(), MAX_MARKS);
    }

    #[test]
    fn what_is_not_a_mark_draws_nothing() {
        // Joiners, a byte order mark, variation selectors, a zero-width space, and the frame of a keycap.
        for c in ['\u{200d}', '\u{200c}', '\u{feff}', '\u{fe0f}', '\u{fe0e}', '\u{e0100}', '\u{200b}', '\u{34f}', '\u{20e3}'] {
            assert_eq!(letter('x', &[c], all), one('x'), "U+{:04X}", c as u32);
        }
        // One between a letter and its accent doesn't keep them apart.
        assert_eq!(letter('e', &['\u{200d}', '\u{301}'], all), one('\u{e9}'));
    }

    #[test]
    fn names_in_the_interface() {
        assert_eq!(text("Hie\u{323}\u{302}u a\u{309}nh.txt".into(), all), "Hi\u{1ec7}u \u{1ea3}nh.txt");
        assert_eq!(text("src/main.rs".into(), all), "src/main.rs");
        assert_eq!(text("\u{111}\u{1eb7}t".into(), all), "\u{111}\u{1eb7}t");
        assert_eq!(text("x\u{301}y".into(), all), "xy");
        assert_eq!(text("h\u{323}a".into(), |c| c != '\u{1e25}'), "ha");
    }
}
