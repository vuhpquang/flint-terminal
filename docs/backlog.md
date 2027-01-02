# Backlog

Work the owner asked for but not yet to be started. Take an item off when it ships.

Nothing is waiting.

Found on the way, not asked for:

- Combining characters are not drawn: `build_row` in `src/render.rs` paints a cell's own character and leaves out its `zerowidth()` ones,
  so an accent typed as a letter plus U+0301 is missing. Precomposed letters (é) are fine.
  It shows with Vietnamese file names: macOS often keeps them as letter plus accent, so `ls` prints them without their accents.
- Bold of a variable font (Cascadia Code) stays regular: its weight is an axis of one file, and egui 0.33 has no way to set it.
- Windows has no PTY filter, so a program can't ask for a pointer there (OSC 22), as it can't show pictures either.
