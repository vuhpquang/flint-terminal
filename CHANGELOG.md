# Changelog

## Unreleased

- Shift+Enter and Option+Enter insert a new line in Claude Code (they send ESC + Enter, as other terminals do).
- Double-click selects a word, triple-click selects a line.
- ⌘⇧T reopens the last closed tab in its folder (the last 10 closed tabs).
- In less, vim and other full-screen programs, the scroll wheel moves the cursor through the text.
- ⌘N opens a new window (a second Flint process with one tab; it does not change the saved tabs).
- Links a program declares (OSC 8) open with ⌘-click.
- Settings → Terminal: Option as Meta (Alt+b / Alt+f in shells), middle click to paste, and cursor blink on or off.
- Split panes: drag the divider between two panes to resize them. The sizes are kept across restarts.

## 0.2.0

- Windows (x86_64): a zip and a one-line PowerShell installer.
- Linux and Windows: Ctrl keys reach the shell again (Ctrl+C, Ctrl+D, Ctrl+R…). Ctrl+C interrupts, Ctrl+Shift+C copies, Ctrl+V pastes, and the other Ctrl keys (Ctrl+X included) go to the shell. App shortcuts use Ctrl+Shift there.
- Linux (x86_64): a .deb and a curl installer.
- Updates on Linux and Windows open the release page.

## 0.1.0

- First version (macOS).

- First version: vertical tab sidebar, split panes (right and down), red dot for tabs that need attention.
- Light and dark themes, or follow the system.
- Updates from GitHub Releases: install, remind tomorrow, skip this version, skip all automatic checks.
- Anonymous usage data to Pulse, with a switch in Settings.
