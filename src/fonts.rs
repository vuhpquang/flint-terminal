//! Fonts on this Mac: the monospace families installed in the system folders, and the bytes of one.

/// The bundled font. It is also the fallback for icons, whatever font is chosen.
pub const BUNDLED: &str = "JetBrains Mono Nerd Font Mono";

/// Installed fonts, read once from the system font folders.
pub fn load_database() -> fontdb::Database {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    db
}

/// Family names of the monospace fonts, sorted, without duplicates.
pub fn monospace_families(db: &fontdb::Database) -> Vec<String> {
    let mut names: Vec<String> = db
        .faces()
        .filter(|f| f.monospaced)
        .filter_map(|f| f.families.first().map(|(name, _)| name.clone()))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

/// The bytes of the regular face of a family, if it is installed.
pub fn family_bytes(db: &fontdb::Database, family: &str) -> Option<Vec<u8>> {
    let faces: Vec<&fontdb::FaceInfo> = db
        .faces()
        .filter(|f| f.families.iter().any(|(name, _)| name == family))
        .collect();
    let face = faces
        .iter()
        .find(|f| f.weight == fontdb::Weight::NORMAL && f.style == fontdb::Style::Normal)
        .or_else(|| faces.first())?;
    db.with_face_data(face.id, |data, _index| data.to_vec())
}
