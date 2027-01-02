# Changelog

## 1.3.0

- Faint text looks faint: Claude Code's suggested prompt is grey now, so it no longer looks like something you typed.
- Bold and italic text is shown in bold and italic, with your own font's faces if you chose another font in Settings. Letters that font lacks are bold and italic too.
- Underlines (single, double, curly, dotted and dashed, in their own color), strikethrough and hidden text are drawn.
- File names whose accents are stored apart from their letters, as macOS often does with Vietnamese names, show their accents, in the terminal and in the tab sidebar.
- A letter or symbol your font lacks no longer pushes the rest of the line out of its columns.
- The mouse pointer is an I-beam over text, and an arrow while a program uses the mouse. Hold Shift to select there, and the I-beam is back.
- On macOS and Linux a program can choose the pointer, such as a hand over a button. Programs also hear about the mouse moving when they ask for it, so buttons light up under it in Claude Code.
- With a shell set in Settings, the sidebar names the program that runs, and closing its tab asks first.
- Switching between light and dark no longer scrambles text that is already on the screen, and the first lines after a start in the light theme are no longer garbled.
- A window moved to a screen with another resolution draws its text again, sharp.
- Windows: Flint no longer needs Microsoft's Visual C++ package to start.

## 1.2.0

- What's New opens by itself once after an update, in a corner of the window. It takes no keys, so you can keep typing.
- On the Mac, Settings → Updates has "Install updates automatically" (off by default). A new version is downloaded and checked while you work, and used the next time Flint starts. Flint never quits for it, and what runs in your tabs goes on.
- Tab in the terminal no longer makes Flint ignore what you type after it.
- A click or the scroll wheel over Settings, a menu or a dialog no longer reaches a program with mouse support behind it.
- An update on the Mac replaces the app in one step: if it can't be finished, the version you have stays as it is.
- Canceling Quit after Install Update keeps the update for the next start, and Esc there no longer closes Settings too.
- Linux and Windows are at the same version as the Mac again.

## 1.1.0

- Flint is in English everywhere: Settings, the update window, dialogs, menus and messages.
- Settings is quieter: a row is its title, and the few that need a word more have a small (i).
- About has the version and build, the state of updates, What's New, Report Issue, and links to the author and the source.
- The Flint menu on the Mac has About, Check for Updates…, Settings… (⌘,) and Quit (⌘Q). Quit in the menu now asks first, as ⌘Q does.
- Release notes are laid out as headings and bullets in the update window.
- Dialogs open above Settings, and Esc closes only the one in front.
- The update window no longer grows to the full height of Flint's window.
- Linux and Windows: Enter in the update window opens the release page, as its button does.
- Settings: text fields can be seen in the light theme, and Custom colors shows the text color before the background, as its label says. The 16 ANSI colors run from left to right, the bright ones under the normal ones.

## 1.0.0

- The first full version, for macOS. Linux and Windows follow later; 0.2.5 stays the newest one there.
- Flint is open source under the MIT license. The licences of the work it is built on come with the app (`THIRD-PARTY-NOTICES.txt`).
- Update messages and the note under an ended command are in Vietnamese, like the rest of Settings.
- Settings → Terminal: no double line between two groups of rows.
- Linux and Windows: a version that is out only for the Mac is no longer offered, and the install scripts take the newest version that has a build for the system.

## 0.2.1 to 0.2.5

- Pictures: programs that use the kitty graphics protocol (Claude Code among them) show images in the pane, on macOS and Linux.
- A very large grey PNG is refused before it is opened: turned into colour it would take four times its size, over the picture memory limit.
- Every popup looks and behaves the same: Enter is the highlighted button, Esc or a click outside cancels, and no key reaches the shell behind it.
- Symbols the terminal font lacks (such as ⎇) come from Apple Symbols on macOS instead of showing as boxes.
- Shift+Enter and Option+Enter insert a new line in Claude Code (they send ESC + Enter, as other terminals do).
- Double-click selects a word, triple-click selects a line.
- ⌘⇧T reopens the last closed tab in its folder (the last 10 closed tabs).
- In less, vim and other full-screen programs, the scroll wheel moves the cursor through the text.
- ⌘N opens a new window (a second Flint process with one tab; it does not change the saved tabs).
- Links a program declares (OSC 8) open with ⌘-click.
- Settings → Terminal: Option as Meta (Alt+b / Alt+f in shells), middle click to paste, and cursor blink on or off.
- ⌘↑ / ⌘↓ jump to the previous / next command prompt. This needs one line in your shell (Settings → Terminal shows it, with a copy button).
- A bell rings a short sound (Settings → Terminal; at most once a second).
- Kitty keyboard protocol: programs that ask for it (Claude Code may) get Shift+Enter, Shift+Tab and Alt+Backspace unambiguously.
- Links are underlined under the pointer with a hand cursor. `file.rs:42` in the text opens in your editor with ⌘-click (set the command in Settings → Terminal).
- ⌘⇧I sends what you type to every pane of the tab (also in the tab menu).
- ⌘⇧S saves the scrollback of the focused pane to a text file in Downloads.
- Custom terminal colours (Settings → Appearance): text, background and the 16 ANSI colours.
- Secure keyboard entry (macOS, Settings → Terminal): other apps cannot read what you type in Flint.
- The window opens where and as large as it was when you last closed it. If that place is off the screen now, the system places it. A ⌘N window starts a little offset.
- Closing a pane or tab while a program runs in it asks first (⌘W, the × and the menus).
- A command that ran for more than 10 seconds sends a notification when it ends in a tab you are not looking at (Settings → Terminal; needs the shell line for prompt marks).
- ⌘⇧↵ zooms the focused pane to the full window and back. The other panes keep running.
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
