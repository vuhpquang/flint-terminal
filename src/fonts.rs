//! Fonts: the terminal's font in its four styles, and the monospace families installed on this computer.

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily, FontId, Vec2};
use fontdb::{Database, FaceInfo, Weight};

/// The bundled font. It is also the fallback for icons, whatever font is chosen.
pub const BUNDLED: &str = "JetBrains Mono Nerd Font Mono";

/// How a run of text is set.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Regular,
    Bold,
    Italic,
    BoldItalic,
}

impl Style {
    const ALL: [Style; 4] = [Style::Regular, Style::Bold, Style::Italic, Style::BoldItalic];

    pub fn of(bold: bool, italic: bool) -> Style {
        match (bold, italic) {
            (false, false) => Style::Regular,
            (true, false) => Style::Bold,
            (false, true) => Style::Italic,
            (true, true) => Style::BoldItalic,
        }
    }

    /// The name egui knows this style of the terminal font by.
    fn family(self) -> FontFamily {
        match self {
            Style::Regular => FontFamily::Monospace,
            Style::Bold => FontFamily::Name("terminal-bold".into()),
            Style::Italic => FontFamily::Name("terminal-italic".into()),
            Style::BoldItalic => FontFamily::Name("terminal-bold-italic".into()),
        }
    }
}

/// The terminal's font at one size. All four styles fill the same cell.
pub struct Faces {
    fonts: [FontId; 4],
    pub cell: Vec2,
}

impl Faces {
    pub fn new(ctx: &egui::Context, size: f32) -> Faces {
        let regular = FontId::monospace(size);
        let cell = crate::render::cell_size(ctx, &regular);
        // A family whose bold is wider than its regular would push the text out of the grid: it stays regular.
        let fits = |font: &FontId| ctx.fonts_mut(|f| ['M', 'i'].iter().all(|c| (f.glyph_width(font, *c) - cell.x).abs() < 0.001));
        let fonts = Style::ALL.map(|style| {
            let font = FontId::new(size, style.family());
            if fits(&font) { font } else { regular.clone() }
        });
        Faces { fonts, cell }
    }

    pub fn regular(&self) -> &FontId {
        self.get(Style::Regular)
    }

    pub fn get(&self, style: Style) -> &FontId {
        &self.fonts[style as usize]
    }
}

/// Notices that egui has started a new glyph texture: after a change of theme or font, or when the old one was full. Text
/// kept from before points into the old one, and would show as pieces of other letters.
#[derive(Default)]
pub struct TextureWatch(Option<Arc<egui::Galley>>);

impl TextureWatch {
    /// To be asked once in every pass. egui keeps a text that is laid out in each pass for as long as its texture lives,
    /// so a new one for the same text means a new texture.
    pub fn is_new(&mut self, ctx: &egui::Context) -> bool {
        let now = ctx.fonts_mut(|f| f.layout_no_wrap("M".into(), FontId::monospace(12.0), egui::Color32::PLACEHOLDER));
        let same = self.0.as_ref().is_some_and(|last| Arc::ptr_eq(last, &now));
        self.0 = Some(now);
        !same
    }
}

/// Installed fonts, read once from the system font folders.
pub fn load_database() -> Database {
    let mut db = Database::new();
    db.load_system_fonts();
    db
}

/// Family names of the monospace fonts, sorted, without duplicates.
pub fn monospace_families(db: &Database) -> Vec<String> {
    let mut names: Vec<String> = db
        .faces()
        .filter(|f| f.monospaced)
        .filter_map(|f| f.families.first().map(|(name, _)| name.clone()))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

/// The face of a family for a style, if the family has one. Any face will do for the regular one; bold italic is
/// the bold or the italic face in a family without its own.
fn face_of<'a>(faces: &[&'a FaceInfo], style: Style) -> Option<&'a FaceInfo> {
    let (bold, italic) = (matches!(style, Style::Bold | Style::BoldItalic), matches!(style, Style::Italic | Style::BoldItalic));
    let weight = if bold { Weight::BOLD } else { Weight::NORMAL };
    let found = faces
        .iter()
        .filter(|f| (f.style != fontdb::Style::Normal) == italic && (f.weight >= Weight::SEMIBOLD) == bold)
        .min_by_key(|f| (f.stretch != fontdb::Stretch::Normal, f.weight.0.abs_diff(weight.0)))
        .copied();
    match style {
        Style::Regular => found.or(faces.first().copied()),
        Style::BoldItalic => found.or_else(|| face_of(faces, Style::Bold)).or_else(|| face_of(faces, Style::Italic)),
        _ => found,
    }
}

/// The font files of an installed family, in the order of `Style::ALL`, each with the style it really has: a bold face
/// may stand in for bold italic. None when the family isn't installed.
fn family_data(db: &Database, family: &str) -> Option<[Option<(FontData, Style)>; 4]> {
    let faces: Vec<&FaceInfo> = db.faces().filter(|f| f.families.iter().any(|(name, _)| name == family)).collect();
    let data = Style::ALL.map(|style| {
        let face = face_of(&faces, style)?;
        // One file may hold several faces (.ttc), so the index belongs to it.
        let data = db.with_face_data(face.id, |data, index| FontData { index, ..FontData::from_owned(data.to_vec()) })?;
        Some((data, Style::of(face.weight >= Weight::SEMIBOLD, face.style != fontdb::Style::Normal)))
    });
    data[0].is_some().then_some(data)
}

