# Backlog

Work the owner asked for but not yet to be started. Take an item off when it ships.

- **Linux and Windows: a gear button at the bottom of the sidebar that opens Settings** (owner, 2027-01-02). Today Ctrl+Shift+,
  is the only way in: the "Settings…" item is in the Mac's app menu (`src/menu.rs`), and the window has nothing to click. Check for
  Updates and About are inside Settings, so they are out of reach too for anyone who doesn't know the shortcut. Show the owner where
  the button goes before building it, and say what happens when the sidebar is hidden.
  Look at the shortcut as well: egui takes the typed character before the physical key, so on a layout where Shift+, types a
  character egui knows (German: `;`) Ctrl+Shift+, should not match. Read from the code of 1.3.0, not tried on a real machine.
  Three places drawn, the owner picks: https://claude.ai/artifact/VMhME8WnvATTnpkZqx7sKF. Recommended: A, a "Settings" row at the foot of the sidebar, and "Show Sidebar" and "Settings…" in the terminal's right-click menu for when the sidebar is hidden.

Found on the way, not asked for:

- The interface font (egui's Ubuntu Light) has no Vietnamese letters beyond those of Western Europe, so in a tab's title some letters come from
  JetBrains Mono and look wider and heavier than the rest.
- Bold of a variable font (Cascadia Code) stays regular: its weight is an axis of one file, and egui 0.33 has no way to set it.
- Windows has no PTY filter, so a program can't ask for a pointer there (OSC 22), as it can't show pictures either.
