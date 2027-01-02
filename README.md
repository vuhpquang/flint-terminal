# Flint Terminal

A minimal, fast terminal. Vertical tabs, split panes, and a red dot when a tab needs you.

## Features

- **Vertical tab sidebar.** Each tab shows its folder and git branch. Toggle it with ⌘E.
- **Split panes.** ⌘D splits right, ⌘⇧D splits down, ⌘⌥← ↑ ↓ → moves focus, ⌘W closes the pane.
- **Red dot.** A tab gets it when its terminal rings the bell or its process ends while you are on
  another tab. ⌘J jumps to the next one.
- **Light and dark themes**, or follow the system.
- **Copy and paste** with the usual shortcuts; mouse selection; scrollback.
- **Text as programs mean it**: bold, italic, faint, five kinds of underline, strikethrough.
- **Pictures** from programs that use the kitty graphics protocol, such as Claude Code (macOS and Linux).

| Shortcut | Action |
| --- | --- |
| ⌘T | New tab |
| ⌘W | Close pane (closes the tab when it is the last pane) |
| ⌘N | New window |
| ⌘↑ / ⌘↓ | Previous / next command prompt (needs the shell line in Settings → Terminal) |
| ⌘⇧I | Send typing to every pane of the tab (toggle) |
| ⌘⇧S | Save the focused pane's scrollback to a file |
| ⌘⇧↵ | Zoom the focused pane (again to go back) |
| ⌘⇧T | Reopen the last closed tab |
| ⌘D / ⌘⇧D | Split right / split down |
| ⌘⌥ arrows | Move focus between panes |
| ⌃Tab / ⌃⇧Tab | Next / previous tab |
| ⌘1 … ⌘9 | Go to tab |
| ⌘J | Next tab that needs you |
| ⌘E | Show / hide the sidebar |
| ⌘, | Settings |

On Linux and Windows, use **Ctrl+Shift** where the table says ⌘ (for example Ctrl+Shift+T for a new tab).
Ctrl+C sends the interrupt to the shell, Ctrl+Shift+C copies a selection, Ctrl+V pastes, and the other
Ctrl keys go to the shell as usual.

## Updates

Flint checks GitHub Releases for a newer version, 10 seconds after launch and then every 6 hours.
When one is found, you can install it, be reminded tomorrow, skip that version, or turn automatic checks
off. Check for Updates, in Settings and in the Mac's Flint menu, always looks.

On the Mac, **Settings → Updates → Install updates automatically** (off by default) does it without asking: the new
version is downloaded and checked while you work, and used the next time Flint starts. Flint never quits for it, and what
runs in your tabs goes on. An update is only ever taken when it is signed like the copy you have.

After an update, What's New opens once in a corner of the window. It takes no keys, so you can keep typing.
**Settings → About** has it too, with the version and a button to report an issue.

## Privacy

Flint sends anonymous usage data to the developer's own analytics (launches, updates, the features
you open, OS and app version, and a random install id). It never sends commands, folders, file names
or terminal output. Turn it off in **Settings → Privacy**.

## Build

Requires Rust (stable).

```sh
cargo run              # debug build
cargo test             # unit tests
scripts/bundle.sh 1.2.0   # dist/Flint.app
```

## Platforms

macOS 13+ is the main platform. Linux and Windows (both x86_64) are supported; a new version can reach them a little
later than the Mac. Their builds are tested by GitHub Actions and get less daily use than the Mac app.

### Install on macOS

Download `Flint-X.Y.Z.zip` from the [newest release](https://github.com/vuhpquang/flint-terminal/releases/latest), unpack it
and move Flint to Applications. The app is not notarized, so open it the first time with a right-click → Open.

### Install on Linux

```sh
# Any distro: installs to ~/.local (no root)
curl -fsSL https://raw.githubusercontent.com/vuhpquang/flint-terminal/main/scripts/install-linux.sh | sh

# Ubuntu 22.04 and later: the .deb
curl -fsSLO https://github.com/vuhpquang/flint-terminal/releases/download/v1.2.0/flint_1.2.0_amd64.deb
sudo apt install ./flint_1.2.0_amd64.deb
```

On Linux, Flint offers new versions and opens the release page; it does not install them in place.

Run `flint` from a terminal, or find Flint in the application menu.

To remove it:

```sh
# installed with the script
curl -fsSL https://raw.githubusercontent.com/vuhpquang/flint-terminal/main/scripts/install-linux.sh | sh -s -- --uninstall

# installed with the .deb
sudo apt remove flint
```

### Install on Windows

Windows 10 (version 1809) or later. In PowerShell:

```powershell
irm https://raw.githubusercontent.com/vuhpquang/flint-terminal/main/scripts/install-windows.ps1 | iex
```

It installs to `%LOCALAPPDATA%\Programs\Flint` for your user only (no administrator rights) and adds
a Start menu entry. To remove it, run the same command with `$env:FLINT_UNINSTALL = '1'` first.
Windows shows an "unknown publisher" warning the first time: the build is not code-signed yet.

## License

[MIT](LICENSE). Flint is built on [alacritty_terminal](https://github.com/alacritty/alacritty) (Apache 2.0),
[egui](https://github.com/emilk/egui) (MIT or Apache 2.0) and other open source work, and ships the JetBrains Mono font
(SIL OFL 1.1) with the Nerd Fonts icons. Their licenses are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt), which
also comes with the app (`Flint.app/Contents/Resources`).

© 2026–2027 Ha Phung Quang Vu · [vuhpquang.com](https://vuhpquang.com)