/// The bundled font: the regular face with the Nerd Fonts icons, the others as JetBrains made them.
fn bundled_data() -> [FontData; 4] {
    [
        &include_bytes!("../assets/fonts/JetBrainsMonoNerdFontMono-Regular.ttf")[..],
        &include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf")[..],
        &include_bytes!("../assets/fonts/JetBrainsMono-Italic.ttf")[..],
        &include_bytes!("../assets/fonts/JetBrainsMono-BoldItalic.ttf")[..],
    ]
    .map(FontData::from_static)
}

/// Flint's fonts: the chosen family first (if one is picked and installed), then the bundled JetBrains Mono Nerd Font
/// Mono, so every Nerd icon still renders one cell wide. The bundled font is also the interface's fallback.
/// The other three styles start with their own face and go on like the regular one. Before the bundled regular face comes
/// the bundled one that looks like their own: many fonts lack Vietnamese letters, and in bold text those are bold too.
pub fn definitions(family: &str, db: Option<&Database>) -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let bundled = ["jetbrains-nerd-mono", "bundled-bold", "bundled-italic", "bundled-bold-italic"];
    for (name, data) in bundled.iter().zip(bundled_data()) {
        defs.font_data.insert(name.to_string(), Arc::new(data));
    }
    // What comes before the bundled regular face: the chosen font's own faces, and the bundled one of the same style.
    let mut first: [Vec<String>; 4] = [vec![], vec![bundled[1].into()], vec![bundled[2].into()], vec![bundled[3].into()]];
    if let Some(faces) = (!family.is_empty() && family != BUNDLED).then(|| family_data(db?, family)).flatten() {
        let names = ["user-font", "user-bold", "user-italic", "user-bold-italic"];
        for (i, face) in faces.into_iter().enumerate() {
            first[i] = first[0].clone();
            if let Some((data, looks)) = face {
                defs.font_data.insert(names[i].into(), Arc::new(data));
                first[i].insert(0, names[i].into());
                if i > 0 {
                    first[i].push(bundled[looks as usize].into());
                }
            }
        }
    }
    let mut rest = vec![bundled[0].to_string()];
    // Glyphs the bundled font lacks (U+2387 ⎇, the branch sign Claude Code prints) come from a system
    // font when it is there; without one they show as boxes. The file is Apple's, read, not shipped.
    if let Ok(bytes) = std::fs::read("/System/Library/Fonts/Apple Symbols.ttf") {
        defs.font_data.insert("symbols-fallback".into(), Arc::new(FontData::from_owned(bytes)));
        defs.families.entry(FontFamily::Proportional).or_default().push("symbols-fallback".into());
        rest.push("symbols-fallback".into());
    }
    defs.families.entry(FontFamily::Proportional).or_default().push(bundled[0].into());
    rest.extend(defs.families.remove(&FontFamily::Monospace).unwrap_or_default());
    for (style, first) in Style::ALL.iter().zip(first) {
        defs.families.insert(style.family(), first.into_iter().chain(rest.iter().cloned()).collect());
    }
    defs
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of egui with Flint's fonts, as `f` sees it.
    fn with_fonts<T>(defs: FontDefinitions, ppp: f32, f: impl Fn(&egui::Context) -> T) -> T {
        let ctx = egui::Context::default();
        ctx.set_fonts(defs);
        ctx.set_pixels_per_point(ppp);
        let mut out = None;
        // The fonts and the scale are in use from the second frame.
        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| out = Some(f(ctx)));
        }
        out.unwrap()
    }

    #[test]
    fn all_four_styles_fill_the_same_cells() {
        let text = "Hello, Flint 0123 iiiii WWWWW |||||".replace(' ', "x");
        for ppp in [1.0, 2.0] {
            with_fonts(definitions("", None), ppp, |ctx| {
                for size in [10.0, 13.0, 14.0, 20.0] {
                    let faces = Faces::new(ctx, size);
                    let set = |style| ctx.fonts_mut(|f| f.layout_no_wrap(text.clone(), faces.get(style).clone(), egui::Color32::WHITE));
                    let regular = set(Style::Regular);
                    for style in Style::ALL {
                        assert_eq!(faces.get(style).family, style.family(), "{style:?} is set in its own face");
                        let galley = set(style);
                        assert_eq!(galley.size(), regular.size());
                        for (i, (glyph, regular)) in galley.rows[0].glyphs.iter().zip(&regular.rows[0].glyphs).enumerate() {
                            assert!((glyph.advance_width - faces.cell.x).abs() < 0.001, "{style:?} {size} pt, {}", glyph.chr);
                            // Letter by letter in the same place, across and on the same baseline.
                            assert_eq!(glyph.pos, regular.pos, "{style:?} {size} pt at {ppp}x, letter {i}");
                        }
                    }
                }
            });
        }
    }

    #[test]
    fn a_new_glyph_texture_is_noticed() {
        let ctx = egui::Context::default();
        let mut watch = TextureWatch::default();
        let mut pass = |change: &dyn Fn(&egui::Context)| {
            let mut new = false;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                new = watch.is_new(ctx);
                change(ctx);
            });
            new
        };
        let nothing = |_: &egui::Context| {};
        pass(&|ctx| ctx.set_visuals(egui::Visuals::dark()));
        pass(&nothing);
        assert!(!pass(&nothing) && !pass(&nothing), "the texture stays");
        // What is changed in one pass is in use from the next one, and only that one is new.
        assert!(!pass(&|ctx| ctx.set_visuals(egui::Visuals::light())));
        assert!(pass(&nothing), "light and dark text have their own texture");
        assert!(!pass(&nothing));
        assert!(!pass(&|ctx| ctx.set_fonts(definitions("", None))));
        assert!(pass(&nothing), "other fonts");
        assert!(!pass(&nothing));
    }

    #[test]
    fn a_style_that_would_break_the_grid_stays_regular() {
        // A "bold" set in egui's proportional font: wider and narrower letters than the cell.
        let mut defs = definitions("", None);
        let wide = defs.families[&FontFamily::Proportional].clone();
        defs.families.insert(Style::Bold.family(), wide);
        with_fonts(defs, 1.0, |ctx| {
            let faces = Faces::new(ctx, 13.0);
            assert_eq!(faces.get(Style::Bold), faces.regular());
            assert_eq!(faces.get(Style::Italic).family, Style::Italic.family());
        });
    }

    #[test]
    fn icons_in_bold_come_from_the_regular_face() {
        let defs = definitions("", None);
        for style in &Style::ALL[1..] {
            let stack = &defs.families[&style.family()];
            assert!(stack[0].starts_with("bundled-"), "{stack:?}");
            assert_eq!(stack[1], "jetbrains-nerd-mono");
            assert!(stack.iter().all(|name| defs.font_data.contains_key(name)));
        }
        // A family that isn't installed: the bundled font in all four styles.
        assert_eq!(definitions("No Such Font", Some(&Database::new())).families, defs.families);
    }

    #[test]
    fn the_chosen_family_brings_its_own_styles() {
        let mut db = Database::new();
        for data in bundled_data() {
            db.load_font_data(data.font.into_owned());
        }
        // The three styled files call themselves "JetBrains Mono"; the regular one has the Nerd name.
        let faces: Vec<&FaceInfo> = db.faces().filter(|f| f.families.iter().any(|(name, _)| name == "JetBrains Mono")).collect();
        let found = |style| face_of(&faces, style).map(|f| (f.weight.0, f.style));
        assert_eq!(found(Style::Bold), Some((700, fontdb::Style::Normal)));
        assert_eq!(found(Style::Italic), Some((400, fontdb::Style::Italic)));
        assert_eq!(found(Style::BoldItalic), Some((700, fontdb::Style::Italic)));
        // No bold italic: the bold one. No bold at all: none, so the text stays regular.
        let without: Vec<&FaceInfo> = faces.iter().copied().filter(|f| f.weight.0 == 400 || f.style == fontdb::Style::Normal).collect();
        assert_eq!(face_of(&without, Style::BoldItalic).map(|f| f.style), Some(fontdb::Style::Normal));
        let italic: Vec<&FaceInfo> = faces.iter().copied().filter(|f| f.weight.0 == 400).collect();
        assert!(face_of(&italic, Style::Bold).is_none());

        let defs = definitions("JetBrains Mono", Some(&db));
        assert_eq!(defs.families[&FontFamily::Monospace][..2], ["user-font", "jetbrains-nerd-mono"]);
        assert_eq!(defs.families[&Style::Bold.family()][..4], ["user-bold", "user-font", "bundled-bold", "jetbrains-nerd-mono"]);
    }

    #[test]
    fn a_letter_the_chosen_family_lacks_looks_like_the_others() {
        // A family with a regular and a bold face only: its italic text is upright, and its bold italic just bold.
        let mut db = Database::new();
        for file in ["JetBrainsMono-Bold.ttf", "JetBrainsMono-Italic.ttf"] {
            db.load_font_file(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts").join(file)).unwrap();
        }
        let italic = db.faces().find(|f| f.style != fontdb::Style::Normal).unwrap().clone();
        db.remove_face(italic.id);
        db.push_face_info(FaceInfo { style: fontdb::Style::Normal, ..italic });
        let defs = definitions("JetBrains Mono", Some(&db));
        let first = |style: Style| defs.families[&style.family()].iter().take_while(|name| *name != "jetbrains-nerd-mono").cloned().collect::<Vec<_>>();
        assert_eq!(first(Style::Regular), ["user-font"]);
        assert_eq!(first(Style::Bold), ["user-bold", "user-font", "bundled-bold"]);
        assert_eq!(first(Style::Italic), ["user-font"]);
        assert_eq!(first(Style::BoldItalic), ["user-bold-italic", "user-font", "bundled-bold"]);
    }
}
