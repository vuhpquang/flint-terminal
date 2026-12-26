# Flint Terminal

A minimal, fast terminal. Vertical tabs, split panes, and a red dot when a tab needs you.

## Features (v0.1.0)

- **Vertical tab sidebar.** Each tab shows its folder and git branch. Toggle it with ⌘E.
- **Split panes.** ⌘D splits right, ⌘⇧D splits down, ⌘⌥← ↑ ↓ → moves focus, ⌘W closes the pane.
- **Red dot.** A tab gets it when its terminal rings the bell or its process ends while you are on
  another tab. ⌘J jumps to the next one.
- **Light and dark themes**, or follow the system.
- **Copy and paste** with the usual shortcuts; mouse selection; scrollback.

| Shortcut | Action |
| --- | --- |
| ⌘T | New tab |
| ⌘W | Close pane (closes the tab when it is the last pane) |
| ⌘D / ⌘⇧D | Split right / split down |
| ⌘⌥ arrows | Move focus between panes |
| ⌃Tab / ⌃⇧Tab | Next / previous tab |
| ⌘1 … ⌘9 | Go to tab |
| ⌘J | Next tab that needs you |
| ⌘E | Show / hide the sidebar |
| ⌘, | Settings |

## Updates

Flint checks GitHub Releases for a newer version, 10 seconds after launch and then every 6 hours.
When one is found, you can install it, remind yourself tomorrow, skip that version, or skip all
automatic checks. Check for Updates in Settings always looks.

## Privacy

Flint sends anonymous usage data to the developer's own analytics (launches, updates, the features
you open, OS and app version, and a random install id). It never sends commands, folders, file names
or terminal output. Turn it off in **Settings → Privacy**.

## Build

Requires Rust (stable).

```sh
cargo run              # debug build
cargo test             # unit tests
scripts/bundle.sh 0.1.0   # dist/Flint.app
```

## Platforms

macOS 13+ first. Linux (Ubuntu) and Windows come after; the terminal core and UI are cross-platform,
the working-directory lookup and the bundle are macOS-specific for now.

## License

All rights reserved for now.
