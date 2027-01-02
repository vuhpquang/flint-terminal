# Backlog

Work the owner asked for but not yet to be started. Take an item off when it ships.

## The mouse pointer and faint text, as in Wisp (owner, 2027-01-02)

Three things missing next to Wisp, seen in Claude Code. All three are cheap: the pointer is one call per frame that is drawn anyway,
and a row's colours are only worked out again when that row changes (`render.rs` keeps the painted rows).

1. **Faint text** (SGR 2, also "dim"). Claude Code's suggested prompt is white here and grey in Wisp, so it looks like text already typed.
   Cause: `alacritty_terminal` marks the cell with `Flags::DIM`, and `build_row` in `src/render.rs` never reads it. Fix: mix the text colour
   half way with the cell's background (Ghostty's `faint-opacity` is 0.5), before the selection colour, after `INVERSE`. Light and dark.
2. **I-beam over text.** The pointer stays an arrow over the terminal. Ghostty's rule: I-beam by default, arrow while a program has asked
   for the mouse (`TermMode::MOUSE_MODE`; I-beam again while Shift is held, since Shift selects), hand over a link (there already).
   Nothing over the sidebar, menus, dialogs or the dividers changes.
3. **The pointer a program asks for** (OSC 22, "pointer shape"): `ESC ] 22 ; pointer ESC \` for a hand over a button, `text` for an I-beam.
   This is the hand over Claude Code's buttons: with the mouse reported to the program, only the program knows where its buttons are.
   `vte` reads the sequence, `alacritty_terminal` 0.25 drops it, so take it in our own PTY filter (`Filter` in `src/kitty.rs`,
   Mac and Linux; Windows has no filter) and keep it per pane. Back to the default when the program ends, resets the terminal or gives the
   mouse back. Check first, with the output captured, that Claude Code sends it to Flint (Flint calls itself `ghostty` in `TERM_PROGRAM`).

Found on the way, not asked for: bold, italic, underline, strikethrough and hidden text (`Flags::BOLD`, `ITALIC`, the underlines, `STRIKEOUT`,
`HIDDEN`) are not drawn either. Underline, strikethrough and hidden are as cheap as the above; bold and italic need more font files in the app.
